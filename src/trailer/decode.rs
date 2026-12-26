//! Lets ffmpeg decode a trailer, and brings the frames and the sound here on threads of their own.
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

/// Pictures on the graphics card that take turns. One is shown, one or two were shown just now, and the others wait.
pub const PICTURES: usize = 8;
/// The longest rest between two pieces of a frame on their way to the graphics card.
const REST: Duration = Duration::from_millis(2);
/// Bytes in one frame of sound.
const SOUND: usize = 8;

pub enum News {
    /// What is about to come, and the pictures it will be in.
    Found(Stream, Vec<GpuImage>),
    /// The next frame is in the picture with this number.
    Frame(usize),
    /// There are no more frames.
    End,
    Failed(String),
}

/// Holds one ffmpeg, which never outlives it. Should the app crash, the pipe breaks and ffmpeg ends by itself.
#[derive(Default)]
struct Leash(Mutex<Held>);

#[derive(Default)]
struct Held {
    child: Option<Child>,
    over: bool,
}

impl Leash {
    /// None when it was to end before it even started, or can't start.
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

    /// Ends it and clears it away.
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
    leashes: Arc<[Leash; 2]>,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.leashes.iter().for_each(Leash::end);
    }
}

impl Decoder {
    /// Finds the trailer at `address` and starts to decode it for a place `height` pixels tall. The sound goes to
    /// `sound`, if anybody listens.
    pub fn start(
        ffmpeg: PathBuf,
        address: String,
        height: u32,
        card: Card,
        sound: Option<mpsc::SyncSender<Piece>>,
    ) -> Self {
        let (tx, news) = mpsc::channel();
        let (free, pictures) = mpsc::channel();
        let leashes: Arc<[Leash; 2]> = default();
        let held = leashes.clone();
        thread::spawn(move || {
            let last = catch(|| read(&ffmpeg, &address, height, &card, sound, &held, &tx, &pictures));
            held[0].finish();
            let _ = tx.send(last.unwrap_or_else(|| News::Failed("reading it went wrong".into())));
        });
        Self { news: Mutex::new(news), free, leashes }
    }

    #[cfg(test)]
    pub fn stub() -> Self {
        Self { news: Mutex::new(mpsc::channel().1), free: mpsc::channel().0, leashes: default() }
    }

    /// The next thing that came in, if any. Never waits.
    pub fn next(&mut self) -> Option<News> {
        self.news.get_mut().ok()?.try_recv().ok()
    }

    /// Nobody looks at this picture any more, so another frame can go there.
    pub fn free(&self, picture: usize) {
        let _ = self.free.send(picture);
    }
}

/// Returns the last thing to say.
fn read(
    ffmpeg: &std::path::Path,
    address: &str,
    height: u32,
    card: &Card,
    sound: Option<mpsc::SyncSender<Piece>>,
    leashes: &Arc<[Leash; 2]>,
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
    // Pieces are about a megabyte. All of them take half the time a frame lasts at most.
    let pieces = (frame.len() >> 20) as f64 + 1.0;
    let rest = REST.min(Duration::from_secs_f64(0.5 / stream.rate / pieces));
    let Some(mut output) = leashes[0].start(stream.frames(ffmpeg)) else {
        return News::Failed("ffmpeg did not start".into());
    };
    if let Some((sound, command)) = sound.zip(stream.sound(ffmpeg)) {
        let leashes = leashes.clone();
        thread::spawn(move || {
            catch(|| listen(&leashes[1], command, &sound));
            leashes[1].finish();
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
        // Waits here while the app has enough, and ffmpeg waits for this.
        let Ok(place) = free.recv() else { return News::End };
        let Some(picture) = pictures.get(place) else { continue };
        card.write(picture, &frame, rest);
        if tx.send(News::Frame(place)).is_err() {
            return News::End;
        }
    }
}

fn listen(leash: &Leash, command: Command, sound: &mpsc::SyncSender<Piece>) {
    let Some(mut output) = leash.start(command) else { return };
    let mut bytes = Vec::with_capacity(PIECE * SOUND);
    loop {
        bytes.clear();
        if output.by_ref().take((PIECE * SOUND) as u64).read_to_end(&mut bytes).is_err() || bytes.len() < SOUND {
            return;
        }
        let mut piece = frames(&bytes);
        // Nobody may ever listen, so it must not wait for good.
        while let Err(error) = sound.try_send(piece) {
            let mpsc::TrySendError::Full(back) = error else { return };
            if leash.is_over() {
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
    fn the_program_ends_with_its_leash() {
        let leash = Leash::default();
        let mut output = leash.start(endless()).unwrap();
        let begun = Instant::now();
        leash.end();
        // Its end of the pipe closes only when it is gone.
        output.read_to_end(&mut vec![]).unwrap();
        leash.finish();
        assert!(begun.elapsed() < Duration::from_secs(5));
        assert!(leash.0.lock().unwrap().child.is_none());
        assert!(leash.start(endless()).is_none(), "it was over already");
    }

    #[test]
    fn sound_that_nobody_hears_does_not_hold_the_program() {
        let leashes: Arc<[Leash; 2]> = default();
        let (tx, _rx) = mpsc::sync_channel(1);
        let mut command = Command::new("cat");
        command.arg("/dev/zero").stdin(Stdio::null()).stdout(Stdio::piped());
        let held = leashes.clone();
        let thread = thread::spawn(move || listen(&held[0], command, &tx));
        thread::sleep(Duration::from_millis(100));
        assert!(!thread.is_finished());
        leashes[0].end();
        thread.join().unwrap();
        leashes[0].finish();
    }

    #[test]
    fn reads_frames_of_sound() {
        let bytes: Vec<u8> = [0.5_f32, -0.25, f32::NAN, 9.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(frames(&bytes[..15]), [[0.5, -0.25]]);
        assert_eq!(frames(&bytes), [[0.5, -0.25], [0.0, 1.0]]);
    }
}
