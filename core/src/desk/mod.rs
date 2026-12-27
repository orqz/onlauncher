//! The PC around onlauncher: turning it off, its volume, the music that plays and its battery.
//!
//! Everything goes through [`Desk`]. Tests and scripted screenshots only ever get [`Pretend`], which changes nothing.
#![cfg_attr(feature = "throwaway-home", allow(dead_code))]
mod battery;
mod music;
mod network;
mod pretend;
// Left out of tests altogether, so that no mistake in one can reach the PC.
#[cfg(not(any(test, feature = "throwaway-home")))]
mod real;
#[cfg(not(any(test, feature = "throwaway-home")))]
mod run;
mod volume;

pub use battery::Charge;
pub use music::{Picture, Press, Song, sleeve};
pub use pretend::Pretend;
pub use volume::{Output, Speakers};

use crate::play::Crowd;
use std::sync::Arc;

/// Longer than any title that still fits on screen.
const LONGEST: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Sleep,
    Restart,
    Off,
}

/// Every call may take a moment, so make them from a worker.
pub trait Desk: Send + Sync {
    /// What this PC lets the user do without a password.
    fn powers(&self) -> Vec<Power>;
    fn power(&self, power: Power) -> Result<(), String>;
    /// None when the volume can't be read here.
    fn speakers(&self) -> Option<Speakers>;
    /// In percent. Outputs keep their balance between left and right.
    fn set_volume(&self, speakers: &Speakers, percent: u32) -> Result<(), String>;
    fn mute(&self, speakers: &Speakers, muted: bool) -> Result<(), String>;
    fn send_to(&self, output: &Output) -> Result<(), String>;
    /// What plays in another program, or was paused there.
    /// `before` is the player shown until now, which stays if it can.
    fn song(&self, before: Option<&str>) -> Option<Song>;
    fn press(&self, song: &Song, press: Press) -> Result<(), String>;
    /// The battery of the PC itself.
    fn battery(&self) -> Option<Charge>;
    /// Whether this PC is on a network. None when nobody can tell.
    fn online(&self) -> Option<bool>;
    /// What takes much memory, when there is little left.
    fn crowd(&self) -> Option<Crowd>;
    /// Asks one of those programs to close, by its name in that list.
    fn close(&self, program: &str) -> Result<(), String>;
}

/// The real one, or one that only pretends.
pub fn desk() -> Arc<dyn Desk> {
    #[cfg(not(any(test, feature = "throwaway-home")))]
    if !is_scripted() {
        return Arc::new(real::Real);
    }
    Arc::new(Pretend::default())
}

/// A script runs onlauncher to take screenshots, on a PC that somebody else is using.
pub fn is_scripted() -> bool {
    std::env::var_os("ONLAUNCHER_SHOTS").is_some()
}

/// Tests and scripts start nothing outside of onlauncher, on a PC that somebody else is using.
pub(crate) fn only_pretends() -> bool {
    cfg!(any(test, feature = "throwaway-home")) || is_scripted()
}

/// Text from another program, safe to show on one line.
fn tidy(text: &str) -> String {
    let line: String = text.chars().take(LONGEST).map(|c| if c.is_control() { ' ' } else { c }).collect();
    line.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_only_pretend() {
        let desk = desk();
        assert_eq!(desk.powers(), [Power::Sleep, Power::Restart, Power::Off]);
        desk.power(Power::Off).unwrap();
        let before = desk.speakers().unwrap();
        desk.set_volume(&before, 20).unwrap();
        assert_eq!(desk.speakers().unwrap().percent, 20);
    }

    #[test]
    fn text_fits_on_a_line() {
        assert_eq!(tidy(" a\nb\u{7} "), "a b");
        assert_eq!(tidy(&"é".repeat(5000)).chars().count(), LONGEST);
    }
}
