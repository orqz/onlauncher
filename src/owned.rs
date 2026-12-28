//! Games the user owns but has not installed, next to the installed ones.
use crate::{
    sound::Cue,
    state::{App, Scan},
    worker::{Msg, Worker},
};
use onlauncher_core::{
    history::History,
    library::{self, owned},
};

#[derive(Default)]
pub struct Stores {
    /// One sentence when a store could not be read.
    pub problem: Option<String>,
    /// Counts the requests, so that late answers can be told apart.
    pub asked: u64,
    /// A store was asked to install something, so the library is scanned again later.
    pub installing: bool,
}

impl App {
    /// Scans for installed games, then for the others: first the saved ones, then a new list.
    pub fn rescan(&mut self, worker: &Worker) {
        self.loading = true;
        self.stores.installing = false;
        if matches!(self.scan, Scan::Running | Scan::Again) {
            self.scan = Scan::Again;
            return;
        }
        self.scan = Scan::Running;
        self.stores.asked += 1;
        let (number, config) = (self.stores.asked, self.config.clone());
        worker.stream(move |send| {
            send(Msg::History(History::load()));
            let games = library::scan(&config);
            send(Msg::Library(games.clone()));
            send(Msg::Owned(owned::saved(&config, &games), number));
            send(Msg::Owned(owned::refresh(&config, &games, false), number));
        });
    }

    pub fn receive_owned(&mut self, owned: owned::Owned, number: u64) {
        if number == self.stores.asked {
            self.stores.problem = owned.problem;
            self.fill(None, Some(owned.games));
        }
    }

    /// Whether the selected game is not installed yet, so its main button installs it.
    pub fn installs(&self) -> bool {
        let (shown, selected) = self.current();
        shown.get(selected).is_some_and(|&at| at >= self.installed)
    }

    /// The store asks before it does anything.
    pub fn install(&mut self, worker: &Worker) {
        let Some(game) = self.game().cloned() else { return };
        self.cue = Some(Cue::Choose);
        self.stores.installing = true;
        self.say(format!("Opening {} to install {}", game.source.label(), crate::words::name(&game.title)));
        worker.run(move || Msg::Installing(owned::install(&game)));
    }

    /// A message about Steam below all games. It leads to the settings.
    pub fn steam_hint(&self) -> Option<&'static str> {
        match owned::steam_ready(&self.config) {
            false => Some("Show the Steam games you own"),
            true => self.stores.problem.as_ref().map(|_| "Steam needs a look"),
        }
    }
}
