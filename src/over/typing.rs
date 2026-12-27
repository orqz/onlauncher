//! Writing in the window of another program with a controller, and moving the mouse there.
//!
//! What is typed goes out key by key, as each one is pressed. Only the user's own press of Enter sends a message.
use super::{
    hand::{Hand, Press},
    pads::Button,
    surface::{Click, Mouse},
};
use crate::{
    parts::{Fade, Flow, dark_pill, filling, label, prompt::prompt},
    state::App,
    theme,
    views::writing as keyboard,
    writing::Writing,
};
use bevy::prelude::*;
use onlauncher_core::{
    letters::{Key, Typist},
    pad::{Brand, Place},
    typing::Visit,
};

/// Seconds a button is held until its other job starts, and from one deleted letter to the next.
const HOLD: f32 = 0.4;
const RUN: f32 = 0.055;
/// A stick at rest is never quite in the middle.
const REST: f32 = 0.15;
/// Of the mouse with the stick all the way out, per second.
const SPEED: f32 = 1500.0;
const SCROLL: f32 = 900.0;

pub struct Typing {
    /// None once it is over.
    pub visit: Option<Visit>,
    hand: Hand,
    mouse: Option<Mouse>,
    /// The confirm button clicks, since the mouse was moved last.
    pub clicks: bool,
    sticks: [Vec2; 2],
    held: Option<(Place, f32)>,
}

impl Typing {
    pub fn new(visit: Visit, hand: Hand, mouse: Option<Mouse>) -> Self {
        Self { visit: Some(visit), hand, mouse, clicks: false, sticks: default(), held: None }
    }

    pub fn hints(&self, app: &App) -> Hints {
        let keys = app.writing.as_ref().is_some_and(|writing| writing.keys);
        Hints { keys, clicks: self.clicks || !keys, brand: app.brand }
    }

    pub fn lean(&mut self, tilt: Vec2, right: bool) {
        self.sticks[right as usize] = tilt;
    }

    /// Whether the left stick scrolls, as there are no keys to move between.
    pub fn scrolls(&self, app: &App) -> bool {
        app.writing.as_ref().is_none_or(|writing| !writing.keys)
    }

    pub fn go(&mut self, way: Button, app: &mut App) {
        let Some(writing) = app.writing.as_mut().filter(|writing| writing.keys) else { return };
        self.clicks = false;
        let (right, down) = match way {
            Button::Left => (-1, 0),
            Button::Right => (1, 0),
            Button::Up => (0, -1),
            Button::Down => (0, 1),
            Button::Place(_) => return,
        };
        // The other forms of a letter are in one row.
        if writing.typist.choice.is_none() || right != 0 {
            writing.typist.step(right, down);
        }
        app.touch();
    }

    /// `place` is the job of the button.
    pub fn press(&mut self, place: Place, app: &mut App) {
        let Some(writing) = &mut app.writing else { return };
        self.held = Some((place, 0.0));
        let clicks = self.clicks || !writing.keys;
        match place {
            Place::Bottom | Place::Left if clicks => {
                if let Some(mouse) = &mut self.mouse {
                    mouse.press(Some(if place == Place::Bottom { Click::Left } else { Click::Right }));
                }
            }
            Place::SmallLeft => writing.keys = !writing.keys,
            place => press(writing, place).into_iter().for_each(|press| self.hand.press(press)),
        }
        app.touch();
    }

    pub fn let_go(&mut self, place: Place, app: &mut App) {
        if let Some(mouse) = &mut self.mouse {
            mouse.press(None);
        }
        if self.held.take_if(|(held, _)| *held == place).is_some()
            && let Some(writing) = &mut app.writing
            && writing.typist.choice.is_some()
        {
            // The form in focus when the button comes up is the one.
            writing.typist.press();
            writing.typist.before().into_iter().for_each(|letter| self.hand.press(Press::Letter(letter)));
            app.touch();
        }
    }

    pub fn tend(&mut self, dt: f32, app: &mut App) {
        let [left, right] = self.sticks.map(curve);
        if right != Vec2::ZERO {
            self.clicks = true;
            if let Some(mouse) = &self.mouse {
                mouse.go(right * SPEED * dt);
            }
        }
        if left.y != 0.0
            && self.scrolls(app)
            && let Some(mouse) = &self.mouse
        {
            mouse.scroll((left.y * SCROLL * dt).into());
        }
        let (Some((place, down)), Some(writing)) = (&mut self.held, &mut app.writing) else { return };
        let before = *down;
        *down += dt;
        if self.clicks || !writing.keys || *down < HOLD {
            return;
        }
        let presses = match place {
            Place::Bottom if before < HOLD => hold(&mut writing.typist),
            Place::Left => {
                let times = ((*down - HOLD) / RUN) as usize - ((before - HOLD).max(0.0) / RUN) as usize;
                (0..times).flat_map(|_| press(writing, Place::Left)).collect()
            }
            _ => vec![],
        };
        if !presses.is_empty() {
            presses.into_iter().for_each(|press| self.hand.press(press));
            app.touch();
        }
    }
}

/// What is worth telling now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hints {
    keys: bool,
    clicks: bool,
    /// Its signs are shown.
    brand: Brand,
}

pub fn draw(hints: Hints, fresh: bool, app: &App, root: Entity, commands: &mut Commands) -> Entity {
    let top = if hints.keys { keyboard::live_bottom() + 20.0 } else { 40.0 };
    let line = Node { justify_content: JustifyContent::Center, top: px(top), height: px(64), ..filling() };
    let node =
        Node { align_items: AlignItems::Center, column_gap: px(30), padding: UiRect::horizontal(px(30)), ..default() };
    let mut pairs = vec![
        (Place::SmallLeft, if hints.keys { "Hide keys" } else { "Show keys" }),
        (Place::Right, "Back to the game"),
    ];
    if hints.clicks {
        pairs.splice(0..0, [(Place::Bottom, "Click"), (Place::Left, "Right click")]);
    }
    let signs: Vec<_> = pairs.into_iter().map(|(place, words)| (app.sign(place), words)).collect();
    let mut hint = commands.spawn((line, ChildOf(root)));
    if fresh {
        hint.insert((Flow::arrive(0, Vec2::new(0.0, -30.0)), Fade(0.0)));
    } else {
        hint.insert((Flow::here(), Fade(1.0)));
    }
    hint.with_children(|line| {
        line.spawn(dark_pill(node)).with_children(|pill| {
            pill.spawn(label("Right stick: mouse", 23.0, 600, theme::WHITE));
            for (sign, words) in signs {
                let pair = Node { align_items: AlignItems::Center, column_gap: px(12), ..default() };
                pill.spawn(pair).with_children(|pair| {
                    pair.spawn(prompt(sign, 32.0, theme::WHITE));
                    pair.spawn(label(words, 23.0, 600, theme::WHITE));
                });
            }
        });
    });
    hint.id()
}

/// Slow near the middle, for small things.
fn curve(tilt: Vec2) -> Vec2 {
    let far = ((tilt.length().min(1.0) - REST) / (1.0 - REST)).max(0.0);
    tilt.normalize_or_zero() * far * far
}

/// What a press does to the keyboard on screen, and the keys that go out for it.
fn press(writing: &mut Writing, place: Place) -> Vec<Press> {
    let typist = &mut writing.typist;
    match place {
        Place::Bottom => match typist.focus().key {
            Key::Letter(_) => {
                typist.press();
                writing.sent += 1;
                typist.before().map(Press::Letter).into_iter().collect()
            }
            Key::Delete => press(writing, Place::Left),
            Key::Space => press(writing, Place::Top),
            Key::Done => vec![Press::Enter],
            Key::Shift | Key::Page => {
                typist.press();
                vec![]
            }
        },
        // The other program may have more text than what was written here.
        Place::Left => {
            typist.delete();
            vec![Press::Delete]
        }
        Place::Top => {
            typist.put(' ');
            vec![Press::Letter(' ')]
        }
        Place::SmallRight => vec![Press::Enter],
        Place::LeftShoulder => vec![Press::Left],
        Place::RightShoulder => vec![Press::Right],
        Place::LeftTrigger => {
            typist.shift();
            vec![]
        }
        Place::RightTrigger => {
            typist.turn_page();
            vec![]
        }
        Place::Right | Place::SmallLeft => vec![],
    }
}

/// Offers the other forms of the letter that was just typed, and takes that letter back.
fn hold(typist: &mut Typist) -> Vec<Press> {
    if typist.hold() { vec![Press::Delete] } else { vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::Config;

    fn app() -> App {
        let mut app = App { config: Config::default(), ..default() };
        app.write_elsewhere();
        app
    }

    #[test]
    fn only_enter_sends() {
        let mut app = app();
        let writing = app.writing.as_mut().unwrap();
        // The keyboard starts on the h, in small letters.
        assert_eq!(press(writing, Place::Bottom), [Press::Letter('h')]);
        for place in Place::ALL {
            let sends = press(writing, place).contains(&Press::Enter);
            assert_eq!(sends, place == Place::SmallRight, "{place:?}");
        }
        for row in 0..5 {
            for column in 0..11 {
                writing.typist.point(row, column);
                let key = writing.typist.focus().key;
                assert_eq!(press(writing, Place::Bottom).contains(&Press::Enter), key == Key::Done, "{key:?}");
            }
        }
    }

    #[test]
    fn deletes_more_than_was_typed_here() {
        let mut app = app();
        let writing = app.writing.as_mut().unwrap();
        for _ in 0..4 {
            assert_eq!(press(writing, Place::Left), [Press::Delete]);
        }
    }

    #[test]
    fn holding_trades_a_letter_for_another_form() {
        let mut app = app();
        let typist = &mut app.writing.as_mut().unwrap().typist;
        typist.point(1, 2);
        typist.press();
        assert_eq!(hold(typist), [Press::Delete]);
        typist.step(1, 0);
        typist.press();
        assert_eq!(typist.before(), Some('é'));
        // Nothing else looks like an h.
        typist.point(2, 5);
        typist.press();
        assert_eq!(hold(typist), []);
    }

    #[test]
    fn the_stick_rests_in_the_middle() {
        assert_eq!(curve(Vec2::new(0.1, -0.1)), Vec2::ZERO);
        assert!((curve(Vec2::new(-1.0, 0.0)) + Vec2::X).length() < 0.001);
        assert!(curve(Vec2::new(0.5, 0.0)).x < 0.25);
    }
}
