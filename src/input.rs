//! Controller, keyboard and mouse all become the same actions.
use crate::{
    aside::Trip,
    backdrop::Boot,
    rest::Rest,
    sheet::Page,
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
use onlauncher_core::pad::{Brand, Buttons, Place};

/// Makes a node clickable.
#[derive(Component)]
pub struct Click(pub Action);

/// Buttons of a controller by their place. What each does is in `job`, after the user's own changes.
pub const PAD: [(GamepadButton, Place); 10] = [
    (GamepadButton::South, Place::Bottom),
    (GamepadButton::East, Place::Right),
    (GamepadButton::West, Place::Left),
    (GamepadButton::North, Place::Top),
    (GamepadButton::LeftTrigger, Place::LeftShoulder),
    (GamepadButton::RightTrigger, Place::RightShoulder),
    (GamepadButton::LeftTrigger2, Place::LeftTrigger),
    (GamepadButton::RightTrigger2, Place::RightTrigger),
    (GamepadButton::Select, Place::SmallLeft),
    (GamepadButton::Start, Place::SmallRight),
];

const CROSS: [(GamepadButton, Action); 4] = [
    (GamepadButton::DPadLeft, Action::Left),
    (GamepadButton::DPadRight, Action::Right),
    (GamepadButton::DPadUp, Action::Up),
    (GamepadButton::DPadDown, Action::Down),
];

/// Keys that stand for a button, also when they are held.
const KEYS: [(KeyCode, Place); 15] = [
    (KeyCode::Enter, Place::Bottom),
    (KeyCode::NumpadEnter, Place::Bottom),
    (KeyCode::Escape, Place::Right),
    (KeyCode::Backspace, Place::Right),
    (KeyCode::KeyX, Place::Left),
    (KeyCode::KeyY, Place::Top),
    (KeyCode::KeyT, Place::Top),
    (KeyCode::KeyQ, Place::LeftShoulder),
    (KeyCode::KeyE, Place::RightShoulder),
    (KeyCode::Tab, Place::RightShoulder),
    (KeyCode::BracketLeft, Place::LeftTrigger),
    (KeyCode::PageUp, Place::LeftTrigger),
    (KeyCode::BracketRight, Place::RightTrigger),
    (KeyCode::PageDown, Place::RightTrigger),
    (KeyCode::Space, Place::SmallRight),
];

/// Keys with a job of their own, most of them for what a controller does by holding a button.
const SHORTCUTS: [(KeyCode, Action); 11] = [
    (KeyCode::ArrowLeft, Action::Left),
    (KeyCode::ArrowRight, Action::Right),
    (KeyCode::ArrowUp, Action::Up),
    (KeyCode::ArrowDown, Action::Down),
    (KeyCode::Slash, Action::Search),
    (KeyCode::KeyF, Action::Favourite),
    (KeyCode::KeyM, Action::Quick),
    (KeyCode::KeyO, Action::Options),
    (KeyCode::KeyL, Action::PutOn),
    (KeyCode::KeyP, Action::Picker),
    (KeyCode::F1, Action::Help),
];

/// What a button does when it is pressed.
fn job(place: Place) -> Action {
    match place {
        Place::Bottom => Action::Accept,
        Place::Right => Action::Back,
        Place::Left => Action::Shelf,
        Place::Top => Action::Trailer,
        Place::LeftShoulder => Action::TabStep(-1),
        Place::RightShoulder => Action::TabStep(1),
        Place::LeftTrigger => Action::PageStep(-1),
        Place::RightTrigger => Action::PageStep(1),
        Place::SmallLeft => Action::View,
        Place::SmallRight => Action::Play,
    }
}

/// The screen saver ends when something was touched this short a time ago.
const WAKING: std::time::Duration = std::time::Duration::from_millis(200);
/// Seconds back is held until the test of the controller ends.
pub const HELD_TO_LEAVE: f32 = 0.8;
/// Seconds a button is held until it does its other job.
const HOLD: f32 = 0.4;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Grip {
    #[default]
    Up,
    /// Down, and it is not clear yet whether this is a press or a hold.
    Waiting,
    /// It did its job, and has to come up before the next one.
    Spent,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Touch {
    Press,
    Hold,
}

/// Tells pressing from holding, for every button.
#[derive(Default)]
pub struct Grips([(Grip, f32); Place::ALL.len()]);

impl Grips {
    /// `holds` is whether holding this button means something here. Only then does a press wait for the button to
    /// come up again.
    fn feel(&mut self, place: Place, down: bool, holds: bool, dt: f32) -> Option<Touch> {
        let (grip, age) = &mut self.0[place as usize];
        // More than nothing from the first moment, so that this tells whether it is down.
        *age = if !down {
            0.0
        } else if *grip == Grip::Up {
            f32::EPSILON
        } else {
            *age + dt
        };
        let (next, touch) = match (*grip, down) {
            (Grip::Up, true) if holds => (Grip::Waiting, None),
            (Grip::Up, true) => (Grip::Spent, Some(Touch::Press)),
            (Grip::Waiting, true) if *age >= HOLD => (Grip::Spent, Some(Touch::Hold)),
            (Grip::Waiting, false) => (Grip::Up, Some(Touch::Press)),
            (Grip::Spent, false) => (Grip::Up, None),
            (now, _) => (now, None),
        };
        *grip = next;
        touch
    }

    /// Whatever is down now was meant for something else.
    fn spend(&mut self) {
        self.0 = [(Grip::Spent, 0.0); Place::ALL.len()];
    }

    fn ages(&self) -> [f32; Place::ALL.len()] {
        self.0.map(|(_, age)| age)
    }
}

/// What still does something while letters are typed.
const WHILE_TYPING: [KeyCode; 8] = [
    KeyCode::Enter,
    KeyCode::NumpadEnter,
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

/// Units a second with the right stick all the way down.
const FASTEST: f32 = 2600.0;

/// Tells when a controller goes, or needs to be charged.
pub fn notice(rest: Res<Rest>, mut gone: RemovedComponents<Gamepad>, mut app: ResMut<App>, mut low: Local<usize>) {
    if gone.read().count() > 0 {
        app.say("Controller disconnected");
    }
    if !rest.is_changed() {
        return;
    }
    let empty = rest.pads().iter().filter(|pad| pad.charge.is_some_and(|charge| charge.is_low())).count();
    if empty > std::mem::replace(&mut *low, empty) {
        app.say("Your controller is nearly empty");
    }
}

pub fn scroll(
    app: Res<App>,
    pads: Query<&Gamepad>,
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
    // Only where a page scrolls freely. Going from item to item is for the left one.
    if !app.covered() && (Screen::of(&app) == Screen::Search || app.listing()) {
        for pad in &pads {
            let tilt = ((pad.right_stick().y.abs() - 0.15) / 0.85).max(0.0) * -pad.right_stick().y.signum();
            scroll.delta.y += tilt * tilt.abs() * FASTEST * dt.min(0.05);
        }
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
    if app.asleep || !app.typing() || !window.is_some_and(|window| window.focused) {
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

/// What a line drawn with the right mouse button means, as a share of the height of the window.
fn stroke(line: Vec2) -> Option<Action> {
    if line.length() < 0.06 {
        return Some(Action::Back);
    }
    // Lines that go neither way mean nothing.
    match line.abs().normalize() {
        way if way.x > 0.85 => Some(Action::TabStep(if line.x > 0.0 { 1 } else { -1 })),
        way if way.y > 0.85 && line.y < 0.0 => Some(Action::Quick),
        way if way.y > 0.85 => Some(Action::Open(crate::state::Tab::Library)),
        _ => None,
    }
}

pub fn read(
    time: Res<Time>,
    trip: Res<Trip>,
    rest: Res<Rest>,
    mut boot: ResMut<Boot>,
    worker: Res<Worker>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    pads: Query<(Entity, &Gamepad, Option<&Name>)>,
    mut window: Single<&mut Window>,
    mut scroll: ResMut<Scroll>,
    mut app: ResMut<App>,
    mut held: Local<Held>,
    mut grips: Local<Grips>,
    mut typed: Local<bool>,
    mut drawn: Local<Option<Vec2>>,
) {
    // A running game owns the controller; don't move around behind it.
    if !window.focused || !boot.ready() || trip.is_deaf() {
        let pressed = keys.get_just_pressed().next().is_some()
            || pads.iter().any(|(_, pad, _)| pad.get_just_pressed().next().is_some());
        if window.focused && pressed {
            boot.skip();
        }
        *held = default();
        grips.spend();
        app.lean = Vec2::ZERO;
        return;
    }
    if app.asleep {
        // What wakes it does nothing else.
        if rest.untouched() < WAKING {
            app.asleep = false;
            app.touch();
        }
        *held = default();
        grips.spend();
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
    let mut down = [false; Place::ALL.len()];
    let typing = app.typing();
    // A letter that opened a field is not a button any more, and the other way round.
    if std::mem::replace(&mut *typed, typing) != typing {
        grips.spend();
    }
    let control =
        keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // Going to the menu would throw away half a key.
    let means = |key: KeyCode| !typing || WHILE_TYPING.contains(&key) && !(key == KeyCode::Tab && app.filling());
    let mut keyboard = false;
    for (key, place) in KEYS.into_iter().filter(|(key, _)| !control && means(*key)) {
        keyboard |= keys.just_pressed(key);
        // Everywhere else in the world this key stops a video.
        let place = if key == KeyCode::Space && app.trailer.is_some() { Place::Bottom } else { place };
        // A quick press can be over within a frame.
        down[place as usize] |= keys.pressed(key) || keys.just_pressed(key);
    }
    for (key, action) in SHORTCUTS.into_iter().filter(|(key, _)| means(*key)) {
        let action = match key {
            KeyCode::KeyF if control => Action::Search,
            KeyCode::Slash if shift => Action::Help,
            _ if control => continue,
            _ => action,
        };
        if keys.just_pressed(key) {
            keyboard = true;
            actions.push(action);
        }
        if keys.pressed(key) && DIRECTIONS.contains(&action) {
            direction = Some(action);
        }
    }
    // A right click goes back. Drawing a line with it does more.
    if mouse.just_pressed(MouseButton::Right) {
        *drawn = window.cursor_position();
    }
    let line = if mouse.just_released(MouseButton::Right) { drawn.take().zip(window.cursor_position()) } else { None };
    let gesture = match line {
        Some((from, to)) => stroke((to - from) / window.height()),
        None if mouse.just_pressed(MouseButton::Back) => Some(Action::Back),
        None => None,
    };
    // Nobody wants to quit with these.
    if let Some(action) = gesture.filter(|action| *action != Action::Back || !app.at_root()) {
        keyboard = true;
        actions.push(action);
    }
    if keyboard {
        app.gamepad = false;
    }
    for (entity, pad, name) in &pads {
        let brand = Brand::of(pad.vendor_id(), name.map_or("", |name| name.as_str()));
        if pad.get_just_pressed().next().is_some() {
            app.gamepad = true;
            app.pad = Some(entity);
            if app.brand != brand {
                app.brand = brand;
                app.touch();
            }
        }
        if app.sheet.as_ref().is_some_and(|sheet| sheet.listening) {
            if let Some((_, place)) = PAD.iter().find(|(button, _)| pad.just_pressed(*button)) {
                app.give_button(*place);
                grips.spend();
            }
            continue;
        }
        let comfort = &app.config.comfort;
        let buttons = Buttons::new(brand, comfort.swap, &comfort.buttons);
        for (button, place) in PAD {
            down[buttons.job(place) as usize] |= pad.pressed(button) || pad.just_pressed(button);
        }
        for (button, action) in CROSS {
            if pad.just_pressed(button) {
                actions.push(action);
            }
            if pad.pressed(button) {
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
                app.pad = Some(entity);
                actions.push(tilt);
            }
            direction = direction.or(Some(tilt));
        }
    }

    let dt = time.delta_secs().min(0.05);
    let testing = app.sheet.as_ref().is_some_and(|sheet| sheet.page == Page::Test);
    for place in Place::ALL {
        let other = app.held(place);
        match grips.feel(place, down[place as usize], other.is_some(), dt) {
            // There every button only shows itself. Holding back leaves.
            Some(_) if testing => {}
            Some(Touch::Press) => actions.push(job(place)),
            Some(Touch::Hold) => actions.extend(other),
            None => {}
        }
    }
    app.down = grips.ages();
    if testing {
        actions.clear();
        if app.down[Place::Right as usize] >= HELD_TO_LEAVE || keys.just_pressed(KeyCode::Escape) {
            app.close_sheet();
            grips.spend();
        }
        *held = default();
        return;
    }
    let before = held.direction;
    let steps = held.step(direction, dt);
    actions.extend(direction.or(before).into_iter().flat_map(|action| std::iter::repeat_n(action, steps as usize)));
    for action in actions {
        app.act(action, &worker);
    }

    // Screens with free scrolling read `Scroll` themselves. On the others the wheel goes from item to item.
    if app.covered() {
        scroll.delta = Vec2::ZERO;
    }
    let wheel = match Screen::of(&app) {
        _ if app.covered() => None,
        _ if app.choices.is_some() => Some((Action::Up, Action::Down)),
        Screen::Library | Screen::Front | Screen::Settings | Screen::Options | Screen::Add => {
            Some((Action::Up, Action::Down))
        }
        Screen::Page if app.trailer.is_some() || app.listing() || app.is_reading() => None,
        Screen::Page if app.viewing => Some((Action::Left, Action::Right)),
        Screen::Page => Some((Action::Up, Action::Down)),
        Screen::Price if app.trailer.is_some() => None,
        // Not up and down, which would stop at the buttons.
        Screen::Price => Some((Action::PageStep(-1), Action::PageStep(1))),
        Screen::Deals if app.market.covers() => Some((Action::Up, Action::Down)),
        Screen::Deals => Some((Action::Left, Action::Right)),
        Screen::Picker | Screen::Review => Some((Action::Up, Action::Down)),
        Screen::You if app.you.is_shelf() => Some((Action::Left, Action::Right)),
        Screen::You => Some((Action::Up, Action::Down)),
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
        _ if app.menu || app.launching || app.covered() => Vec2::ZERO,
        Some(Action::Left) => Vec2::new(-held.part, 0.0),
        Some(Action::Right) => Vec2::new(held.part, 0.0),
        Some(Action::Up) => Vec2::new(0.0, -held.part),
        Some(Action::Down) => Vec2::new(0.0, held.part),
        _ if Screen::of(&app) == Screen::You && app.you.is_shelf() => Vec2::new(scroll.part, 0.0),
        _ if matches!(Screen::of(&app), Screen::Library | Screen::Add | Screen::You) => Vec2::new(0.0, scroll.part),
        _ if Screen::of(&app) == Screen::Deals && !app.market.covers() => Vec2::new(scroll.part, 0.0),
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
    fn lines_of_the_mouse() {
        assert_eq!(stroke(Vec2::new(0.01, 0.0)), Some(Action::Back));
        assert_eq!(stroke(Vec2::new(-0.3, 0.05)), Some(Action::TabStep(-1)));
        assert_eq!(stroke(Vec2::new(0.02, -0.3)), Some(Action::Quick));
        assert_eq!(stroke(Vec2::new(0.2, 0.2)), None);
    }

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
    fn pressing_and_holding_are_two_things() {
        let mut grips = Grips::default();
        let mut feel = |down: &[bool], holds| {
            let touches = down.iter().filter_map(|down| grips.feel(Place::Left, *down, holds, 0.1));
            touches.collect::<Vec<_>>()
        };
        // Without another job it acts at once, and only once.
        assert_eq!(feel(&[true], false), [Touch::Press]);
        assert_eq!(feel(&[true; 9], false), []);
        assert_eq!(feel(&[false, true, true], true), []);
        assert_eq!(feel(&[false], true), [Touch::Press]);
        assert_eq!(feel(&[true; 9], true), [Touch::Hold]);
        assert_eq!(feel(&[false, false], true), []);
        // What was down before something else had the controller does nothing when it comes up.
        grips.feel(Place::Top, true, true, 0.1);
        grips.spend();
        assert_eq!([true, false].map(|down| grips.feel(Place::Top, down, true, 0.5)), [None, None]);
        assert_eq!(grips.feel(Place::Top, true, false, 0.1), Some(Touch::Press));
    }

    #[test]
    fn every_key_and_button_is_used_once() {
        let mut keys: Vec<_> = KEYS.iter().map(|(key, _)| key).chain(SHORTCUTS.iter().map(|(key, _)| key)).collect();
        let count = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), count);
        assert!(Place::ALL.iter().all(|place| PAD.iter().filter(|(_, other)| other == place).count() == 1));
        assert!(
            Place::ALL.iter().all(|place| *place == Place::SmallLeft || KEYS.iter().any(|(_, other)| other == place))
        );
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
