//! Mixes sounds and hands them to the system's default output.
use super::{
    Cue, synth,
    track::{Tape, Track},
};
use cpal::{
    BufferSize, FromSample, I24, SampleFormat, SizedSample, Stream, StreamConfig, StreamError, SupportedBufferSize,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Frames per buffer, about 11 ms. Half of that damaged some sounds on a busy computer.
const BUFFER: u32 = 512;
/// A sound that could not start by now would only confuse.
const LATE: Duration = Duration::from_millis(200);
const VOICES: usize = 12;
/// Seconds to wait before trying to open the device again, each time.
const PAUSES: [u64; 6] = [1, 2, 4, 8, 15, 30];
/// Seconds to go silent in, when the window loses focus or something else takes over.
const FADE: f32 = 0.25;

#[derive(Clone, Copy, Debug)]
pub struct Play {
    pub cue: Cue,
    pub gain: f32,
    /// Speed, where 1 is unchanged.
    pub pitch: f32,
}

enum Order {
    Play(Play, Instant),
    Track(Arc<Track>),
    Hush,
}

enum Control {
    Listen(bool),
    /// The numbered stream stopped working, for example because headphones were unplugged.
    Broken(u32),
}

/// The way in from the app. Never waits.
pub struct Output {
    orders: mpsc::SyncSender<Order>,
    control: mpsc::Sender<Control>,
    listening: bool,
}

impl Output {
    pub fn new() -> Self {
        let (orders, inbox) = mpsc::sync_channel(32);
        let (control, controls) = mpsc::channel();
        let broken = control.clone();
        // Opening a device can take a while, so it never happens on the app's own thread.
        let started = thread::Builder::new().name("sound".into()).spawn(move || run(inbox, controls, broken));
        if let Err(error) = started {
            bevy::log::warn!("No sound: {error}");
        }
        Self { orders, control, listening: false }
    }

    /// Goes through the same motions without an audio device, for screenshots and measurements.
    #[cfg(any(debug_assertions, feature = "measure"))]
    pub fn silent() -> Self {
        const RATE: u32 = 48_000;
        let (orders, inbox) = mpsc::sync_channel(32);
        let (control, controls) = mpsc::channel();
        thread::spawn(move || {
            let mut mixer = Mixer::new();
            let (mut listening, begun, mut done) = (false, Instant::now(), 0);
            loop {
                match controls.try_recv() {
                    Ok(Control::Listen(on)) => listening = on,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                    _ => {}
                }
                let due = begun.elapsed().as_millis() as u64 * u64::from(RATE) / 1000;
                while done + u64::from(BUFFER) <= due {
                    done += u64::from(BUFFER);
                    if listening {
                        mixer.obey(&inbox);
                        (0..BUFFER).for_each(|_| _ = mixer.next(RATE as f32));
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        Self { orders, control, listening: false }
    }

    /// Plays along with something that is on screen, until the track ends.
    pub fn follow(&self, track: Arc<Track>) {
        let _ = self.orders.try_send(Order::Track(track));
    }

    pub fn play(&self, play: Play) {
        // When the queue is full nobody is listening.
        let _ = self.orders.try_send(Order::Play(play, Instant::now()));
    }

    /// Holds the audio device only while there is something to play for.
    pub fn listen(&mut self, on: bool) {
        if on != self.listening {
            self.listening = on;
            if !on {
                let _ = self.orders.try_send(Order::Hush);
            }
            let _ = self.control.send(Control::Listen(on));
        }
    }
}

fn run(orders: mpsc::Receiver<Order>, controls: mpsc::Receiver<Control>, broken: mpsc::Sender<Control>) {
    let mixer = Arc::new(Mutex::new((Mixer::new(), orders)));
    keep_open(&controls, &PAUSES.map(Duration::from_secs), |number| {
        open(&mixer, &broken, number).inspect_err(|error| bevy::log::warn!("No sound: {error}")).ok()
    });
}

/// Holds a stream while the app listens. One that breaks or can't be opened is tried again after each of the pauses.
fn keep_open<S>(controls: &mpsc::Receiver<Control>, pauses: &[Duration], mut open: impl FnMut(u32) -> Option<S>) {
    let mut stream: Option<S> = None;
    let (mut number, mut tries, mut opened) = (0, 0, Instant::now());
    let mut again: Option<Instant> = None;
    loop {
        let control = match again {
            Some(due) => match controls.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(control) => Some(control),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match controls.recv() {
                Ok(control) => Some(control),
                Err(_) => return,
            },
        };
        match control {
            Some(Control::Listen(true)) if stream.is_some() => continue,
            Some(Control::Listen(true)) => tries = 0,
            Some(Control::Broken(which)) if which != number || stream.is_none() => continue,
            Some(Control::Listen(false)) => {
                if stream.is_some() {
                    thread::sleep(Duration::from_secs_f32(FADE + 0.05));
                }
                (stream, again) = (None, None);
                continue;
            }
            Some(Control::Broken(_)) => {
                stream = None;
                // One that worked for a while is no part of the trouble before.
                if pauses.last().is_some_and(|longest| opened.elapsed() > *longest) {
                    tries = 0;
                }
            }
            None => {}
        }
        // Gives the system time to pick another device.
        if !matches!(control, Some(Control::Broken(_))) {
            number += 1;
            stream = open(number);
            opened = Instant::now();
        }
        again = None;
        if stream.is_none() {
            again = pauses.get(tries).map(|pause| Instant::now() + *pause);
            tries += 1;
        }
    }
}

type Shared = Arc<Mutex<(Mixer, mpsc::Receiver<Order>)>>;

fn open(mixer: &Shared, broken: &mpsc::Sender<Control>, number: u32) -> Result<Stream, Box<dyn std::error::Error>> {
    let device = cpal::default_host().default_output_device().ok_or("there is no audio device")?;
    let supported = device.default_output_config()?;
    let mut config = supported.config();
    if let SupportedBufferSize::Range { min, max } = *supported.buffer_size() {
        config.buffer_size = BufferSize::Fixed(BUFFER.clamp(min, max.max(min)));
    }
    let start = |config: &StreamConfig| -> Result<Stream, Box<dyn std::error::Error>> {
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config, mixer, broken, number),
            SampleFormat::I16 => build::<i16>(&device, config, mixer, broken, number),
            SampleFormat::I24 => build::<I24>(&device, config, mixer, broken, number),
            SampleFormat::I32 => build::<i32>(&device, config, mixer, broken, number),
            SampleFormat::U8 => build::<u8>(&device, config, mixer, broken, number),
            SampleFormat::U16 => build::<u16>(&device, config, mixer, broken, number),
            other => return Err(format!("{other} audio devices are not supported").into()),
        }?;
        stream.play()?;
        Ok(stream)
    };
    start(&config).or_else(|_| {
        config.buffer_size = BufferSize::Default;
        start(&config)
    })
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    mixer: &Shared,
    broken: &mpsc::Sender<Control>,
    number: u32,
) -> Result<Stream, cpal::BuildStreamError> {
    let (mixer, broken) = (mixer.clone(), broken.clone());
    let (rate, channels) = (config.sample_rate as f32, usize::from(config.channels.max(1)));
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            // Only one stream exists at a time, so this never has to wait.
            let Ok(mut shared) = mixer.lock() else { return out.fill(T::EQUILIBRIUM) };
            let (mixer, orders) = &mut *shared;
            mixer.obey(orders);
            for frame in out.chunks_mut(channels) {
                let [left, right] = mixer.next(rate);
                match frame {
                    [only] => *only = T::from_sample((left + right) / 2.0),
                    [a, b, rest @ ..] => {
                        (*a, *b) = (T::from_sample(left), T::from_sample(right));
                        rest.fill(T::EQUILIBRIUM);
                    }
                    [] => {}
                }
            }
        },
        move |error| {
            if !matches!(error, StreamError::BufferUnderrun) {
                let _ = broken.send(Control::Broken(number));
            }
        },
        None,
    )
}

struct Voice {
    play: Play,
    at: f64,
    /// Goes from 1 to 0 once something else takes over.
    left: f32,
    leaving: bool,
}

pub struct Mixer {
    sounds: Vec<synth::Sound>,
    voices: Vec<Voice>,
    /// Goes from 1 to 0 while everything fades out.
    fade: f32,
    hushed: bool,
    tape: Option<Tape>,
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            sounds: Cue::ALL.map(synth::make).into(),
            voices: Vec::with_capacity(VOICES),
            fade: 1.0,
            hushed: false,
            tape: None,
        }
    }

    /// Does what came in since the last buffer.
    fn obey(&mut self, orders: &mpsc::Receiver<Order>) {
        for order in orders.try_iter() {
            match order {
                Order::Play(play, since) if since.elapsed() < LATE => self.play(play),
                Order::Play(..) => {}
                Order::Track(track) => self.tape = Some(Tape::new(track)),
                Order::Hush => self.hush(),
            }
        }
        if let Some(tape) = &mut self.tape {
            tape.catch_up();
            if tape.is_over() {
                self.tape = None;
            }
        }
    }

    pub fn play(&mut self, play: Play) {
        if std::mem::take(&mut self.hushed) {
            self.voices.clear();
            self.fade = 1.0;
        }
        // The opening can be skipped and a launch can fail. The long sounds then make room for what comes next.
        for voice in &mut self.voices {
            voice.leaving |= matches!(voice.play.cue, Cue::Start | Cue::Launch);
        }
        if self.voices.len() < VOICES {
            self.voices.push(Voice { play, at: 0.0, left: 1.0, leaving: false });
        }
    }

    pub fn hush(&mut self) {
        self.hushed = true;
    }

    /// The next frame for a device running at `rate`.
    pub fn next(&mut self, rate: f32) -> [f32; 2] {
        let mut mix = [0.0; 2];
        let sounds = &self.sounds;
        self.voices.retain_mut(|voice| {
            let sound = &sounds[voice.play.cue as usize];
            let (index, part) = (voice.at as usize, voice.at.fract() as f32);
            let Some(now) = sound.get(index) else { return false };
            if voice.leaving {
                voice.left -= 1.0 / (FADE * rate);
                if voice.left <= 0.0 {
                    return false;
                }
            }
            let gain = voice.play.gain * voice.left * voice.left;
            let after = sound.get(index + 1).unwrap_or(&[0.0; 2]);
            for side in 0..2 {
                mix[side] += (now[side] + (after[side] - now[side]) * part) * gain;
            }
            voice.at += f64::from(voice.play.pitch * synth::RATE as f32 / rate);
            true
        });
        if self.hushed {
            self.fade = (self.fade - 1.0 / (FADE * rate)).max(0.0);
        }
        // A track is as loud as it was made and stops by itself, so it needs neither the limit nor the fade.
        let tape = self.tape.as_mut().map_or([0.0; 2], |tape| tape.next(rate));
        [0, 1].map(|side| (limit(mix[side] * self.fade * self.fade) + tape[side]).clamp(-1.0, 1.0))
    }
}

/// Leaves normal levels alone and bends the rest, so that many sounds at once never clip.
fn limit(value: f32) -> f32 {
    const KNEE: f32 = 0.6;
    let over = value.abs() - KNEE;
    if over <= 0.0 { value } else { (KNEE + (1.0 - KNEE) * (over / (1.0 - KNEE)).tanh()).copysign(value) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays with a pretend device. `works` says for each time whether it opens, and `act` gets the numbers of all tries.
    fn pretend(works: fn(u32) -> bool, act: impl FnOnce(&mpsc::Sender<Control>, &mpsc::Receiver<u32>)) {
        let (control, controls) = mpsc::channel();
        let (tried, tries) = mpsc::channel();
        let device = thread::spawn(move || {
            keep_open(&controls, &[Duration::from_millis(5); 3], |number| {
                tried.send(number).unwrap();
                works(number).then_some(())
            });
        });
        act(&control, &tries);
        drop(control);
        device.join().unwrap();
    }

    const SOON: Duration = Duration::from_secs(5);
    const QUIET: Duration = Duration::from_millis(200);

    #[test]
    fn a_device_that_comes_back_late_is_found() {
        pretend(
            |number| number == 1 || number == 4,
            |control, tries| {
                control.send(Control::Listen(true)).unwrap();
                assert_eq!(tries.recv_timeout(SOON), Ok(1));
                control.send(Control::Broken(1)).unwrap();
                assert_eq!([2, 3, 4], [(); 3].map(|()| tries.recv_timeout(SOON).unwrap()));
                // An old message about the one before.
                control.send(Control::Broken(1)).unwrap();
                assert!(tries.recv_timeout(QUIET).is_err());
            },
        );
    }

    #[test]
    fn it_gives_up_until_it_is_asked_again() {
        pretend(
            |_| false,
            |control, tries| {
                control.send(Control::Listen(true)).unwrap();
                assert_eq!([1, 2, 3, 4], [(); 4].map(|()| tries.recv_timeout(SOON).unwrap()));
                assert!(tries.recv_timeout(QUIET).is_err());
                control.send(Control::Listen(true)).unwrap();
                assert_eq!(tries.recv_timeout(SOON), Ok(5));
                control.send(Control::Listen(false)).unwrap();
                thread::sleep(QUIET);
                tries.try_iter().for_each(drop);
                assert!(tries.recv_timeout(QUIET).is_err(), "nobody listens");
            },
        );
    }
}
