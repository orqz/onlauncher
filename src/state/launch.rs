//! Starting a game.
use super::*;

/// Ending a game that is still starting.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Ask,
    /// The next press ends it.
    Sure,
    /// It was asked to close and did not.
    Force,
}

impl App {
    /// Shows why the game is not there yet: on the start screen, or as a message once the user has left it.
    pub fn show_wait(&mut self, words: Option<String>) {
        self.toast = words.clone().filter(|_| !self.launching).map(|words| (words, f32::INFINITY));
        self.waits = words;
        self.touch();
    }

    /// Starts the game that a shortcut asked for, once the games are known.
    pub fn start_wanted(&mut self, worker: &Worker) {
        let Some(wanted) = &self.wanted else { return };
        match library::pick(&self.games, wanted) {
            Ok(game) => {
                let id = game.id.clone();
                // It replaces a game that is still starting.
                if self.launching {
                    self.close_start_screen();
                }
                let at = self.games.iter().position(|game| game.id == id).unwrap_or(0);
                self.wanted = None;
                self.open_tab(Tab::Library, worker);
                self.select_at_home(at);
                self.start(worker);
            }
            // The scan may still find it.
            Err(_) if self.scan != Scan::Idle => {}
            Err(problem) => {
                self.wanted = None;
                self.fail(problem);
            }
        }
    }

    pub fn play(&mut self, worker: &Worker) {
        if self.game().cloned().is_some_and(|game| self.blocks_game(&game)) {
            return;
        }
        if self.installs() {
            return self.install(worker);
        }
        let Some(game) = self.game() else { return };
        // The copy the user wants to play, if several stores have it.
        let game = self.stock.entries.to_start(game, &self.config).clone();
        self.start_game(game, false, worker);
    }

    /// The saves are being copied or restored, so the game has to wait. Shows a message.
    pub fn keeps_saves(&mut self, id: &str) -> bool {
        let busy = self.playing.as_deref() != Some(id) && self.saving.iter().any(|other| other == id);
        if busy {
            self.fail("The saves of this game are being copied. Try again in a moment");
        }
        busy
    }

    /// Every way to start a game ends here. With `anyway` it starts without a backup of its saves.
    pub fn start_game(&mut self, game: Game, anyway: bool, worker: &Worker) {
        if self.keeps_saves(&game.id) {
            return;
        }
        self.launching = true;
        self.toast = None;
        if self.playing.as_ref() != Some(&game.id) {
            (self.waits, self.store, self.shows_store) = (None, false, false);
            (self.stop, self.stops, self.desktop, self.shows_desktop) = (None, false, false, false);
        }
        self.cue = Some(Cue::Launch);
        // The start screen belongs to the home screen.
        self.from_page = self.page_open;
        let (shown, selected) = self.current();
        if let Some(&index) =
            shown.get(selected).filter(|_| matches!(self.tab, Tab::Search | Tab::You) || self.picker.is_some())
        {
            (self.picker, self.page_open) = (None, false);
            self.select_at_home(index);
        }
        (self.tab, self.page_open, self.menu) = (Tab::Library, false, false);
        if self.playing.as_ref() == Some(&game.id) {
            self.resume = true;
            return;
        }
        self.playing = Some(game.id.clone());
        self.resume = false;
        let config = self.config.clone();
        worker.run(move || {
            // Only this answer ends the start screen, so it has to come.
            let started = catch(|| library::launch(&game, &config, anyway));
            let sorry = || Err(Refused::Failed("The game could not be started".into()));
            let session = started.unwrap_or_else(sorry).map(Box::new);
            Msg::Launched(game, session)
        });
    }

    /// Closes the start screen, because the game is visible, ended or never started.
    pub fn close_start_screen(&mut self) {
        self.launching = false;
        if std::mem::take(&mut self.from_page) && self.tab == Tab::Library {
            self.open_page();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::*, *};

    #[test]
    fn a_failed_copy_of_the_saves_asks_before_the_game_starts() {
        let worker = Worker::default();
        let refuse = |app: &mut App| {
            (app.playing, app.launching) = (Some("a".into()), true);
            app.receive(Msg::Launched(game("a", 0, 0), Err(Refused::Saves("Cake cannot be read.".into()))));
            assert!(app.playing.is_none() && !app.launching && app.choices.is_some());
        };
        let mut app = App { config: default(), ..default() };
        app.receive(Msg::Library(vec![game("a", 0, 0)]));
        refuse(&mut app);
        app.act(Action::Back, &worker);
        assert!(app.choices.is_none() && app.playing.is_none());
        refuse(&mut app);
        // One press is enough.
        app.act(Action::Accept, &worker);
        assert!(app.choices.is_none() && app.launching);
        assert_eq!(app.playing.as_deref(), Some("a"));
    }

    #[test]
    fn a_game_waits_for_its_saves_however_it_is_started() {
        let worker = Worker::default();
        let mut app = App { config: default(), ..default() };
        app.receive(Msg::Library(vec![game("a", 0, 0), game("b", 0, 0)]));
        let at = app.games.iter().position(|game| game.id == "a").unwrap();
        app.select_at_home(at);
        app.saving = vec!["a".into()];
        let waits = |app: &mut App| {
            assert!(!app.launching && app.playing.is_none());
            assert!(app.toast.take().is_some_and(|(words, _)| words.contains("being copied")));
        };
        app.act(Action::Play, &worker);
        waits(&mut app);
        app.open_page();
        app.act(Action::Accept, &worker);
        waits(&mut app);
        assert!(app.page_open);
        // A shortcut, `--play` and another onlauncher all use this.
        app.wanted = Some("a".into());
        app.scan = Scan::Idle;
        app.start_wanted(&worker);
        waits(&mut app);
        app.start_game(game("a", 0, 0), true, &worker);
        waits(&mut app);
        // The other game does not have to wait.
        app.wanted = Some("b".into());
        app.start_wanted(&worker);
        assert_eq!((app.launching, app.playing.as_deref()), (true, Some("b")));
    }

    #[test]
    fn a_shortcut_waits_until_its_game_is_known() {
        let mut app = App { config: default(), scan: Scan::Running, wanted: Some("cake".into()), ..default() };
        let worker = Worker::default();
        app.start_wanted(&worker);
        assert!(app.wanted.is_some() && app.toast.is_none());
        app.scan = Scan::Idle;
        app.start_wanted(&worker);
        assert!(app.wanted.is_none() && app.toast.is_some() && app.playing.is_none());
    }
}
