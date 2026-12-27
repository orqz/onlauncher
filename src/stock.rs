//! What stands behind the list of games: copies from several stores joined to one entry, and what is known about each
//! game to sort, filter and search by. Slow parts run in the background and come in one by one.
use crate::{
    state::App,
    worker::{Msg, Worker},
};
use bevy::platform::collections::HashSet;
use onlauncher_core::{
    Game, desk,
    history::History,
    library::{
        self,
        arrange::Shown,
        copies::{self, Entries},
        disk::{self, Drive, Sizes},
        facts::{self, AllFacts, Facts},
        search::Index,
    },
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Between two questions to a website.
const PAUSE: Duration = Duration::from_secs(4);
/// Until another look whether a game is still running.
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
    /// To search in. Made again when it is needed after a change.
    pub index: Option<Index>,
    /// There are other games than the background knows of.
    due: bool,
    /// Counts the looks, so that late answers can be told apart and old threads stop.
    round: Arc<AtomicU64>,
    /// A game runs, so nothing may get in its way.
    busy: Arc<AtomicBool>,
}

/// What a background thread found out.
pub enum Found {
    Facts(AllFacts),
    Added(BTreeMap<String, u64>),
    One(String, Box<Facts>),
    Size(String, Option<u64>),
    Drives(Vec<Drive>),
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl App {
    /// Everything there is to know when choosing from the library.
    pub fn all(&self) -> Shown<'_> {
        Shown { games: &self.games, installed: self.installed, config: &self.config, facts: &self.stock.facts }
    }

    /// Puts new games in the place of the old ones, where there are any. Selections stay on their games.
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
        self.games.extend(owned.into_iter().map(|game| copies::dress(game, &self.config)));
        self.stock.index = None;
        self.stock.due |= news;
        // Nobody has any games yet while the first look goes on.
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

    /// Takes the sessions that were written down. The games follow with the next answer.
    pub fn receive_history(&mut self, history: History) {
        self.history = history.under(&self.stock.entries.ids());
        self.stock.history = history;
    }

    /// Joins, names and pictures changed, so the games have to be put together anew.
    pub fn refill(&mut self) {
        self.fill(None, None);
    }

    pub fn learn_found(&mut self, found: Found, round: u64) {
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
            // One game more does not make the others jump while somebody looks at them.
            Found::One(id, facts) => {
                self.stock.facts.insert(id, *facts);
                self.stock.index = None;
            }
            Found::Size(id, size) => {
                self.stock.facts.entry(id).or_default().size = size;
            }
            Found::Drives(drives) => self.stock.drives = drives,
        }
    }

    /// Starts to find out about new games, on threads that step aside for everything else.
    pub fn study(&mut self, worker: &Worker) {
        self.stock.busy.store(self.playing.is_some(), SeqCst);
        if !std::mem::take(&mut self.stock.due) || self.games.is_empty() {
            return;
        }
        let mine = self.stock.round.fetch_add(1, SeqCst) + 1;
        let (round, busy) = (self.stock.round.clone(), self.stock.busy.clone());
        let (games, installed, config) = (self.games.clone(), self.installed, self.config.clone());
        let mut sizes = Sizes::default();
        let mut waiting: Vec<(Game, Facts)> = vec![];
        let mut step = 0;
        worker.keep_running(move || {
            let answer = |found| Some(Msg::Found(Box::new(found), mine));
            step += 1;
            if step == 1 {
                disk::quiet();
                sizes = Sizes::load();
                sizes.keep(&games);
                let facts = facts::gather(&games, &config, &sizes);
                let unknown = |game: &&Game| {
                    facts.get(&game.id).is_none_or(|facts| facts.hours.is_none() || facts.genres.is_empty())
                };
                // What is installed is what people choose from. Last ones are taken first.
                let ask = games[..installed].iter().filter(unknown);
                waiting =
                    ask.rev().map(|game| (game.clone(), facts.get(&game.id).cloned().unwrap_or_default())).collect();
                return answer(Found::Facts(facts));
            }
            if step == 2 {
                return answer(Found::Added(library::newly_added(&games[..installed], &config.library, now())));
            }
            if step == 3 {
                return answer(Found::Drives(disk::drives(&games[..installed], &sizes)));
            }
            loop {
                if round.load(SeqCst) != mine {
                    return None;
                }
                if busy.load(SeqCst) {
                    std::thread::sleep(PATIENCE);
                    continue;
                }
                let wanted = || round.load(SeqCst) == mine && !busy.load(SeqCst);
                if let Some(id) = sizes.measure_next(&games[..installed], now(), &wanted) {
                    let size = games.iter().find(|game| game.id == id).and_then(|game| sizes.of(game));
                    return answer(Found::Size(id, size));
                }
                if !wanted() {
                    continue;
                }
                // A script must not bother any website.
                let (game, known) = waiting.pop().filter(|_| !desk::is_scripted())?;
                let learned = facts::learn(&game, &config, &known);
                if learned.online {
                    std::thread::sleep(PAUSE);
                }
                if learned.facts != known {
                    return answer(Found::One(game.id, Box::new(learned.facts)));
                }
            }
        });
    }
}
