//! Writing a line of text, on any screen: with real keys, or with a controller on a keyboard on screen. No drawing here.
//!
//! `App::write_text` is all a screen needs. The words come back when the user is done, and nothing comes back when they
//! leave.
use crate::{
    sound::Cue,
    state::{Action, App},
};
use bevy::prelude::*;
use onlauncher_core::{
    letters::{Key, Typist},
    pad::Place,
};

/// What is to be written.
pub struct Blank {
    /// Stands above the text, such as "Your note".
    pub name: String,
    /// What is there already.
    pub text: String,
    /// The most letters that are of use.
    pub longest: usize,
    /// It is never shown.
    pub secret: bool,
}

impl Blank {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), text: String::new(), longest: 200, secret: false }
    }
}

type Done = Box<dyn FnOnce(&mut App, String) + Send + Sync>;

pub struct Writing {
    pub name: String,
    pub typist: Typist,
    /// The keyboard on screen is shown. A real key puts it away.
    pub keys: bool,
    /// The words go to another program at once, so they are not shown here.
    pub live: bool,
    /// How often a letter came from the keyboard on screen.
    pub sent: u32,
    done: Done,
    /// A button that was pressed here and may still be held.
    held: Option<Place>,
}

/// Seconds a button is held until its other job starts, and from one deleted letter to the next.
const HOLD: f32 = 0.4;
const RUN: f32 = 0.055;

impl App {
    /// Lets the user write. `done` gets the text, without spaces around it. It may be empty.
    pub fn write_text(&mut self, blank: Blank, done: impl FnOnce(&mut App, String) + Send + Sync + 'static) {
        let typist = Typist::new(self.layout, &blank.text, blank.longest, blank.secret);
        let keys = self.gamepad;
        self.writing =
            Some(Writing { name: blank.name, typist, keys, live: false, sent: 0, done: Box::new(done), held: None });
        self.cue = Some(Cue::Open);
        self.touch();
    }

    /// Shows the keyboard for another program. Whoever asks for it presses the keys on it.
    #[cfg(target_os = "linux")]
    pub fn write_elsewhere(&mut self) {
        // Starts with something in it, or the first letter would be a capital.
        let typist = Typist::new(self.layout, " ", usize::MAX, false);
        self.writing = Some(Writing {
            name: String::new(),
            typist,
            keys: true,
            live: true,
            sent: 0,
            done: Box::new(|_, _| {}),
            held: None,
        });
        self.touch();
    }

    pub fn act_writing(&mut self, action: Action) {
        let gamepad = self.gamepad;
        let Some(writing) = &mut self.writing else { return };
        if let Action::Letter(row, column) = action {
            writing.typist.point(row, column);
        } else {
            writing.keys = gamepad;
        }
        writing.held = None;
        let typist = &mut writing.typist;
        let moved = |moved| if moved { Cue::Move } else { Cue::Edge };
        self.cue = Some(match action {
            Action::Back => {
                self.writing = None;
                Cue::Back
            }
            Action::Play => return self.finish_writing(),
            Action::Accept if !writing.keys => return self.finish_writing(),
            Action::Accept | Action::Letter(..) => {
                if typist.choice.is_none() && matches!(typist.focus().key, Key::Letter(_)) {
                    writing.sent += 1;
                    writing.held = Some(Place::Bottom);
                }
                if typist.press() {
                    return self.finish_writing();
                }
                Cue::Choose
            }
            Action::Left | Action::Right if !writing.keys => moved(typist.walk(action == Action::Right)),
            Action::Left => moved(typist.step(-1, 0)),
            Action::Right => moved(typist.step(1, 0)),
            Action::Up | Action::Down if !writing.keys => return,
            Action::Up => moved(typist.step(0, -1)),
            Action::Down => moved(typist.step(0, 1)),
            Action::TabStep(step) => moved(typist.walk(step > 0)),
            Action::PageStep(-1) => {
                typist.shift();
                Cue::Toggle
            }
            Action::PageStep(_) => {
                typist.turn_page();
                Cue::Toggle
            }
            Action::Shelf => {
                writing.held = Some(Place::Left);
                moved(typist.delete())
            }
            Action::Trailer => {
                typist.put(' ');
                Cue::Choose
            }
            _ => return,
        });
        // Moving through other forms of a letter goes on while the button is held.
        if let Some(writing) = &mut self.writing
            && writing.typist.choice.is_some()
        {
            writing.held = Some(Place::Bottom);
        }
    }

    fn finish_writing(&mut self) {
        let Some(writing) = self.writing.take() else { return };
        self.cue = Some(Cue::Choose);
        (writing.done)(self, writing.typist.text().trim().to_owned());
        self.touch();
    }

    /// Letters from real keys, or from the clipboard.
    pub fn write_in(&mut self, text: &str) {
        let Some(writing) = &mut self.writing else { return };
        writing.keys = false;
        writing.typist.choice = None;
        text.chars().for_each(|letter| writing.typist.put(letter));
        self.touch();
    }

    /// Takes back a letter, or a whole word.
    pub fn rub_out(&mut self, word: bool) {
        let Some(writing) = &mut self.writing else { return };
        writing.keys = false;
        let typist = &mut writing.typist;
        typist.delete();
        while word && typist.before().is_some_and(|letter| letter != ' ') {
            typist.delete();
        }
        self.touch();
    }

    /// `down` is how long the button that was pressed last is held.
    fn hold_key(&mut self, down: f32, dt: f32) {
        let Some(writing) = &mut self.writing else { return };
        let typist = &mut writing.typist;
        match writing.held {
            // The form in focus when the button comes up is the one.
            Some(_) if down == 0.0 => {
                writing.held = None;
                if typist.choice.is_some() {
                    typist.press();
                    self.cue = Some(Cue::Choose);
                    self.touch();
                }
            }
            Some(Place::Bottom) if down >= HOLD && typist.choice.is_none() => {
                if typist.hold() {
                    self.cue = Some(Cue::Open);
                    self.touch();
                } else {
                    writing.held = None;
                }
            }
            Some(Place::Left) if down >= HOLD => {
                let times = ((down - HOLD) / RUN) as u32 - ((down - dt - HOLD).max(0.0) / RUN) as u32;
                if (0..times).any(|_| typist.delete()) {
                    self.cue = Some(Cue::Move);
                    self.touch();
                }
            }
            _ => {}
        }
    }
}

/// Follows the button that is held.
pub fn tend(time: Res<Time>, mut app: ResMut<App>) {
    let Some(held) = app.writing.as_ref().and_then(|writing| writing.held) else { return };
    let down = app.down[held as usize];
    app.hold_key(down, time.delta_secs().min(0.05));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Worker;
    use onlauncher_core::Config;

    fn open(text: &str) -> App {
        let mut app = App { config: Config::default(), ..default() };
        let blank = Blank { text: text.into(), longest: 12, ..Blank::new("Your note") };
        app.write_text(blank, |app, text| app.say(text));
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
    }

    fn text(app: &App) -> String {
        app.writing.as_ref().map(|writing| writing.typist.text()).unwrap_or_default()
    }

    #[test]
    fn a_controller_writes_and_only_done_keeps_it() {
        let mut app = open("no");
        let before = (app.tab, app.selected, app.zone);
        // Starts in the middle, on the h.
        go(&mut app, &[Action::Trailer, Action::Accept, Action::Left, Action::Accept, Action::Shelf]);
        assert_eq!(text(&app), "no h");
        go(&mut app, &[Action::TabStep(-1), Action::PageStep(-1), Action::Accept, Action::Play]);
        assert!(app.writing.is_none());
        assert_eq!(app.toast.take().map(|toast| toast.0).as_deref(), Some("no Gh"));
        app.write_text(Blank::new("Name"), |app, text| app.say(text));
        go(&mut app, &[Action::Accept, Action::Back]);
        assert!(app.writing.is_none() && app.toast.is_none());
        assert_eq!((app.tab, app.selected, app.zone), before);
    }

    #[test]
    fn a_real_key_puts_the_keyboard_away() {
        let mut app = open("");
        assert!(app.writing.as_ref().unwrap().keys && app.typing());
        app.gamepad = false;
        app.typed("One more\n run");
        assert!(!app.writing.as_ref().unwrap().keys);
        assert_eq!(text(&app), "One more run");
        app.erase(true);
        assert_eq!(text(&app), "One more ");
        // Now the arrows move through the text, and Enter is done.
        go(&mut app, &[Action::Left, Action::Left, Action::Left]);
        app.typed("m");
        go(&mut app, &[Action::Accept]);
        assert_eq!(app.toast.take().map(|toast| toast.0).as_deref(), Some("One momre"));
        // A click on a key leaves it there.
        app.gamepad = true;
        app.write_text(Blank::new("Name"), |_, _| {});
        app.gamepad = false;
        go(&mut app, &[Action::Letter(0, 0)]);
        assert!(app.writing.as_ref().unwrap().keys);
        assert_eq!(text(&app), "1");
    }

    #[test]
    fn holding_offers_other_letters_and_deletes_many() {
        let mut app = open("");
        go(&mut app, &[Action::Up, Action::Left, Action::Left, Action::Left]);
        go(&mut app, &[Action::Accept]);
        assert_eq!(text(&app), "E");
        app.hold_key(0.2, 0.01);
        assert_eq!(text(&app), "E");
        app.hold_key(0.41, 0.01);
        go(&mut app, &[Action::Right]);
        app.hold_key(0.8, 0.01);
        app.hold_key(0.0, 0.01);
        assert_eq!(text(&app), "É");
        // Letting go right away changes nothing.
        go(&mut app, &[Action::Accept]);
        app.hold_key(0.5, 0.01);
        app.hold_key(0.0, 0.01);
        assert_eq!(text(&app), "Ée");
        // The button that opened the keyboard may still be down.
        go(&mut app, &[Action::Down]);
        app.hold_key(0.5, 0.01);
        assert_eq!(text(&app), "Ée");
        go(&mut app, &[Action::Trailer, Action::Trailer, Action::Shelf]);
        (0..20).for_each(|frame| app.hold_key(0.4 + frame as f32 * 0.016, 0.016));
        assert_eq!(text(&app), "");
    }
}
