//! Short vibrations of the controller for the most important events.
use crate::{sound::Cue, state::App};
use bevy::{
    input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest},
    prelude::*,
};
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

/// For each cover that passes in "What should I play?".
pub fn tick(app: &App, taps: &mut MessageWriter<GamepadRumbleRequest>) {
    send(app, (18, 0.0, 0.16), taps);
}

/// Runs before the sound takes the cue.
pub fn follow(app: Res<App>, mut taps: MessageWriter<GamepadRumbleRequest>) {
    if let Some(strength) = app.cue.and_then(tap) {
        send(&app, strength, &mut taps);
    }
}

fn send(app: &App, (time, strong_motor, weak_motor): (u64, f32, f32), taps: &mut MessageWriter<GamepadRumbleRequest>) {
    let Some(gamepad) = app.pad.filter(|_| app.gamepad && app.config.comfort.rumble) else { return };
    let intensity = GamepadRumbleIntensity { strong_motor, weak_motor };
    taps.write(GamepadRumbleRequest::Add { duration: Duration::from_millis(time), intensity, gamepad });
}
