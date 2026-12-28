//! Decodes a trailer with ffmpeg, and reads the frames and the sound on threads.
use crate::{
    art::Card,
    sound::track::{PIECE, Piece},
    worker::catch,
};
use bevy::{
    asset::RenderAssetUsages,
    image::Image,
    prelude::default,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        texture::GpuImage,
    },
};
use onlauncher_core::meta::trailer::{self, Stream};
use std::{
    io::Read,
    path::PathBuf,
    process::{Child, ChildStdout, Command},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

/// Pictures on the graphics card that are reused. One is visible, one or two were visible just now, and the others
/// wait.
pub const PICTURES: usize = 8;
/// The longest pause between two pieces of a frame on their way to the graphics card.
const REST: Duration = Duration::from_millis(2);
/// Bytes in one frame of sound.
const SOUND: usize = 8;

pub enum News {
    /// The stream, and the pictures for its frames.
    Found(Stream, Vec<GpuImage>),
    /// The next frame is in the picture with this number.
    Frame(usize),
    /// There are no more frames.
    End,
    Failed(String),
}

/// Holds one ffmpeg process, which never outlives it. If the app crashes, the pipe breaks and ffmpeg ends by itself.
#[derive(Default)]
struct Process(Mutex<Held>);

#[derive(Default)]
struct Held {
    child: Option<Child>,
    over: bool,
}

impl Process {
    /// None if it was ended before the start, or can't start.
    fn start(&self, mut command: Command) -> Option<ChildStdout> {
        let mut held = self.0.lock().ok()?;
        if held.over {
            return None;
        }
        let mut child = command.spawn().inspect_err(|error| bevy::log::warn!("ffmpeg can't start: {error}")).ok()?;
        let output = child.stdout.take();
        held.child = Some(child);
        output
    }

    /// Never waits.
    fn end(&self) {
        let mut held = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        held.over = true;
        if let Some(child) = &mut held.child {
            let _ = child.kill();
        }
    }

    fn is_over(&self) -> bool {
        self.0.lock().is_ok_and(|held| held.over)
    }

    /// Ends it and collects the process.
    fn finish(&self) {
        self.end();
        let child = self.0.lock().ok().and_then(|mut held| held.child.take());
        if let Some(mut child) = child {
            let _ = child.wait();
        }
    }
}

/// Reading ends when this is dropped.
pub struct Decoder {
    news: Mutex<mpsc::Receiver<News>>,
    free: mpsc::Sender<usize>,
    processes: Arc<[Process; 2]>,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.processes.iter().for_each(Process::end);
    }
}

impl Decoder {
    /// Finds the trailer at `address` and starts to decode it for a place `height` pixels tall. The sound goes to
    /// `sound`, if there is one.
    pub fn start(
        ffmpeg: PathBuf,
        address: String,
        height: u32,
        card: Card,
        sound: Option<mpsc::SyncSender<Piece>>,
    ) -> Self {
        let (tx, news) = mpsc::channel();
        let (free, pictures) = mpsc::channel();
        let processes: Arc<[Process; 2]> = default();
        let held = processes.clone();
        thread::spawn(move || {
            let last = catch(|| read(&ffmpeg, &address, height, &card, sound, &held, &tx, &pictures));
            held[0].finish();
            let _ = tx.send(last.unwrap_or_else(|| News::Failed("reading it went wrong".into())));
        });
        Self { news: Mutex::new(news), free, processes }
    }

    #[cfg(test)]
    pub fn stub() -> Self {
        Self { news: Mutex::new(mpsc::channel().1), free: mpsc::channel().0, processes: default() }
    }

    /// The next event, if there is one. Never waits.
    pub fn next(&mut self) -> Option<News> {
        self.news.get_mut().ok()?.try_recv().ok()
    }

    /// This picture is no longer visible, so it can hold another frame.
    pub fn free(&self, picture: usize) {
        let _ = self.free.send(picture);
    }
}

/// Returns the final event.
fn read(
    ffmpeg: &std::path::Path,
    address: &str,
    height: u32,
    card: &Card,
    sound: Option<mpsc::SyncSender<Piece>>,
    processes: &Arc<[Process; 2]>,
    tx: &mpsc::Sender<News>,
    free: &mpsc::Receiver<usize>,
) -> News {
    let stream = match trailer::trailer(address, height) {
        Ok(stream) => stream,
        Err(error) => return News::Failed(error),
    };
    let extent = Extent3d { width: stream.width, height: stream.height, depth_or_array_layers: 1 };
    let usage = RenderAssetUsages::MAIN_WORLD;
    let like = Image::new_fill(extent, TextureDimension::D2, &[0; 4], TextureFormat::Rgba8UnormSrgb, usage);
    let pictures: Vec<_> = (0..PICTURES).map(|_| card.make(&like)).collect();
    let mut frame = like.data.unwrap_or_default();
    // Pieces are about a megabyte. Together they take at most half the time of a frame.
    let pieces = (frame.len() >> 20) as f64 + 1.0;
    let rest = REST.min(Duration::from_secs_f64(0.5 / stream.rate / pieces));
    let Some(mut output) = processes[0].start(stream.frames(ffmpeg)) else {
        return News::Failed("ffmpeg did not start".into());
    };
    if let Some((sound, command)) = sound.zip(stream.sound(ffmpeg)) {
        let processes = processes.clone();
        thread::spawn(move || {
            catch(|| listen(&processes[1], command, &sound));
            processes[1].finish();
        });
    }
    if tx.send(News::Found(stream, pictures.clone())).is_err() {
        return News::End;
    }
    let mut any = false;
    loop {
        match output.read_exact(&mut frame) {
            Ok(()) => {}
            _ if any => return News::End,
            _ => return News::Failed("ffmpeg could not read it".into()),
        }
        any = true;
        // Waits here while the app has enough frames, and ffmpeg waits for this.
        let Ok(place) = free.recv() else { return News::End };
        let Some(picture) = pictures.get(place) else { continue };
        card.write(picture, &frame, rest);
        if tx.send(News::Frame(place)).is_err() {
            return News::End;
        }
    }
}

fn listen(process: &Process, command: Command, sound: &mpsc::SyncSender<Piece>) {
    let Some(mut output) = process.start(command) else { return };
    let mut bytes = Vec::with_capacity(PIECE * SOUND);
    loop {
        bytes.clear();
        if output.by_ref().take((PIECE * SOUND) as u64).read_to_end(&mut bytes).is_err() || bytes.len() < SOUND {
            return;
        }
        let mut piece = frames(&bytes);
        // The sound may never be used, so this must not wait forever.
        while let Err(error) = sound.try_send(piece) {
            let mpsc::TrySendError::Full(back) = error else { return };
            if process.is_over() {
                return;
            }
            piece = back;
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn frames(bytes: &[u8]) -> Piece {
    let side = |bytes: [u8; 4]| {
        let value = f32::from_le_bytes(bytes);
        if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 }
    };
    let (frames, _) = bytes.as_chunks::<SOUND>();
    frames.iter().map(|&[a, b, c, d, e, f, g, h]| [side([a, b, c, d]), side([e, f, g, h])]).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{process::Stdio, time::Instant};

    fn endless() -> Command {
        let mut command = Command::new("sleep");
        command.arg("60").stdin(Stdio::null()).stdout(Stdio::piped());
        command
    }

    #[test]
    fn ending_a_process_stops_the_program() {
        let process = Process::default();
        let mut output = process.start(endless()).unwrap();
        let begun = Instant::now();
        process.end();
        // Its end of the pipe closes only when it is gone.
        output.read_to_end(&mut vec![]).unwrap();
        process.finish();
        assert!(begun.elapsed() < Duration::from_secs(5));
        assert!(process.0.lock().unwrap().child.is_none());
        assert!(process.start(endless()).is_none(), "it was over already");
    }

    #[test]
    fn unused_sound_does_not_block_the_program() {
        let processes: Arc<[Process; 2]> = default();
        let (tx, _rx) = mpsc::sync_channel(1);
        let mut command = Command::new("cat");
        command.arg("/dev/zero").stdin(Stdio::null()).stdout(Stdio::piped());
        let held = processes.clone();
        let thread = thread::spawn(move || listen(&held[0], command, &tx));
        thread::sleep(Duration::from_millis(100));
        assert!(!thread.is_finished());
        processes[0].end();
        thread.join().unwrap();
        processes[0].finish();
    }

    #[test]
    fn reads_frames_of_sound() {
        let bytes: Vec<u8> = [0.5_f32, -0.25, f32::NAN, 9.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(frames(&bytes[..15]), [[0.5, -0.25]]);
        assert_eq!(frames(&bytes), [[0.5, -0.25], [0.0, 1.0]]);
    }
}
