//! The interface sounds: which one is played for an event, and how often.
mod output;
mod synth;
pub mod track;

use crate::state::App;
use bevy::prelude::*;
use output::{Output, Play};
use std::{sync::Arc, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    Move,
    /// The end of a list or screen.
    Edge,
    Open,
    Back,
    Tab,
    /// A setting was changed.
    Toggle,
    Choose,
    Shelf,
    Launch,
    Error,
    /// The start-up animation: the controller lands, the cat looks around, a paw is put down, the window opens.
    Land,
    Peek,
    Paw,
    Start,
}

impl Cue {
    /// In the order of the declaration, as `cue as usize` is the index here.
    const ALL: [Cue; 14] = [
        Cue::Move,
        Cue::Edge,
        Cue::Open,
        Cue::Back,
        Cue::Tab,
        Cue::Toggle,
        Cue::Choose,
        Cue::Shelf,
        Cue::Launch,
        Cue::Error,
        Cue::Land,
        Cue::Peek,
        Cue::Paw,
        Cue::Start,
    ];
}

/// Seconds of the start-up animation, in which the window can still get the focus.
const GREETING: f32 = 1.5;
/// Held directions move up to 20 times a second, and a sound for half of them is enough.
const MOVE_GAP: f32 = 0.09;
/// Moves closer together than this are one run, which gets quieter as it goes on.
const RUN: f32 = 0.2;
/// Longer than the wait before a held direction repeats, so the edge is heard only once.
const EDGE_GAP: f32 = 0.45;
const OTHER_GAP: f32 = 0.05;
/// How long to stay silent after a launch if the game never comes to the front.
const LAUNCH: f32 = 20.0;

pub fn plugin(app: &mut bevy::app::App) {
    let mut output = Output::new();
    // Opened before the first frame, so that the start-up animation has sound.
    output.listen(app.world().get_resource::<App>().is_none_or(|app| app.config.sound.on));
    app.insert_resource(Speaker { output, repeats: RepeatLimit::default(), greeting: 0.0 })
        .add_systems(Update, speak.after(crate::rumble::follow));
}

#[derive(Resource)]
pub struct Speaker {
    output: Output,
    repeats: RepeatLimit,
    /// Seconds since the start, during the start-up animation.
    greeting: f32,
}

impl Speaker {
    /// The track follows the switch and the volume from now on.
    pub fn follow(&self, track: Arc<track::Track>) {
        self.output.follow(track);
    }
}

/// The overall volume, or None while sound is off.
pub fn gain(settings: &onlauncher_core::Sound) -> Option<f32> {
    let volume = if settings.volume.is_finite() { settings.volume.clamp(0.0, 1.0) } else { 0.0 };
    // Squared, which is closer to perceived loudness.
    (settings.on && volume > 0.0).then_some(volume * volume)
}

fn speak(time: Res<Time<Real>>, window: Option<Single<&Window>>, mut app: ResMut<App>, mut speaker: ResMut<Speaker>) {
    // Taking the cue changes nothing on screen.
    let cue = app.bypass_change_detection().cue.take();
    let speaker = &mut *speaker;
    // There is no window while a game runs.
    let focused = window.is_some_and(|window| window.focused);
    let volume = gain(&app.config.sound);
    let wanted = volume.is_some();
    let on = wanted && focused;
    speaker.output.listen(on || (wanted && speaker.greeting < GREETING));
    speaker.greeting = (speaker.greeting + time.delta_secs().min(0.033)).min(GREETING);
    if !focused || app.playing.is_none() {
        speaker.repeats.launched = None;
    }
    if let Some(play) = cue.filter(|_| on).and_then(|cue| speaker.repeats.pick(cue, time.elapsed())) {
        speaker.output.play(Play {
            gain: play.gain * volume.unwrap_or(0.0),
            pitch: play.pitch * app.config.sound.tone.pitch(),
            ..play
        });
    }
}

/// Limits repeated sounds.
struct RepeatLimit {
    last: [Option<Duration>; Cue::ALL.len()],
    /// Moves in the current run.
    run: u32,
    last_move: Option<Duration>,
    launched: Option<Duration>,
    random: synth::Random,
}

impl Default for RepeatLimit {
    fn default() -> Self {
        Self { last: default(), run: 0, last_move: None, launched: None, random: synth::Random(0x9e37_79b9) }
    }
}

impl RepeatLimit {
    fn pick(&mut self, cue: Cue, now: Duration) -> Option<Play> {
        let since = |then: Option<Duration>| then.map_or(f32::MAX, |then| now.saturating_sub(then).as_secs_f32());
        if cue == Cue::Error {
            self.launched = None;
        } else if since(self.launched) < LAUNCH {
            return None;
        }
        let gap = match cue {
            Cue::Move => MOVE_GAP,
            Cue::Edge => EDGE_GAP,
            _ => OTHER_GAP,
        };
        let too_soon = since(self.last[cue as usize]) < gap;
        if cue == Cue::Move {
            self.run = if since(self.last_move) < RUN { self.run + 1 } else { 0 };
            self.last_move = Some(now);
        }
        // Skipped ones count as well, so the edge stays silent for as long as it is pushed.
        if !too_soon || cue == Cue::Edge {
            self.last[cue as usize] = Some(now);
        }
        if too_soon {
            return None;
        }
        if cue == Cue::Launch {
            self.launched = Some(now);
        }
        // Random variation in semitones and dB.
        let (detune, uneven) = match cue {
            Cue::Move => (0.5, 1.2),
            Cue::Edge | Cue::Toggle => (0.25, 0.8),
            Cue::Launch | Cue::Start | Cue::Land => (0.0, 0.0),
            _ => (0.1, 0.4),
        };
        let quieter = if cue == Cue::Move { (self.run as f32 * 1.2).min(8.0) } else { 0.0 };
        Some(Play {
            cue,
            gain: 10_f32.powf((self.random.signed() * uneven - quieter) / 20.0),
            pitch: 2_f32.powf(self.random.signed() * detune / 12.0),
        })
    }
}

#[cfg(test)]
mod tests;
