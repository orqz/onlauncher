//! Controller, keyboard and mouse all become the same actions.
use crate::{
    backdrop::Boot,
    state::{Action, App},
    worker::Worker,
};
use bevy::{
    picking::events::PointerClick,
    prelude::*,
    window::{MonitorSelection, WindowMode},
};

/// Makes a node clickable.
#[derive(Component)]
pub struct Click(pub Action);

const PAD: [(GamepadButton, Action); 13] = [
    (GamepadButton::South, Action::Accept),
    (GamepadButton::East, Action::Back),
    (GamepadButton::West, Action::Shelf),
    (GamepadButton::North, Action::Trailer),
    (GamepadButton::Start, Action::Play),
    (GamepadButton::LeftTrigger, Action::TabStep(-1)),
    (GamepadButton::RightTrigger, Action::TabStep(1)),
    (GamepadButton::LeftTrigger2, Action::FilterStep(-1)),
    (GamepadButton::RightTrigger2, Action::FilterStep(1)),
    (GamepadButton::DPadLeft, Action::Left),
    (GamepadButton::DPadRight, Action::Right),
    (GamepadButton::DPadUp, Action::Up),
    (GamepadButton::DPadDown, Action::Down),
];

const KEYS: [(KeyCode, Action); 15] = [
    (KeyCode::Enter, Action::Accept),
    (KeyCode::Escape, Action::Back),
    (KeyCode::Backspace, Action::Back),
    (KeyCode::Space, Action::Play),
    (KeyCode::KeyX, Action::Shelf),
    (KeyCode::KeyT, Action::Trailer),
    (KeyCode::KeyQ, Action::TabStep(-1)),
    (KeyCode::KeyE, Action::TabStep(1)),
    (KeyCode::Tab, Action::TabStep(1)),
    (KeyCode::BracketLeft, Action::FilterStep(-1)),
    (KeyCode::BracketRight, Action::FilterStep(1)),
    (KeyCode::ArrowLeft, Action::Left),
    (KeyCode::ArrowRight, Action::Right),
    (KeyCode::ArrowUp, Action::Up),
    (KeyCode::ArrowDown, Action::Down),
];

const DIRECTIONS: [Action; 4] = [Action::Left, Action::Right, Action::Up, Action::Down];

/// Repeats a held direction, slowly at first and then faster.
#[derive(Default)]
pub struct Held {
    direction: Option<Action>,
    wait: f32,
    repeats: u32,
}

pub fn read(
    time: Res<Time>,
    boot: Res<Boot>,
    worker: Res<Worker>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut window: Single<&mut Window>,
    mut app: ResMut<App>,
    mut held: Local<Held>,
) {
    // A running game owns the controller; don't move around behind it.
    if !window.focused || boot.0 < 1.6 {
        held.direction = None;
        return;
    }
    if keys.just_pressed(KeyCode::F11) {
        window.mode = match window.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }

    let mut actions = vec![];
    let mut direction = None;
    for (key, action) in KEYS {
        if keys.just_pressed(key) {
            app.gamepad = false;
            actions.push(action);
        }
        if keys.pressed(key) && DIRECTIONS.contains(&action) {
            direction = Some(action);
        }
    }
    for pad in &pads {
        for (button, action) in PAD {
            if pad.just_pressed(button) {
                app.gamepad = true;
                actions.push(action);
            }
            if pad.pressed(button) && DIRECTIONS.contains(&action) {
                direction = Some(action);
            }
        }
        let stick = pad.left_stick();
        if stick.length() > 0.55 {
            let tilt = match stick.x.abs() > stick.y.abs() {
                true if stick.x < 0.0 => Action::Left,
                true => Action::Right,
                false if stick.y > 0.0 => Action::Up,
                false => Action::Down,
            };
            if held.direction != Some(tilt) && direction.is_none() {
                app.gamepad = true;
                actions.push(tilt);
            }
            direction = direction.or(Some(tilt));
        }
    }

    if direction != held.direction {
        *held = Held { direction, wait: 0.36, repeats: 0 };
    } else if let Some(action) = direction {
        held.wait -= time.delta_secs();
        if held.wait <= 0.0 {
            held.repeats += 1;
            held.wait = if held.repeats > 8 { 0.055 } else { 0.11 };
            actions.push(action);
        }
    }
    for action in actions {
        app.act(action, &worker);
    }
}

pub fn click(event: On<PointerClick>, targets: Query<&Click>, worker: Res<Worker>, mut app: ResMut<App>) {
    if let Ok(target) = targets.get(event.entity) {
        app.gamepad = false;
        app.act(target.0, &worker);
    }
}
