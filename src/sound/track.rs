//! Sound that comes in piece by piece while it plays, such as that of a trailer.
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    mpsc,
};

/// Frames per second of what comes in.
pub const RATE: u32 = onlauncher_core::meta::trailer::SOUND_RATE;
/// How many frames one piece should have.
pub const PIECE: usize = 1024;
/// About half a second.
const PIECES: usize = 24;
/// Seconds to get loud or silent in, so that stopping never clicks.
const RAMP: f32 = 0.03;
/// Seconds it may be behind the picture before the rest is skipped.
const BEHIND: f64 = 0.25;

pub type Piece = Vec<[f32; 2]>;

/// Shared by the picture, which leads, and the mixer, which follows and says how far it got.
pub struct Track {
    pieces: Mutex<mpsc::Receiver<Piece>>,
    playing: AtomicBool,
    over: AtomicBool,
    gain: AtomicU32,
    /// Frame that belongs to the picture on screen.
    wanted: AtomicU64,
    heard: AtomicU64,
}

impl Track {
    pub fn new() -> (Self, mpsc::SyncSender<Piece>) {
        let (sender, pieces) = mpsc::sync_channel(PIECES);
        let track = Self {
            pieces: Mutex::new(pieces),
            playing: AtomicBool::new(false),
            over: AtomicBool::new(false),
            gain: AtomicU32::new(0),
            wanted: AtomicU64::new(0),
            heard: AtomicU64::new(0),
        };
        (track, sender)
    }

    /// Says where the picture is, in seconds, and whether it moves.
    pub fn lead(&self, playing: bool, at: f64) {
        self.wanted.store((at.max(0.0) * f64::from(RATE)) as u64, Relaxed);
        self.playing.store(playing, Relaxed);
    }

    pub fn set_gain(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Relaxed);
    }

    /// Seconds that were handed to the audio device.
    pub fn heard(&self) -> f64 {
        self.heard.load(Relaxed) as f64 / f64::from(RATE)
    }

    pub fn end(&self) {
        self.over.store(true, Relaxed);
    }
}

/// The mixer's side of a track.
pub struct Tape {
    track: std::sync::Arc<Track>,
    piece: Piece,
    /// The next frame in the piece, and the part of the way to the one after it.
    at: usize,
    part: f32,
    now: [f32; 2],
    next: [f32; 2],
    taken: u64,
    level: f32,
}

impl Tape {
    pub fn new(track: std::sync::Arc<Track>) -> Self {
        Self { track, piece: vec![], at: 0, part: 1.0, now: [0.0; 2], next: [0.0; 2], taken: 0, level: 0.0 }
    }

    /// It ended and went silent.
    pub fn is_over(&self) -> bool {
        self.track.over.load(Relaxed) && self.level == 0.0
    }

    fn pull(&mut self) -> bool {
        if self.at >= self.piece.len() {
            let piece = self.track.pieces.try_lock().ok().and_then(|pieces| pieces.try_recv().ok());
            let Some(piece) = piece.filter(|piece| !piece.is_empty()) else { return false };
            (self.piece, self.at) = (piece, 0);
        }
        self.now = std::mem::replace(&mut self.next, self.piece[self.at]);
        self.at += 1;
        self.taken += 1;
        true
    }

    /// Skips what should have been heard already. Call it now and then.
    pub fn catch_up(&mut self) {
        let wanted = self.track.wanted.load(Relaxed);
        if wanted > self.taken + (BEHIND * f64::from(RATE)) as u64 {
            while self.taken < wanted && self.pull() {}
        }
        self.track.heard.store(self.taken, Relaxed);
    }

    /// The next frame for a device running at `rate`.
    pub fn next(&mut self, rate: f32) -> [f32; 2] {
        let playing = self.track.playing.load(Relaxed) && !self.track.over.load(Relaxed);
        let step = 1.0 / (RAMP * rate);
        self.level = if playing { (self.level + step).min(1.0) } else { (self.level - step).max(0.0) };
        if self.level == 0.0 {
            return [0.0; 2];
        }
        self.part += RATE as f32 / rate;
        while self.part >= 1.0 {
            if !self.pull() {
                // Nothing came in time. It goes on from here once there is more.
                self.part = 1.0;
                self.level = 0.0;
                return [0.0; 2];
            }
            self.part -= 1.0;
        }
        let gain = f32::from_bits(self.track.gain.load(Relaxed)) * self.level;
        [0, 1].map(|side| (self.now[side] + (self.next[side] - self.now[side]) * self.part) * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn tape(seconds: f64) -> (Tape, Arc<Track>) {
        let (track, sender) = Track::new();
        let count = (seconds * f64::from(RATE)) as usize;
        // Every frame says when it belongs.
        let frames: Piece = (0..count).map(|at| [at as f32 / RATE as f32; 2]).collect();
        sender.try_send(frames).unwrap();
        track.set_gain(1.0);
        let track = Arc::new(track);
        (Tape::new(track.clone()), track)
    }

    #[test]
    fn plays_at_its_own_speed_on_any_device() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let (mut tape, track) = tape(2.0);
            track.lead(true, 0.0);
            let last = (0..rate as usize).map(|_| tape.next(rate)).last().unwrap();
            tape.catch_up();
            assert!((track.heard() - 1.0).abs() < 0.001 && (last[0] - 1.0).abs() < 0.001, "{rate} {last:?}");
        }
    }

    #[test]
    fn pausing_goes_silent_and_keeps_the_place() {
        let (mut tape, track) = tape(2.0);
        track.lead(false, 0.0);
        assert_eq!(tape.next(48_000.0), [0.0; 2]);
        assert_eq!(tape.taken, 0);
        track.lead(true, 0.0);
        (0..24_000).for_each(|_| _ = tape.next(48_000.0));
        track.lead(false, 0.5);
        (0..4_800).for_each(|_| _ = tape.next(48_000.0));
        let taken = tape.taken;
        assert_eq!(tape.next(48_000.0), [0.0; 2]);
        assert!(tape.taken == taken && taken < 26_000, "{taken}");
        track.end();
        assert!(tape.is_over());
    }

    #[test]
    fn late_sound_catches_up_with_the_picture() {
        let (mut tape, track) = tape(2.0);
        track.lead(true, 0.1);
        tape.catch_up();
        assert_eq!(tape.taken, 0);
        track.lead(true, 1.0);
        tape.catch_up();
        assert_eq!((tape.taken, track.heard()), (48_000, 1.0));
        // There is no more than this.
        track.lead(true, 9.0);
        tape.catch_up();
        assert_eq!(tape.next(48_000.0), [0.0; 2]);
        assert_eq!(track.heard(), 2.0);
    }
}
