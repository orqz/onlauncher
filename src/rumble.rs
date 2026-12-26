//! Short taps in the controller, for the few things that are worth feeling.
use crate::{sound::Cue, state::App};
use bevy::{
    input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest},
    prelude::*,
};
use onlauncher_core::desk;
use std::time::Duration;

/// Milliseconds, then the strength of the heavy and of the light motor.
fn tap(cue: Cue) -> Option<(u64, f32, f32)> {
    match cue {
        Cue::Launch => Some((220, 0.35, 0.25)),
        Cue::Error => Some((130, 0.45, 0.0)),
        Cue::Toggle | Cue::Shelf => Some((28, 0.0, 0.3)),
        _ => None,
    }
}

/// Runs before the sound takes the cue.
pub fn follow(app: Res<App>, mut taps: MessageWriter<GamepadRumbleRequest>) {
    // Somebody may be holding the controller while a script takes screenshots.
    if !app.gamepad || !app.config.comfort.rumble || desk::is_scripted() {
        return;
    }
    let Some(((time, strong_motor, weak_motor), gamepad)) = app.cue.and_then(tap).zip(app.pad) else { return };
    let intensity = GamepadRumbleIntensity { strong_motor, weak_motor };
    taps.write(GamepadRumbleRequest::Add { duration: Duration::from_millis(time), intensity, gamepad });
}
