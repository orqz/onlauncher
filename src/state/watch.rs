//! Watching a trailer on the page of a game.
use super::{Action, App, Button, Strip};
use crate::{sound::Cue, worker::Worker};
use onlauncher_core::meta::trailer::ffmpeg;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// Also when it has to wait for more on the way.
    Loading,
    Playing,
    Failed,
}

/// The trailer that fills the screen.
#[derive(Clone, PartialEq, Debug)]
pub struct Trailer {
    /// The game it belongs to.
    game: String,
    pub address: String,
    pub stage: Stage,
    pub paused: bool,
    /// Goes up with every press, so that the controls show again.
    pub presses: u32,
}

impl Trailer {
    pub(super) fn new(game: String, address: String) -> Self {
        Self { game, address, stage: Stage::Loading, paused: false, presses: 0 }
    }
}

impl App {
    /// Plays the trailer here, or opens its page when that is not possible.
    pub(super) fn trailer(&mut self) {
        self.watch(ffmpeg().is_some());
    }

    fn watch(&mut self, plays_here: bool) {
        let Some((game, details)) = self.game().and_then(|game| Some((&game.id, self.detail(game)?))) else {
            return self.fail("No trailer found for this game");
        };
        match (&details.trailer, &details.trailer_url) {
            (Some(address), _) if plays_here && self.page_open => {
                let (game, address) = (game.clone(), address.clone());
                self.trailer = Some(Trailer::new(game, address));
                // Where the focus is after coming back.
                let button = self.buttons().iter().position(|button| *button == Button::Trailer);
                (self.strip, self.focus) = (Strip::Buttons, button.unwrap_or(0));
            }
            (_, Some(url)) => {
                let url = url.clone();
                self.open_url(&url);
            }
            _ => self.fail("No trailer found for this game"),
        }
    }

    pub(super) fn act_trailer(&mut self, action: Action, worker: &Worker) {
        let Some(trailer) = &mut self.trailer else { return };
        trailer.presses += 1;
        match action {
            Action::Back => self.trailer = None,
            Action::Accept | Action::Trailer if trailer.stage == Stage::Failed => {
                self.trailer = None;
                self.watch(false);
            }
            Action::Accept | Action::Trailer => trailer.paused = !trailer.paused,
            Action::Play => {
                self.trailer = None;
                self.start(worker);
            }
            _ => {}
        }
    }

    pub fn close_trailer(&mut self) {
        self.trailer = None;
        self.touch();
    }

    /// Closes it when its page is not there any more, whatever took it away.
    pub fn keep_trailer(&mut self) {
        let Some(trailer) = &self.trailer else { return };
        let here = self.is_film(&trailer.game)
            || self.page_open && !self.launching && self.game().is_some_and(|game| game.id == trailer.game);
        if !here {
            self.close_trailer();
        }
    }

    pub fn trailer_failed(&mut self, why: &str) {
        bevy::log::warn!("The trailer can't be played: {why}");
        self.cue = Some(Cue::Error);
        self.set_trailer_stage(Stage::Failed);
    }

    pub fn set_trailer_stage(&mut self, stage: Stage) {
        if let Some(trailer) = self.trailer.as_mut().filter(|trailer| trailer.stage != stage) {
            trailer.stage = stage;
            self.touch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Msg;
    use onlauncher_core::{Config, Details, Game, LaunchTarget, Source};

    fn watching() -> App {
        let game = |id: &str| Game {
            id: id.into(),
            title: id.into(),
            source: Source::Local,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let mut app = App { config: Config::default(), ..Default::default() };
        app.receive(Msg::Library(vec![game("cake"), game("pie")]));
        let id = app.game().unwrap().id.clone();
        let details = Details { trailer: Some("a".into()), trailer_url: Some("b".into()), ..Default::default() };
        app.receive(Msg::Details(id, Ok(details)));
        app.open_page();
        app.watch(true);
        assert_eq!(app.trailer.as_ref().map(|t| (t.address.as_str(), t.stage)), Some(("a", Stage::Loading)));
        app
    }

    fn act(app: &mut App, action: Action) {
        app.act(action, &Worker::default());
        app.keep_trailer();
    }

    #[test]
    fn accept_pauses_and_back_closes() {
        let mut app = watching();
        assert_eq!(app.button(), Some(Button::Trailer));
        for paused in [true, false] {
            act(&mut app, Action::Accept);
            assert_eq!(app.trailer.as_ref().map(|t| t.paused), Some(paused));
        }
        // These would move the focus behind it.
        for action in [Action::Left, Action::Down, Action::Favourite, Action::Shelf] {
            act(&mut app, action);
        }
        assert!(app.trailer.is_some() && app.config.favourites.is_empty() && !app.menu);
        app.cue = None;
        act(&mut app, Action::Back);
        assert!(app.trailer.is_none() && app.page_open);
        assert_eq!((app.button(), app.cue), (Some(Button::Trailer), Some(Cue::Back)));
    }

    #[test]
    fn it_ends_with_everything_that_leaves_the_page() {
        let leave: [fn(&mut App); 5] = [
            |app| act(app, Action::TabStep(1)),
            |app| app.launching = true,
            |app| app.selected = 1 - app.selected,
            |app| app.receive(Msg::Library(vec![])),
            |app| app.page_open = false,
        ];
        for (index, leave) in leave.into_iter().enumerate() {
            let mut app = watching();
            app.keep_trailer();
            assert!(app.trailer.is_some());
            leave(&mut app);
            app.keep_trailer();
            assert!(app.trailer.is_none(), "{index}");
        }
    }

    #[test]
    fn play_ends_it() {
        let mut app = watching();
        let need = onlauncher_core::Requirement { name: "BIOS".into(), ready: Some(false), hint: String::new() };
        let id = app.game().unwrap().id.clone();
        // Keeps the test from starting anything.
        app.receive(Msg::Needs(id, vec![need]));
        act(&mut app, Action::Play);
        assert_eq!((app.trailer.is_none(), app.page.nudge), (true, 1));
    }

    #[test]
    fn a_failure_is_said_once() {
        let mut app = watching();
        app.trailer_failed("no reason");
        assert_eq!((app.cue.take(), app.trailer.as_ref().map(|t| t.stage)), (Some(Cue::Error), Some(Stage::Failed)));
        act(&mut app, Action::Back);
        assert!(app.trailer.is_none() && app.toast.is_none());
    }
}
