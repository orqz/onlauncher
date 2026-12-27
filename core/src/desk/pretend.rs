//! A PC that does as it is told and is not there.
use super::*;
use std::sync::{Mutex, PoisonError};

pub struct Pretend {
    state: Mutex<State>,
}

struct State {
    speakers: Speakers,
    song: Option<Song>,
    asked: Vec<Power>,
}

impl Default for Pretend {
    fn default() -> Self {
        let outputs = ["Headphones", "TV", "Speakers"].map(|name| Output { id: name.into(), name: name.into() });
        let speakers = Speakers { percent: 60, muted: false, channels: vec![39322; 2], at: 0, outputs: outputs.into() };
        let song = Song {
            player: "pretend".into(),
            title: "Midnight Drive".into(),
            artist: "Kite Club".into(),
            playing: true,
            can_go_back: true,
            can_go_on: true,
            ..Song::default()
        };
        Self { state: Mutex::new(State { speakers, song: Some(song), asked: vec![] }) }
    }
}

impl Pretend {
    /// What it was asked to do to the PC, oldest first.
    pub fn asked(&self) -> Vec<Power> {
        self.with(|state| state.asked.clone())
    }

    fn with<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Desk for Pretend {
    fn powers(&self) -> Vec<Power> {
        vec![Power::Sleep, Power::Restart, Power::Off]
    }

    fn power(&self, power: Power) -> Result<(), String> {
        self.with(|state| state.asked.push(power));
        Ok(())
    }

    fn speakers(&self) -> Option<Speakers> {
        Some(self.with(|state| state.speakers.clone()))
    }

    fn set_volume(&self, _: &Speakers, percent: u32) -> Result<(), String> {
        self.with(|state| state.speakers.percent = percent);
        Ok(())
    }

    fn mute(&self, _: &Speakers, muted: bool) -> Result<(), String> {
        self.with(|state| state.speakers.muted = muted);
        Ok(())
    }

    fn send_to(&self, output: &Output) -> Result<(), String> {
        self.with(|state| {
            let at = state.speakers.outputs.iter().position(|known| known == output);
            state.speakers.at = at.ok_or("It is not there any more")?;
            Ok(())
        })
    }

    fn song(&self, _: Option<&str>) -> Option<Song> {
        self.with(|state| state.song.clone())
    }

    fn press(&self, _: &Song, press: Press) -> Result<(), String> {
        self.with(|state| {
            if let Some(song) = state.song.as_mut().filter(|_| press == Press::Pause) {
                song.playing = !song.playing;
            }
        });
        Ok(())
    }

    fn online(&self) -> Option<bool> {
        Some(true)
    }

    fn battery(&self) -> Option<Charge> {
        None
    }
}
