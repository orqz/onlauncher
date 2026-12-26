//! Games the user owns but has not installed, next to the ones that are.
use crate::{
    sound::Cue,
    state::{App, Scan},
    worker::{Msg, Worker},
};
use bevy::platform::collections::HashSet;
use onlauncher_core::{
    Game,
    history::History,
    library::{
        self,
        owned::{self, OwnedGame},
    },
};

#[derive(Default)]
pub struct Stores {
    /// One sentence when a store did not answer the way it should.
    pub problem: Option<String>,
    /// Counts the questions, so that late answers can be told apart.
    pub asked: u64,
    /// A store was asked to install something, so the library is worth another look.
    pub installing: bool,
}

impl App {
    /// Looks for installed games, then for the others: first those known from last time, then what is new.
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
        let (mut step, mut games) = (0, vec![]);
        worker.keep_running(move || {
            step += 1;
            match step {
                1 => Some(Msg::History(History::load())),
                2 => {
                    games = library::scan(&config);
                    Some(Msg::Library(games.clone()))
                }
                3 => Some(Msg::Owned(owned::saved(&config, &games), number)),
                4 => Some(Msg::Owned(owned::refresh(&config, &games, false), number)),
                _ => None,
            }
        });
    }

    pub fn receive_owned(&mut self, owned: owned::Owned, number: u64) {
        if number == self.stores.asked {
            self.stores.problem = owned.problem;
            self.fill(None, Some(owned.games.into_iter().map(|owned| owned.game).collect()));
        }
    }

    /// Puts new games in the place of the old ones, where there are any. Selections stay on their games.
    pub fn fill(&mut self, installed: Option<Vec<Game>>, owned: Option<Vec<Game>>) {
        let selected = |shown: &[usize], at: usize| shown.get(at).map(|&at| self.games[at].id.clone());
        let home = selected(&self.shown, self.selected);
        let grid = selected(&self.grid.shown, self.grid.selected);
        let before = self.games.split_off(self.installed);
        if let Some(installed) = installed {
            self.games = installed;
        }
        let known: HashSet<&str> = self.games.iter().map(|game| game.id.as_str()).collect();
        let mut owned = owned.unwrap_or(before);
        owned.retain(|game| !known.contains(game.id.as_str()));
        drop(known);
        self.installed = self.games.len();
        self.games.append(&mut owned);
        self.history.fill(&mut self.games);
        self.list(home);
        self.fill_grid(grid);
        self.fill_you();
    }

    /// The selected game is not installed yet, so its main button installs it.
    pub fn installs(&self) -> bool {
        let (shown, selected) = self.current();
        shown.get(selected).is_some_and(|&at| at >= self.installed)
    }

    /// The store asks before it does anything.
    pub fn install(&mut self, worker: &Worker) {
        let Some(game) = self.game().cloned() else { return };
        self.cue = Some(Cue::Choose);
        self.stores.installing = true;
        self.say(format!("Opening {} to install {}", game.source.label(), game.title));
        worker.run(move || Msg::Installing(owned::install(&OwnedGame { game })));
    }

    /// What there is to say about Steam below all games. It leads to the settings.
    pub fn steam_hint(&self) -> Option<&'static str> {
        match owned::steam_ready(&self.config) {
            false => Some("Show the Steam games you own"),
            true => self.stores.problem.as_ref().map(|_| "Steam needs a look"),
        }
    }
}
