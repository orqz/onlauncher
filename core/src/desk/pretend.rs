//! A PC that does as it is told and is not there.
use super::*;
use crate::play::Heavy;
use std::sync::{Mutex, PoisonError};

pub struct Pretend {
    state: Mutex<State>,
}

struct State {
    speakers: Speakers,
    song: Option<Song>,
    asked: Vec<Power>,
    programs: Vec<Heavy>,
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
        let heavy = |name: &str, tenths: u64| Heavy { name: name.into(), memory: tenths * 100_000_000 };
        let programs = vec![heavy("firefox", 51), heavy("blender", 23)];
        Self { state: Mutex::new(State { speakers, song: Some(song), asked: vec![], programs }) }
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

    fn crowd(&self) -> Option<Crowd> {
        let programs = self.with(|state| state.programs.clone());
        (!programs.is_empty()).then_some(Crowd { free: 3_200_000_000, programs })
    }

    fn close(&self, program: &str) -> Result<(), String> {
        self.with(|state| state.programs.retain(|other| other.name != program));
        Ok(())
    }

    fn battery(&self) -> Option<Charge> {
        None
    }
}
