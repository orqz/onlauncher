//! Controller, keyboard and mouse all become the same actions.
use crate::{
    aside::Trip,
    backdrop::Boot,
    state::{Action, App},
    views::Screen,
    worker::Worker,
};
use bevy::{
    input::{
        ButtonState,
        keyboard::KeyboardInput,
        mouse::{MouseScrollUnit, MouseWheel},
    },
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
    (GamepadButton::LeftTrigger2, Action::PageStep(-1)),
    (GamepadButton::RightTrigger2, Action::PageStep(1)),
    (GamepadButton::DPadLeft, Action::Left),
    (GamepadButton::DPadRight, Action::Right),
    (GamepadButton::DPadUp, Action::Up),
    (GamepadButton::DPadDown, Action::Down),
];

const KEYS: [(KeyCode, Action); 19] = [
    (KeyCode::Slash, Action::Search),
    (KeyCode::Enter, Action::Accept),
    (KeyCode::Escape, Action::Back),
    (KeyCode::Backspace, Action::Back),
    (KeyCode::Space, Action::Play),
    (KeyCode::KeyX, Action::Shelf),
    (KeyCode::KeyT, Action::Trailer),
    (KeyCode::KeyQ, Action::TabStep(-1)),
    (KeyCode::KeyE, Action::TabStep(1)),
    (KeyCode::Tab, Action::TabStep(1)),
    (KeyCode::KeyF, Action::Favourite),
    (KeyCode::BracketLeft, Action::PageStep(-1)),
    (KeyCode::BracketRight, Action::PageStep(1)),
    (KeyCode::PageUp, Action::PageStep(-1)),
    (KeyCode::PageDown, Action::PageStep(1)),
    (KeyCode::ArrowLeft, Action::Left),
    (KeyCode::ArrowRight, Action::Right),
    (KeyCode::ArrowUp, Action::Up),
    (KeyCode::ArrowDown, Action::Down),
];

/// What still does something while letters are typed.
const WHILE_TYPING: [KeyCode; 7] = [
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::Tab,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
];

const DIRECTIONS: [Action; 4] = [Action::Left, Action::Right, Action::Up, Action::Down];

/// Seconds before a held direction starts to run.
const PATIENCE: f32 = 0.24;
/// Items per second when a held direction starts to run, and at full speed.
const SPEEDS: (f32, f32) = (6.0, 20.0);
/// Layout units for one notch of the wheel.
const NOTCH: f32 = 120.0;

/// A held direction runs through items at an even speed. `App::lean` has the way to the next one.
#[derive(Default)]
pub struct Held {
    direction: Option<Action>,
    age: f32,
    /// How much of the way to the next item is done.
    part: f32,
}

impl Held {
    /// Returns how many items to move now.
    fn step(&mut self, direction: Option<Action>, dt: f32) -> u32 {
        if direction != self.direction {
            // Letting go rounds to the nearest item, so nothing turns back noticeably.
            let last = (self.part > 0.5) as u32;
            *self = Self { direction, ..default() };
            return if direction.is_none() { last } else { 0 };
        }
        self.age += dt;
        if direction.is_none() || self.age < PATIENCE {
            return 0;
        }
        let run = ((self.age - PATIENCE) / 0.9).min(1.0);
        self.part += (SPEEDS.0 + (SPEEDS.1 - SPEEDS.0) * run * run) * dt;
        let whole = self.part.floor();
        self.part -= whole;
        whole as u32
    }
}

/// Scrolling with the wheel or a touchpad, spread over frames so that it is smooth on every screen.
/// Pass `delta` to `motion::ScrollView::scroll`.
#[derive(Resource, Default)]
pub struct Scroll {
    /// Layout units to move in this frame. Positive goes down or to the right.
    pub delta: Vec2,
    wheel: Vec2,
    touchpad: Vec2,
    /// Notches that did not make a whole item yet, from -0.5 to 0.5.
    part: f32,
}

impl Scroll {
    /// For things that move one at a time: how many items to move in this frame.
    fn items(&mut self, dt: f32) -> i32 {
        self.part += (self.delta.x + self.delta.y) / NOTCH;
        let whole = self.part.round();
        self.part -= whole;
        if self.delta == Vec2::ZERO {
            self.part = crate::theme::approach(self.part, 0.0, 12.0, dt);
        }
        whole as i32
    }
}

pub fn scroll(
    time: Res<Time>,
    scale: Res<UiScale>,
    window: Single<&Window>,
    mut turned: MessageReader<MouseWheel>,
    mut scroll: ResMut<Scroll>,
) {
    for turn in turned.read() {
        let amount = -Vec2::new(turn.x, turn.y);
        match turn.unit {
            MouseScrollUnit::Line => scroll.wheel += amount * NOTCH,
            MouseScrollUnit::Pixel => scroll.touchpad += amount / (window.scale_factor() * scale.0),
        }
    }
    if !window.focused {
        *scroll = default();
        return;
    }
    let dt = time.delta_secs();
    let scroll = &mut *scroll;
    scroll.delta = Vec2::ZERO;
    // A notch is a jump that needs smoothing. Fingers are smooth already and want to be followed closely.
    for (left, speed) in [(&mut scroll.wheel, 17.0), (&mut scroll.touchpad, 45.0)] {
        let now = if left.length() < 0.5 { *left } else { *left * (1.0 - (-speed * dt).exp()) };
        *left -= now;
        scroll.delta += now;
    }
}

/// Puts what is typed into the search or the field that is open, and `read` leaves these keys alone. Runs before it, so
/// that the key that opens the search is not typed.
pub fn write(
    keys: Res<ButtonInput<KeyCode>>,
    window: Option<Single<&Window>>,
    mut pressed: MessageReader<KeyboardInput>,
    mut app: ResMut<App>,
) {
    if !app.typing() || !window.is_some_and(|window| window.focused) {
        return pressed.clear();
    }
    use KeyCode::*;
    let control = keys.any_pressed([ControlLeft, ControlRight, SuperLeft, SuperRight]);
    let shift = keys.any_pressed([ShiftLeft, ShiftRight]);
    for key in pressed.read().filter(|key| key.state == ButtonState::Pressed) {
        app.gamepad = false;
        match (key.key_code, &key.text) {
            (KeyV, _) if control && !key.repeat => app.paste(),
            (Insert, _) if shift && !key.repeat => app.paste(),
            (Backspace, _) => app.erase(control),
            // Some letters are made with Control and Alt together.
            (_, Some(text)) if !control || keys.pressed(AltRight) => app.typed(text),
            _ => {}
        }
    }
}

pub fn read(
    time: Res<Time>,
    trip: Res<Trip>,
    mut boot: ResMut<Boot>,
    worker: Res<Worker>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut window: Single<&mut Window>,
    mut scroll: ResMut<Scroll>,
    mut app: ResMut<App>,
    mut held: Local<Held>,
) {
    // A running game owns the controller; don't move around behind it.
    if !window.focused || !boot.ready() || trip.is_deaf() {
        let pressed =
            keys.get_just_pressed().next().is_some() || pads.iter().any(|pad| pad.get_just_pressed().next().is_some());
        if window.focused && pressed {
            boot.skip();
        }
        *held = default();
        app.lean = Vec2::ZERO;
        return;
    }
    if keys.pressed(KeyCode::AltLeft) && keys.just_pressed(KeyCode::F4) {
        return app.act(Action::Quit, &worker);
    }
    if keys.just_pressed(KeyCode::F11) {
        window.mode = match window.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }

    let mut actions = vec![];
    let mut direction = None;
    let typing = app.typing();
    for (key, action) in KEYS {
        // Going to the menu would throw away half a key.
        if typing && (!WHILE_TYPING.contains(&key) || key == KeyCode::Tab && app.filling()) {
            continue;
        }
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

    let dt = time.delta_secs().min(0.05);
    let before = held.direction;
    let steps = held.step(direction, dt);
    actions.extend(direction.or(before).into_iter().flat_map(|action| std::iter::repeat_n(action, steps as usize)));
    for action in actions {
        app.act(action, &worker);
    }

    // Screens with free scrolling read `Scroll` themselves. On the others the wheel goes from item to item.
    let wheel = match Screen::of(&app) {
        Screen::Library | Screen::Front | Screen::Settings | Screen::Add => Some((Action::Up, Action::Down)),
        Screen::Page if app.viewing => Some((Action::Left, Action::Right)),
        Screen::Page => Some((Action::Up, Action::Down)),
        Screen::Deals => Some((Action::Left, Action::Right)),
        // It scrolls freely, line by line of covers.
        Screen::Search => None,
    };
    let turned = if wheel.is_some() { scroll.items(dt) } else { 0 };
    if let Some((back, on)) = wheel {
        for _ in 0..turned.unsigned_abs() {
            app.act(if turned < 0 { back } else { on }, &worker);
        }
    }
    app.lean = match held.direction {
        // In the menu a direction changes screens, one press at a time.
        _ if app.menu || app.launching => Vec2::ZERO,
        Some(Action::Left) => Vec2::new(-held.part, 0.0),
        Some(Action::Right) => Vec2::new(held.part, 0.0),
        Some(Action::Up) => Vec2::new(0.0, -held.part),
        Some(Action::Down) => Vec2::new(0.0, held.part),
        _ if matches!(Screen::of(&app), Screen::Library | Screen::Add) => Vec2::new(0.0, scroll.part),
        _ if Screen::of(&app) == Screen::Deals => Vec2::new(scroll.part, 0.0),
        _ => Vec2::ZERO,
    };
}

pub fn click(mut event: On<PointerClick>, targets: Query<&Click>, worker: Res<Worker>, mut app: ResMut<App>) {
    if let Ok(target) = targets.get(event.entity) {
        // What is around it may be a button too.
        event.propagate(false);
        app.gamepad = false;
        app.menu = false;
        app.act(target.0, &worker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_starts_after_a_moment_and_runs_evenly() {
        let mut held = Held::default();
        let dt = 1.0 / 180.0;
        assert_eq!(held.step(Some(Action::Right), dt), 0);
        assert_eq!((0..40).map(|_| held.step(Some(Action::Right), dt)).sum::<u32>(), 0);
        (0..200).for_each(|_| _ = held.step(Some(Action::Right), dt));
        let start = held.part;
        let items = (0..180).map(|_| held.step(Some(Action::Right), dt)).sum::<u32>();
        assert!((items as f32 + held.part - start - SPEEDS.1).abs() < 0.01);
        held.part = 0.7;
        assert_eq!((held.step(None, dt), held.step(None, dt)), (1, 0));
    }

    #[test]
    fn one_notch_is_one_item() {
        let mut scroll = Scroll::default();
        for wanted in [1, -1] {
            let mut items = 0;
            for frame in 0..180 {
                scroll.delta = if frame < 20 { Vec2::new(0.0, wanted as f32 * NOTCH / 20.0) } else { Vec2::ZERO };
                items += scroll.items(1.0 / 180.0);
            }
            assert_eq!((items, scroll.part), (wanted, 0.0));
        }
    }
}
