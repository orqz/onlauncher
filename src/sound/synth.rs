//! Generates every sound from sine waves and soft noise when the app starts.
//!
//! All of them share a few materials, a felt pad, a small block of wood and a little glass, tuned to notes that fit
//! together.
use super::Cue;
use std::f32::consts::{PI, TAU};

pub const RATE: u32 = 48_000;
pub type Sound = Vec<[f32; 2]>;

// Notes of D major that sound good together, in Hz.
const D3: f32 = 146.83;
const A3: f32 = 220.0;
const D4: f32 = 293.66;
const E4: f32 = 329.63;
const FS4: f32 = 369.99;
const A4: f32 = 440.0;
const B4: f32 = 493.88;
const D5: f32 = 587.33;
const E5: f32 = 659.26;
const FS5: f32 = 739.99;
const A5: f32 = 880.0;

/// The partials of a struck material: pitch, loudness and length, relative to the main one.
type Material = [(f32, f32, f32); 4];
const WOOD: Material = [(1.0, 1.0, 1.0), (2.42, 0.26, 0.5), (3.93, 0.18, 0.35), (6.7, 0.05, 0.2)];
const GLASS: Material = [(1.0, 1.0, 1.0), (2.0, 0.2, 0.7), (2.76, 0.1, 0.45), (5.4, 0.025, 0.25)];

/// Overtones above this only sound harsh.
const BRIGHTEST: f32 = 4500.0;

pub fn make(cue: Cue) -> Sound {
    let mut c;
    // The final loudness of each sound in dB, as measured by `loudness`.
    let level = match cue {
        Cue::Move => {
            c = Canvas::new(0.055);
            c.strike(0.0, A4, 0.011, 0.8, 0.0, WOOD);
            c.felt(0.0, 1500.0, 0.005, 0.5, 0.0);
            -29.0
        }
        Cue::Edge => {
            c = Canvas::new(0.1);
            c.strike(0.0, A3, 0.02, 1.0, 0.0, WOOD);
            c.felt(0.0, 600.0, 0.012, 1.0, 0.0);
            -28.0
        }
        Cue::Open => {
            c = Canvas::new(0.34);
            c.felt(0.0, 1300.0, 0.008, 0.5, 0.0);
            c.strike(0.0, D4, 0.045, 0.8, -0.2, WOOD);
            c.strike(0.06, A4, 0.075, 0.8, 0.2, GLASS);
            c.room(0.12);
            -23.0
        }
        Cue::Back => {
            c = Canvas::new(0.28);
            c.felt(0.0, 900.0, 0.009, 0.5, 0.0);
            c.strike(0.0, A4, 0.03, 0.6, 0.2, WOOD);
            c.strike(0.055, D4, 0.055, 0.8, -0.2, WOOD);
            c.room(0.08);
            -24.5
        }
        Cue::Tab => {
            c = Canvas::new(0.22);
            c.brush(0.0, 0.07, 1400.0, 0.12);
            c.strike(0.03, E4, 0.035, 0.8, -0.15, WOOD);
            c.strike(0.055, B4, 0.045, 0.45, 0.15, GLASS);
            -24.0
        }
        Cue::Toggle => {
            c = Canvas::new(0.12);
            c.felt(0.0, 2000.0, 0.005, 0.4, 0.0);
            c.strike(0.0, E5, 0.022, 0.8, 0.0, WOOD);
            -26.0
        }
        Cue::Choose => {
            c = Canvas::new(0.3);
            c.felt(0.0, 1500.0, 0.007, 0.6, 0.0);
            c.strike(0.0, D5, 0.05, 0.8, 0.0, WOOD);
            c.strike(0.012, A5, 0.075, 0.2, 0.0, GLASS);
            c.room(0.1);
            -23.0
        }
        Cue::Shelf => {
            c = Canvas::new(0.26);
            // Set down, then settling.
            c.felt(0.0, 700.0, 0.012, 0.5, 0.0);
            c.strike(0.0, A3, 0.03, 0.9, 0.0, WOOD);
            c.strike(0.085, FS4, 0.045, 0.55, 0.1, WOOD);
            c.felt(0.085, 1200.0, 0.006, 0.25, 0.1);
            -23.5
        }
        Cue::Error => {
            c = Canvas::new(0.36);
            c.felt(0.0, 600.0, 0.012, 0.7, 0.0);
            c.strike(0.0, E4 * 0.75, 0.045, 0.8, 0.0, WOOD);
            c.felt(0.12, 600.0, 0.012, 0.5, 0.0);
            c.strike(0.12, E4 * 0.75 * 0.944, 0.065, 0.9, 0.0, WOOD);
            -22.5
        }
        Cue::Launch => {
            c = Canvas::new(2.2);
            c.felt(0.0, 900.0, 0.014, 0.9, 0.0);
            c.strike(0.0, D3, 0.16, 0.7, 0.0, WOOD);
            c.swell(0.02, D3, 0.35, 0.55, 0.3, -0.25);
            c.swell(0.02, A3 * 1.002, 0.4, 0.55, 0.24, 0.25);
            for (i, note) in [D4, A4, D5, FS5].into_iter().enumerate() {
                let side = if i % 2 == 0 { -0.35 } else { 0.35 };
                c.strike(0.05 + 0.085 * i as f32, note, 0.24 + 0.07 * i as f32, 0.42 - 0.05 * i as f32, side, GLASS);
            }
            c.room(0.3);
            -18.0
        }
        Cue::Land => {
            c = Canvas::new(0.36);
            c.felt(0.0, 420.0, 0.022, 1.0, 0.0);
            c.strike(0.0, D3, 0.05, 0.9, 0.0, WOOD);
            c.felt(0.14, 700.0, 0.008, 0.16, 0.0);
            -23.5
        }
        Cue::Peek => {
            c = Canvas::new(0.2);
            c.brush(0.0, 0.09, 1100.0, 0.1);
            c.strike(0.03, FS4, 0.03, 0.35, 0.0, WOOD);
            -28.0
        }
        Cue::Paw => {
            c = Canvas::new(0.12);
            c.felt(0.0, 900.0, 0.01, 0.8, 0.0);
            c.strike(0.0, A3, 0.02, 0.5, 0.0, WOOD);
            -26.5
        }
        Cue::Start => {
            c = Canvas::new(2.0);
            // The button is pressed, the window opens, and the parts move in.
            c.felt(0.0, 1300.0, 0.008, 0.6, 0.0);
            c.strike(0.0, D4, 0.06, 0.7, 0.1, WOOD);
            c.brush(0.0, 0.4, 800.0, 0.04);
            c.swell(0.02, D3, 0.3, 0.35, 0.26, -0.2);
            c.swell(0.02, A3, 0.35, 0.4, 0.2, 0.2);
            c.strike(0.24, A4, 0.26, 0.28, -0.3, GLASS);
            c.strike(0.38, D5, 0.28, 0.22, 0.3, GLASS);
            c.strike(0.52, E5, 0.3, 0.16, 0.0, GLASS);
            c.room(0.3);
            -21.0
        }
    };
    c.finish(level)
}

struct Canvas {
    frames: Sound,
    noise: Random,
}

impl Canvas {
    fn new(seconds: f32) -> Self {
        Self { frames: vec![[0.0; 2]; (seconds * RATE as f32) as usize], noise: Random(0x02f6_e2b1) }
    }

    /// Adds `wave(seconds since at)`, placed between left (-1) and right (1).
    fn add(&mut self, at: f32, side: f32, mut wave: impl FnMut(f32) -> f32) {
        let angle = (side + 1.0) * PI / 4.0;
        let (left, right) = (angle.cos(), angle.sin());
        for (i, frame) in self.frames.iter_mut().skip((at * RATE as f32) as usize).enumerate() {
            let value = wave(i as f32 / RATE as f32);
            frame[0] += value * left;
            frame[1] += value * right;
        }
    }

    /// A single hit. `ring` is the time it takes to fall to a third.
    fn strike(&mut self, at: f32, pitch: f32, ring: f32, level: f32, side: f32, material: Material) {
        for (ratio, share, length) in material {
            let pitch = pitch * ratio;
            if pitch < BRIGHTEST {
                // Slides down to its note, which sounds like a tap and not like a beep.
                let bend = |t: f32| t + 0.0018 * (1.0 - (-t / 0.006).exp());
                self.add(at, side, |t| {
                    (TAU * pitch * bend(t)).sin() * rise(t, 0.002) * (-t / (ring * length)).exp() * level * share
                });
            }
        }
    }

    /// A note that fades in and out.
    fn swell(&mut self, at: f32, pitch: f32, fade_in: f32, ring: f32, level: f32, side: f32) {
        self.add(at, side, |t| {
            let wave =
                (TAU * pitch * t).sin() + 0.3 * (TAU * pitch * 2.0 * t).sin() + 0.08 * (TAU * pitch * 3.0 * t).sin();
            wave * rise(t, fade_in) * (-(t - fade_in).max(0.0) / ring).exp() * level
        });
    }

    /// The dull tap of a soft pad: a very short burst of low-passed noise.
    fn felt(&mut self, at: f32, cutoff: f32, ring: f32, level: f32, side: f32) {
        self.hush(at, cutoff, level, side, |t| rise(t, 0.0015) * (-t / ring).exp());
    }

    /// A soft swish.
    fn brush(&mut self, at: f32, length: f32, cutoff: f32, level: f32) {
        self.hush(at, cutoff, level, 0.0, |t| if t < length { (PI * t / length).sin().powi(2) } else { 0.0 });
    }

    fn hush(&mut self, at: f32, cutoff: f32, level: f32, side: f32, shape: impl Fn(f32) -> f32) {
        let mut noise = Random(self.noise.next());
        let keep = 1.0 - (-TAU * cutoff / RATE as f32).exp();
        // Low-passing reduces the loudness, so darker noise is amplified.
        let level = 2.5 * level / keep.sqrt();
        let mut soft = [0.0; 3];
        self.add(at, side, |t| {
            let mut value = noise.signed();
            for stage in &mut soft {
                *stage += (value - *stage) * keep;
                value = *stage;
            }
            value * shape(t) * level
        });
    }

    /// A small, dark room: four echoes that feed each other.
    fn room(&mut self, amount: f32) {
        let mut lines = [1423, 1777, 2137, 2521].map(|length| vec![0.0_f32; length]);
        let mut dull = [0.0_f32; 4];
        for (i, frame) in self.frames.iter_mut().enumerate() {
            for (dull, line) in dull.iter_mut().zip(&lines) {
                *dull += (line[i % line.len()] - *dull) * 0.3;
            }
            let shared = dull.iter().sum::<f32>() * 0.5;
            for k in 0..4 {
                let at = i % lines[k].len();
                lines[k][at] = frame[k % 2] + (dull[k] - shared) * 0.8;
            }
            frame[0] += (dull[0] + dull[2]) * amount;
            frame[1] += (dull[1] + dull[3]) * amount;
        }
    }

    fn finish(mut self, level: f32) -> Sound {
        // Rumble below hearing only uses up headroom.
        let keep = 1.0 - TAU * 50.0 / RATE as f32;
        let (mut last, mut out) = ([0.0; 2], [0.0; 2]);
        let count = self.frames.len();
        let fade = count / 4;
        for (i, frame) in self.frames.iter_mut().enumerate() {
            let left = rise((count - 1 - i) as f32, fade as f32);
            for side in 0..2 {
                out[side] = keep * (out[side] + frame[side] - last[side]);
                last[side] = frame[side];
                frame[side] = out[side] * left;
            }
        }
        let gain = 10_f32.powf((level - loudness(&self.frames)) / 20.0);
        self.frames.iter_mut().flatten().for_each(|value| *value *= gain);
        self.frames
    }
}

/// From 0 to 1 over `length`, with a smooth start and end.
fn rise(t: f32, length: f32) -> f32 {
    0.5 - 0.5 * (PI * (t / length).clamp(0.0, 1.0)).cos()
}

/// Loudness in dB of the loudest 200 ms, which is about how long the ear integrates loudness. Weighted as in ITU-R
/// BS.1770, so low notes count for less.
pub fn loudness(sound: &[[f32; 2]]) -> f32 {
    const SHELF: [f64; 5] = [1.535_124_86, -2.691_696_19, 1.198_392_81, -1.690_659_29, 0.732_480_77];
    const LOW_CUT: [f64; 5] = [1.0, -2.0, 1.0, -1.990_047_45, 0.990_072_25];
    let mut energy = vec![0.0_f64; sound.len()];
    for side in 0..2 {
        let mut memory = [[0.0_f64; 2]; 2];
        for (frame, energy) in sound.iter().zip(&mut energy) {
            let mut value = f64::from(frame[side]);
            for ([b0, b1, b2, a1, a2], z) in [SHELF, LOW_CUT].into_iter().zip(&mut memory) {
                let out = b0 * value + z[0];
                *z = [b1 * value - a1 * out + z[1], b2 * value - a2 * out];
                value = out;
            }
            *energy += value * value;
        }
    }
    let window = RATE as usize / 5;
    let (mut sum, mut most) = (0.0, 0.0_f64);
    for i in 0..energy.len() {
        sum += energy[i];
        if i >= window {
            sum -= energy[i - window];
        }
        most = most.max(sum);
    }
    (10.0 * (most / window as f64).max(1e-12).log10()) as f32
}

/// Small and repeatable, which is enough for noise and tiny variations.
pub struct Random(pub u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// Between -1 and 1.
    pub fn signed(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}
