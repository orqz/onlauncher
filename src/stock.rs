//! The data behind the list of games: copies from several stores joined to one entry, and the facts about each game for
//! sorting, filters and search. Slow parts run in the background and arrive one by one.
use crate::{
    drawn::{self, Drawn},
    state::App,
    worker::{Msg, Worker, catch},
};
use bevy::platform::collections::{HashMap, HashSet};
use onlauncher_core::{
    Game,
    history::{History, now},
    library::{
        self,
        arrange::Shown,
        copies::{self, Entries},
        disk::{self, Drive, Sizes},
        facts::{self, AllFacts, Facts},
        search::Index,
    },
    meta::pictures,
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

/// Between two requests to a website.
const PAUSE: Duration = Duration::from_secs(4);
/// Until the next check whether a game is still running.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Stock {
    /// Games as their stores describe them.
    pub installed: Vec<Game>,
    owned: Vec<Game>,
    history: History,
    pub entries: Entries,
    pub facts: AllFacts,
    pub drives: Vec<Drive>,
    /// By game id, for games without pictures of their own.
    pub drawn: HashMap<String, Drawn>,
    /// For the search. Built again when it is needed after a change.
    pub index: Option<Index>,
    /// The background work does not know the current games yet.
    due: bool,
    /// Counts the runs, so that late answers can be told apart and old threads stop.
    round: Arc<AtomicU64>,
    /// A game runs, so the background work pauses.
    busy: Arc<AtomicBool>,
}

/// Results of the background threads.
pub enum Found {
    Facts(AllFacts),
    Added(BTreeMap<String, u64>),
    One(String, Box<Facts>),
    Size(String, Option<u64>),
    Drives(Vec<Drive>),
    Drawn(String, Drawn),
    /// A game with pictures from Steam.
    Pictures(Box<Game>),
}

impl App {
    /// Everything needed to choose from the library.
    pub fn all(&self) -> Shown<'_> {
        Shown { games: &self.games, installed: self.installed, config: &self.config, facts: &self.stock.facts }
    }

    /// Replaces the installed games, the owned ones, or both. Selections stay on their games.
    pub fn fill(&mut self, installed: Option<Vec<Game>>, owned: Option<Vec<Game>>) {
        let selected = |shown: &[usize], at: usize| shown.get(at).map(|&at| self.games[at].id.clone());
        let home = selected(&self.shown, self.selected);
        let grid = selected(&self.grid.shown, self.grid.selected);
        let picked = self.picker.as_ref().map(|picker| picker.names(&self.games));
        let news = installed.is_some();
        if let Some(installed) = installed {
            self.stock.installed = installed;
        }
        if let Some(owned) = owned {
            self.stock.owned = owned;
        }
        let mut games = self.stock.installed.clone();
        self.stock.history.fill(&mut games);
        let (entries, joined) = copies::join(games, &mut self.config);
        self.games = entries.games.clone();
        self.installed = self.games.len();
        self.stock.entries = entries;
        self.history = self.stock.history.under(&self.stock.entries.ids());
        let known: HashSet<&str> =
            self.stock.installed.iter().chain(&self.games).map(|game| game.id.as_str()).collect();
        let mut owned: Vec<Game> =
            self.stock.owned.iter().filter(|game| !known.contains(game.id.as_str())).cloned().collect();
        drop(known);
        self.stock.history.fill(&mut owned);
        self.games.extend(owned.into_iter().map(|game| copies::apply_own_look(game, &self.config)));
        self.stock.index = None;
        self.stock.due |= news;
        // There are no games yet while the first scan runs.
        let begun = news && self.config.library.begin();
        if joined || begun {
            self.save();
        }
        self.list(home);
        self.fill_grid(grid);
        if let Some(picked) = picked {
            self.refill_picker(picked);
        }
        self.fill_you();
        self.refill_review();
    }

    /// Takes over the recorded sessions. The games follow with the next answer.
    pub fn receive_history(&mut self, history: History) {
        self.history = history.under(&self.stock.entries.ids());
        self.stock.history = history;
    }

    /// Joins, names or pictures changed, so the list has to be built again.
    pub fn refill(&mut self) {
        // There may be something new to draw.
        self.stock.due = true;
        self.fill(None, None);
    }

    pub fn receive_found(&mut self, found: Found, round: u64) {
        if round != self.stock.round.load(SeqCst) {
            return;
        }
        match found {
            Found::Facts(facts) => {
                self.stock.facts = facts;
                self.stock.index = None;
                self.sort_grid();
                self.count_chances();
            }
            Found::Added(added) => {
                if !added.is_empty() {
                    self.config.library.added.extend(added);
                    self.save();
                }
            }
            // A single new result does not reorder the list while the user looks at it.
            Found::One(id, facts) => {
                self.stock.facts.insert(id, *facts);
                self.stock.index = None;
            }
            Found::Size(id, size) => {
                self.stock.facts.entry(id).or_default().size = size;
            }
            Found::Drives(drives) => self.stock.drives = drives,
            Found::Drawn(id, drawn) => drop(self.stock.drawn.insert(id, drawn)),
            Found::Pictures(game) => {
                if let Some(old) = self.stock.installed.iter_mut().find(|old| old.id == game.id) {
                    (old.steam_appid, old.cover, old.hero, old.logo) =
                        (game.steam_appid, game.cover, game.hero, game.logo);
                    self.fill(None, None);
                }
            }
        }
    }

    /// Starts looking up new games, on threads with a low priority.
    pub fn look_up_new(&mut self, worker: &Worker) {
        self.stock.busy.store(self.playing.is_some(), SeqCst);
        if !std::mem::take(&mut self.stock.due) || self.games.is_empty() {
            return;
        }
        let mine = self.stock.round.fetch_add(1, SeqCst) + 1;
        let (round, busy) = (self.stock.round.clone(), self.stock.busy.clone());
        let (games, installed, config) = (self.games.clone(), self.installed, self.config.clone());
        worker.stream(move |send| {
            let answer = |found| send(Msg::Found(Box::new(found), mine));
            let installed = &games[..installed];
            disk::quiet();
            let current = || {
                while busy.load(SeqCst) && round.load(SeqCst) == mine {
                    std::thread::sleep(PATIENCE);
                }
                round.load(SeqCst) == mine
            };
            drawn::all(&games, &current, &|id, drawn| answer(Found::Drawn(id, drawn)));
            let mut sizes = Sizes::load();
            sizes.keep(&games);
            let facts = facts::gather(&games, &config, &sizes);
            // Installed games matter most. The last ones are taken first.
            let mut waiting: Vec<(&Game, Facts)> = installed
                .iter()
                .map(|game| (game, facts.get(&game.id).cloned().unwrap_or_default()))
                .filter(|(_, facts)| facts.hours.is_none() || facts.genres.is_empty())
                .rev()
                .collect();
            answer(Found::Facts(facts));
            answer(Found::Added(library::newly_added(installed, &config.library, now())));
            answer(Found::Drives(disk::drives(installed, &sizes)));
            let mut bare = pictures::missing(installed, &config);
            bare.reverse();
            while current() {
                if let Some(mut game) = bare.pop().cloned() {
                    match catch(|| pictures::find(&mut game, &config).map(|()| game)) {
                        Some(Ok(game)) => answer(Found::Pictures(Box::new(game))),
                        // Without a connection the others are tried on another day.
                        Some(Err(_)) => bare.clear(),
                        None => {}
                    }
                    std::thread::sleep(PAUSE);
                    continue;
                }
                let wanted = || round.load(SeqCst) == mine && !busy.load(SeqCst);
                if let Some(id) = sizes.measure_next(installed, now(), &wanted) {
                    let size = games.iter().find(|game| game.id == id).and_then(|game| sizes.of(game));
                    answer(Found::Size(id, size));
                    continue;
                }
                if !wanted() {
                    continue;
                }
                let Some((game, known)) = waiting.pop() else { return };
                // An error with one game does not stop the others.
                let Some(learned) = catch(|| facts::learn(game, &config, &known)) else { continue };
                if learned.online {
                    std::thread::sleep(PAUSE);
                }
                if learned.facts != known {
                    answer(Found::One(game.id.clone(), Box::new(learned.facts)));
                }
            }
        });
    }
}
