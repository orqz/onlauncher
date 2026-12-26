//! The third part of a game's page, which is about the user: achievements, a rating with a note, and when the game
//! was played. No drawing here.
use super::{Action, App, Strip, Tab};
use crate::{
    grid::KEYS,
    parts::step_stars,
    sound::Cue,
    worker::{Msg, Worker},
};
use bevy::{
    platform::collections::{HashMap, HashSet},
    utils::default,
};
use onlauncher_core::{
    Game, Rating, Source,
    achievements::{self, Achievement, Achievements},
    history::PlaySession,
};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// How many sessions there is room for.
pub const SESSIONS: usize = 14;
/// A note has two lines.
pub const NOTE: usize = 80;
/// For games that are not from Steam.
static NOTHING: Achievements = Achievements::None;
/// Pictures fetched at once, so that the ones in view never wait for hundreds of others.
const PICTURES: usize = 24;

/// Everything that can have the focus here, or be clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Spot {
    #[default]
    Latest,
    Rarest,
    /// One of the small pictures.
    Icon(usize),
    All,
    /// The button in place of achievements that can't be shown.
    Help,
    Rating,
    Note,
    Session(usize),
    /// So many half stars. Only for the mouse.
    Star(u8),
    /// An achievement in the long list. Only for the mouse.
    Listed(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Unlocked,
    Locked,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::All, Filter::Unlocked, Filter::Locked];

    pub fn name(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Unlocked => "Unlocked",
            Filter::Locked => "Locked",
        }
    }
}

/// The long list of achievements, while it is open.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct List {
    pub filter: Filter,
    /// As places in the answer from Steam.
    pub shown: Vec<usize>,
    pub at: usize,
    /// The filters have the focus.
    pub above: bool,
}

/// What the part shows of all achievements, as places in the answer from Steam.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Summary {
    pub unlocked: usize,
    pub total: usize,
    pub latest: Option<usize>,
    /// The one that the fewest players have, among those the user has. None when it is the latest.
    pub rarest: Option<usize>,
    /// The newest others, then the easiest ones that are still locked.
    pub icons: Vec<usize>,
}

pub struct Yours {
    pub spot: Spot,
    /// The rating while it is being changed, in half stars.
    pub held: Option<u8>,
    /// The note while it is being written.
    pub note: Option<String>,
    /// The letter in focus.
    pub key: usize,
    pub list: Option<List>,
    /// How many small pictures and how many cards of the list stand side by side. The drawing knows.
    pub icons: usize,
    pub columns: usize,
    known: HashMap<String, Achievements>,
    /// When Steam was asked about a game, in Unix seconds.
    asked: HashMap<String, u64>,
    /// The game that was asked about since the page was opened.
    current: Option<String>,
    /// By address. None could not be fetched.
    pictures: HashMap<String, Option<PathBuf>>,
    fetching: bool,
    /// Where to go back to from the settings.
    from: Option<(Tab, String)>,
}

impl Default for Yours {
    fn default() -> Self {
        Self {
            spot: Spot::Latest,
            held: None,
            note: None,
            key: 0,
            list: None,
            icons: 8,
            columns: 3,
            known: default(),
            asked: default(),
            current: None,
            pictures: default(),
            fetching: false,
            from: None,
        }
    }
}

/// Everything an action can change here, to tell which sound it gets.
#[derive(PartialEq)]
pub struct Place(Spot, Option<u8>, Option<usize>, usize, Option<(Filter, usize, bool)>);

impl Yours {
    pub fn place(&self) -> Place {
        let list = self.list.as_ref().map(|list| (list.filter, list.at, list.above));
        Place(self.spot, self.held, self.note.as_ref().map(String::len), self.key, list)
    }

    /// Forgets what was open, but not what Steam said. The page asks again.
    pub fn reset(&mut self) {
        (self.spot, self.held, self.note, self.list) = (Spot::Latest, None, None, None);
        self.current = None;
        // Being offline earlier should not leave them empty for good.
        self.pictures.retain(|_, picture| picture.is_some());
    }

    /// Something was played, which may have unlocked something.
    pub fn ask_again(&mut self) {
        self.current = None;
    }

    pub fn learn(&mut self, id: String, answer: Achievements) {
        self.known.insert(id, answer);
    }

    pub fn learn_pictures(&mut self, pictures: Vec<(String, Option<PathBuf>)>) {
        self.fetching = false;
        self.pictures.extend(pictures);
    }

    /// Waits for an answer that never comes, for screenshots.
    #[cfg(any(debug_assertions, feature = "measure"))]
    pub fn forget(&mut self, id: &str) {
        self.known.remove(id);
        self.current = Some(id.into());
    }

    /// Nobody knows which answer is missing, so nothing is waited for any more.
    pub fn give_up(&mut self) {
        self.fetching = false;
        if let Some(id) = self.current.clone() {
            self.known.entry(id).or_insert_with(|| Achievements::Unavailable("Something went wrong.".into()));
        }
    }

    pub fn picture(&self, achievement: &Achievement) -> Option<&PathBuf> {
        self.pictures.get(&achievement.icon)?.as_ref()
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn share(achievement: &Achievement) -> f32 {
    achievement.share.unwrap_or(0.0)
}

/// `icons` is how many small pictures there is room for.
pub fn summary(all: &[Achievement], icons: usize) -> Summary {
    // Unlocked ones come first, newest first, and then the easiest.
    let unlocked = all.iter().take_while(|achievement| achievement.unlocked).count();
    let rare = (0..unlocked).filter(|&at| all[at].share.is_some());
    let rarest = rare.min_by(|&a, &b| share(&all[a]).total_cmp(&share(&all[b]))).filter(|&at| at != 0);
    let others = (0..all.len()).filter(|&at| Some(at) != rarest && (at != 0 || unlocked == 0));
    Summary {
        unlocked,
        total: all.len(),
        latest: (unlocked > 0).then_some(0),
        rarest,
        icons: others.take(icons).collect(),
    }
}

fn sorted(all: &[Achievement], filter: Filter) -> Vec<usize> {
    let mut shown: Vec<_> = (0..all.len())
        .filter(|&at| match filter {
            Filter::All => true,
            Filter::Unlocked => all[at].unlocked,
            Filter::Locked => !all[at].unlocked,
        })
        .collect();
    if filter != Filter::Unlocked {
        shown.sort_by(|&a, &b| share(&all[b]).total_cmp(&share(&all[a])));
    }
    shown
}

impl App {
    /// What Steam says about the achievements. None while it is being asked.
    pub fn achievements(&self, game: &Game) -> Option<&Achievements> {
        if game.source != Source::Steam || game.steam_appid.is_none() {
            return Some(&NOTHING);
        }
        self.page.yours.known.get(&game.id)
    }

    /// The list of them, if there is one.
    pub fn achieved(&self) -> &[Achievement] {
        match self.game().and_then(|game| self.achievements(game)) {
            Some(Achievements::Known(all)) => all,
            _ => &[],
        }
    }

    /// Room for two rows of small pictures. The button at their end takes two places.
    pub fn summary(&self) -> Summary {
        summary(self.achieved(), 2 * self.page.yours.icons - 2)
    }

    /// The last times the game was played, oldest first.
    pub fn played(&self) -> Vec<&PlaySession> {
        let Some(game) = self.game() else { return vec![] };
        let mut sessions = self.history.sessions(&game.id);
        sessions.truncate(SESSIONS);
        sessions.reverse();
        sessions
    }

    /// In half stars, as it is shown right now. 0 is no rating.
    pub fn halves(&self) -> u8 {
        let rated = || self.game().and_then(|game| self.config.rating(&game.id)).map_or(0, Rating::halves);
        self.page.yours.held.unwrap_or_else(rated)
    }

    pub fn note(&self) -> &str {
        match &self.page.yours.note {
            Some(note) => note,
            None => self.game().map_or("", |game| self.config.note(&game.id)),
        }
    }

    /// There is a line for a note. Somebody without an opinion is not asked for words.
    pub fn has_note(&self) -> bool {
        self.halves() > 0 || self.page.yours.note.is_some() || !self.note().is_empty()
    }

    /// Letters go into the note, so they are no shortcuts.
    pub fn noting(&self) -> bool {
        self.in_yours() && !self.menu && self.page.yours.note.is_some()
    }

    /// The long list is open.
    pub fn listing(&self) -> bool {
        self.in_yours() && self.page.yours.list.is_some()
    }

    /// The list, the note or the stars take every button.
    pub fn in_part_of_yours(&self) -> bool {
        let yours = &self.page.yours;
        self.in_yours() && (yours.list.is_some() || yours.note.is_some() || yours.held.is_some())
    }

    fn in_yours(&self) -> bool {
        self.page_open && self.strip == Strip::Yours
    }

    /// What has the focus, or will have it again after the menu. An answer from Steam can take away what had it.
    pub fn spot(&self) -> Option<Spot> {
        let spot = self.page.yours.spot;
        self.in_yours().then(|| if self.has(spot) { spot } else { self.first_spot() })
    }

    fn has(&self, spot: Spot) -> bool {
        let summary = self.summary();
        match spot {
            Spot::Latest => summary.latest.is_some(),
            Spot::Rarest => summary.rarest.is_some(),
            Spot::Icon(at) => at < summary.icons.len(),
            Spot::All => summary.total > 0,
            Spot::Help => self.needs_help(),
            Spot::Rating => true,
            Spot::Note => self.has_note(),
            Spot::Session(at) => at < self.played().len(),
            Spot::Star(_) | Spot::Listed(_) => false,
        }
    }

    fn first_spot(&self) -> Spot {
        let wanted = [Spot::Latest, Spot::Icon(0), Spot::Help];
        wanted.into_iter().find(|spot| self.has(*spot)).unwrap_or(Spot::Rating)
    }

    fn needs_help(&self) -> bool {
        let answer = self.game().and_then(|game| self.achievements(game));
        !matches!(answer, None | Some(Achievements::None | Achievements::Known(_)))
    }

    pub(super) fn enter_yours(&mut self) {
        self.page.yours.spot = self.first_spot();
    }

    /// True when that was all there is to do. What concerns the whole page is left to it.
    pub(super) fn act_yours(&mut self, action: Action, worker: &Worker) -> bool {
        if self.page.yours.note.is_some() {
            return self.act_note(action);
        }
        if self.page.yours.list.is_some() {
            return self.act_list(action);
        }
        if self.page.yours.held.is_some() && self.act_rating(action) {
            return true;
        }
        let Some(spot) = self.spot() else { return false };
        let next = match action {
            Action::Yours(spot) => {
                self.choose_spot(spot, worker);
                return true;
            }
            Action::Accept => {
                self.page.tap = true;
                self.choose_spot(spot, worker);
                return true;
            }
            // The button for shelves takes the rating back where the rating is.
            Action::Shelf if spot == Spot::Rating => {
                if self.halves() > 0 {
                    self.rate(0);
                }
                return true;
            }
            Action::Left | Action::Right | Action::Up | Action::Down => self.beside(spot, action),
            _ => None,
        };
        self.page.yours.spot = next.unwrap_or(spot);
        next.is_some()
    }

    /// Does what this one is for.
    fn choose_spot(&mut self, spot: Spot, worker: &Worker) {
        if let Spot::Star(halves) = spot {
            self.page.yours.spot = Spot::Rating;
            // The same star again takes the rating back.
            let again = self.halves() == halves;
            return self.rate(if again { 0 } else { halves });
        }
        if !self.has(spot) {
            return;
        }
        self.page.yours.spot = spot;
        let summary = self.summary();
        let chosen = match spot {
            Spot::Latest => summary.latest,
            Spot::Rarest => summary.rarest,
            Spot::Icon(at) => summary.icons.get(at).copied(),
            Spot::All => None,
            Spot::Rating => return self.page.yours.held = Some(self.halves()),
            Spot::Note => {
                self.page.yours.note = Some(self.note().to_owned());
                return self.page.yours.key = 0;
            }
            Spot::Help => return self.help(worker),
            _ => return,
        };
        self.open_list(Filter::All, chosen);
        self.cue = Some(Cue::Open);
    }

    fn help(&mut self, worker: &Worker) {
        let Some(game) = self.game() else { return };
        let id = game.id.clone();
        if matches!(self.achievements(game), Some(Achievements::NotSetUp | Achievements::Refused(_))) {
            let from = Some((self.tab, id));
            self.open_tab(Tab::Settings, worker);
            self.show_connections();
            self.page.yours.from = from;
            return;
        }
        // The user may have changed something at Steam.
        let yours = &mut self.page.yours;
        yours.known.remove(&id);
        yours.asked.remove(&id);
        yours.current = None;
        self.cue = Some(Cue::Choose);
    }

    /// From the settings back to the page that led there.
    pub fn back_to_yours(&mut self) -> bool {
        let Some((tab, id)) = self.page.yours.from.take() else { return false };
        let before = std::mem::replace(&mut self.tab, tab);
        if self.game().is_none_or(|game| game.id != id) {
            self.tab = before;
            return false;
        }
        self.open_page();
        self.strip = Strip::Yours;
        self.enter_yours();
        true
    }

    /// Another screen opens. What was typed is kept, and only `help` leads back.
    pub(super) fn leave_yours(&mut self) {
        self.keep_note();
        self.page.yours.from = None;
    }

    /// What lies next to a spot on the screen. None where the page ends or its next part begins.
    fn beside(&self, spot: Spot, action: Action) -> Option<Spot> {
        let summary = self.summary();
        let (row, icons) = (self.page.yours.icons, summary.icons.len());
        let has = |spot: Spot| self.has(spot).then_some(spot);
        let cards = |right: bool| has(Spot::Rarest).filter(|_| right).or_else(|| has(Spot::Latest));
        // The button stands right behind the last picture.
        let small = |at: usize| if at < icons { Some(Spot::Icon(at)) } else { has(Spot::All) };
        let at = match spot {
            Spot::Icon(at) => at,
            _ => icons,
        };
        // Where the focus lands when it comes from the other side.
        let sessions = || {
            let longest =
                self.played().iter().enumerate().max_by_key(|(_, session)| session.seconds()).map(|(at, _)| at);
            longest.map(Spot::Session)
        };
        let end = || has(Spot::All).or_else(|| has(Spot::Help));
        match (action, spot) {
            (Action::Right, Spot::Latest) => cards(true).filter(|next| *next != spot).or(Some(Spot::Rating)),
            (Action::Right, Spot::Icon(at)) if (at + 1) % row != 0 => small(at + 1),
            (Action::Right, Spot::Rarest | Spot::Icon(_) | Spot::All | Spot::Help) => Some(Spot::Rating),
            (Action::Right, Spot::Session(at)) => has(Spot::Session(at + 1)),
            (Action::Left, Spot::Rarest) => has(Spot::Latest),
            (Action::Left, Spot::Icon(_) | Spot::All) if at % row != 0 => small(at - 1),
            (Action::Left, Spot::Session(at)) if at > 0 => Some(Spot::Session(at - 1)),
            (Action::Left, Spot::Session(_)) => end(),
            (Action::Left, Spot::Rating | Spot::Note) => cards(true).or_else(|| has(Spot::Icon(0))).or_else(end),
            (Action::Down, Spot::Latest) => small(0),
            (Action::Down, Spot::Rarest) => small((row / 2).min(icons)),
            (Action::Down, Spot::Icon(at)) if at / row < icons / row => small((at + row).min(icons)),
            (Action::Up, Spot::Icon(_) | Spot::All) if at >= row => small(at - row),
            (Action::Up, Spot::Icon(_) | Spot::All) => cards(at >= row / 2),
            (Action::Down, Spot::Rating) => has(Spot::Note).or_else(sessions),
            (Action::Down, Spot::Note) => sessions(),
            (Action::Up, Spot::Note) => Some(Spot::Rating),
            (Action::Up, Spot::Session(_)) => has(Spot::Note).or(Some(Spot::Rating)),
            _ => None,
        }
    }

    // ---- Rating and note ----

    fn act_rating(&mut self, action: Action) -> bool {
        let Some(held) = self.page.yours.held else { return false };
        match action {
            Action::Left | Action::Right => {
                let halves = step_stars(held, action == Action::Right);
                self.cue = Some(if halves == held { Cue::Edge } else { Cue::Toggle });
                self.page.yours.held = Some(halves);
            }
            Action::Accept => {
                self.page.tap = true;
                self.rate(held);
            }
            Action::Shelf => self.rate(0),
            Action::Back => self.page.yours.held = None,
            Action::Up | Action::Down | Action::PageStep(_) | Action::Play | Action::Trailer | Action::View => {}
            // A click somewhere else.
            _ => {
                self.page.yours.held = None;
                return false;
            }
        }
        true
    }

    fn rate(&mut self, halves: u8) {
        self.page.yours.held = None;
        let Some(id) = self.game().map(|game| game.id.clone()) else { return };
        self.config.rate(&id, Rating::from_halves(halves));
        self.cue = Some(Cue::Toggle);
        self.save();
        self.touch();
    }

    fn act_note(&mut self, action: Action) -> bool {
        let yours = &mut self.page.yours;
        match action {
            Action::Key(key) => {
                yours.key = key.min(KEYS - 1);
                self.press_note_key();
            }
            // With a controller this presses the letter in focus. Whoever types on a keyboard is done.
            Action::Accept if self.gamepad => {
                self.page.tap = true;
                self.press_note_key();
            }
            Action::Left => yours.key = yours.key.saturating_sub(1),
            Action::Right => yours.key = (yours.key + 1).min(KEYS - 1),
            Action::Shelf => self.unnote(false),
            Action::Trailer => self.add_to_note(" "),
            Action::Back if !self.gamepad => yours.note = None,
            Action::Accept | Action::Back | Action::Play => self.keep_note(),
            Action::Yours(_) => {
                self.keep_note();
                return false;
            }
            _ => {}
        }
        true
    }

    fn press_note_key(&mut self) {
        match self.page.yours.key {
            key @ 0..26 => {
                // There is no key for capital letters, so they come by themselves.
                let starts = self.note().trim_end().chars().last().is_none_or(|last| matches!(last, '.' | '!' | '?'));
                let first = if starts { b'A' } else { b'a' };
                self.add_to_note(&char::from(first + key as u8).to_string());
            }
            26 => self.add_to_note(" "),
            _ => self.unnote(false),
        }
    }

    pub fn add_to_note(&mut self, text: &str) {
        let Some(note) = &mut self.page.yours.note else { return };
        for letter in text.chars().filter(|letter| !letter.is_control()) {
            let double = letter == ' ' && (note.is_empty() || note.ends_with(' '));
            if !double && note.chars().count() < NOTE {
                note.push(letter);
            }
        }
        self.touch();
    }

    /// Takes back a letter, or all of them.
    pub fn unnote(&mut self, all: bool) {
        let Some(note) = &mut self.page.yours.note else { return };
        if all {
            note.clear()
        } else {
            _ = note.pop()
        }
        self.touch();
    }

    /// Saves what was typed. Nothing happens when nothing was.
    pub fn keep_note(&mut self) {
        let Some(note) = self.page.yours.note.take() else { return };
        let Some(id) = self.game().map(|game| game.id.clone()) else { return };
        if self.config.note(&id) != note.trim() {
            self.config.write_note(&id, &note);
            self.save();
        }
        self.touch();
    }

    // ---- The long list ----

    fn open_list(&mut self, filter: Filter, chosen: Option<usize>) {
        let shown = sorted(self.achieved(), filter);
        let at = chosen.and_then(|chosen| shown.iter().position(|at| *at == chosen)).unwrap_or(0);
        self.page.yours.list = Some(List { filter, shown, at, above: false });
    }

    /// How many achievements each filter has.
    pub fn list_counts(&self) -> [usize; 3] {
        let all = self.achieved();
        let unlocked = all.iter().filter(|achievement| achievement.unlocked).count();
        [all.len(), unlocked, all.len() - unlocked]
    }

    fn set_list_filter(&mut self, at: usize) {
        let Some(list) = &self.page.yours.list else { return };
        let filter = Filter::ALL[at.min(2)];
        if filter == list.filter {
            return;
        }
        // The same one stays in focus if it is still there.
        let (chosen, above) = (list.shown.get(list.at).copied(), list.above);
        self.open_list(filter, chosen);
        if let Some(list) = &mut self.page.yours.list {
            list.above = above || list.shown.is_empty();
        }
    }

    /// The wheel moved the list, and the focus comes along.
    pub fn follow_list(&mut self, at: usize) {
        if let Some(list) = &mut self.page.yours.list {
            list.at = at.min(list.shown.len().saturating_sub(1));
        }
    }

    fn act_list(&mut self, action: Action) -> bool {
        let columns = self.page.yours.columns.max(1);
        let Some(list) = &mut self.page.yours.list else { return false };
        let filter = Filter::ALL.iter().position(|filter| *filter == list.filter).unwrap_or(0);
        let last = list.shown.len().saturating_sub(1);
        match action {
            Action::Back => self.page.yours.list = None,
            Action::Filter(at) => self.set_list_filter(at),
            Action::PageStep(step) => self.set_list_filter(filter.saturating_add_signed(step as isize)),
            Action::Yours(Spot::Listed(at)) => (list.at, list.above) = (at.min(last), false),
            Action::Left if list.above && filter > 0 => self.set_list_filter(filter - 1),
            Action::Right if list.above => self.set_list_filter(filter + 1),
            Action::Down | Action::Accept if list.above => list.above = list.shown.is_empty(),
            Action::Left if list.above || list.at.is_multiple_of(columns) => self.menu = true,
            Action::Left => list.at -= 1,
            Action::Right if (list.at + 1).is_multiple_of(columns) => {}
            Action::Right => list.at = (list.at + 1).min(last),
            Action::Up if list.at < columns => list.above = true,
            Action::Up => list.at -= columns,
            // The last row may be shorter than the one above it.
            Action::Down if list.at / columns < last / columns => list.at = (list.at + columns).min(last),
            // Play is not on the screen, but it still works.
            Action::Play | Action::Favourite => return false,
            _ => {}
        }
        true
    }

    // ---- Asking ----

    /// Asks once each time the page is opened. Until the answer comes, the last one stays.
    pub(super) fn fetch_yours(&mut self, game: &Game, worker: &Worker) {
        let yours = &mut self.page.yours;
        if game.source != Source::Steam || game.steam_appid.is_none() {
            return;
        }
        if yours.current.as_ref() != Some(&game.id) {
            yours.current = Some(game.id.clone());
            let asked = yours.asked.insert(game.id.clone(), now());
            let news =
                self.history.last_played(&game.id).is_some_and(|played| asked.is_none_or(|asked| played > asked));
            let (game, config) = (game.clone(), self.config.clone());
            worker.run(move || {
                let answer = achievements::achievements(&game, &config, news);
                Msg::Achievements(game.id, answer)
            });
        }
        self.fetch_pictures(worker);
    }

    fn fetch_pictures(&mut self, worker: &Worker) {
        if self.page.yours.fetching {
            return;
        }
        let wanted = self.wanted_pictures();
        if wanted.is_empty() {
            return;
        }
        self.page.yours.fetching = true;
        worker.run(move || {
            let paths = achievements::achievement_icons(&wanted);
            Msg::Pictures(wanted.into_iter().map(|achievement| achievement.icon).zip(paths).collect())
        });
    }

    /// Those in view that were not fetched yet, and a few that are close.
    fn wanted_pictures(&self) -> Vec<Achievement> {
        let all = self.achieved();
        let yours = &self.page.yours;
        let near: Vec<usize> = match &yours.list {
            Some(list) => {
                let from = list.at.saturating_sub(PICTURES / 2);
                list.shown.iter().skip(from).take(3 * PICTURES).copied().collect()
            }
            None if all.is_empty() => vec![],
            None => {
                let summary = self.summary();
                summary.latest.into_iter().chain(summary.rarest).chain(summary.icons).collect()
            }
        };
        let mut seen = HashSet::<&String>::default();
        near.into_iter()
            .filter_map(|at| all.get(at))
            .filter(|one| !one.icon.is_empty() && !yours.pictures.contains_key(&one.icon) && seen.insert(&one.icon))
            .take(PICTURES)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use onlauncher_core::{
        Config, LaunchTarget,
        history::{History, Part},
    };

    fn one(name: &str, unlocked: bool, share: f32) -> Achievement {
        Achievement {
            name: name.into(),
            description: String::new(),
            icon: format!("https://a.example/{name}.jpg"),
            hidden: false,
            unlocked,
            when: None,
            share: Some(share),
        }
    }

    /// As the core sorts them: twelve unlocked ones, the third of them the rarest, then the locked ones.
    pub fn many() -> Vec<Achievement> {
        let unlocked = (0..12).map(|at| one(&format!("u{at}"), true, if at == 2 { 0.8 } else { 70.0 - at as f32 }));
        unlocked.chain((0..20).map(|at| one(&format!("l{at}"), false, 90.0 - at as f32))).collect()
    }

    /// The third part of the page, with this answer from Steam and so many sessions.
    pub fn page(answer: Achievements, sessions: u64) -> App {
        let game = Game {
            id: "steam:7".into(),
            title: "Cake".into(),
            source: Source::Steam,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: Some(7),
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let session = |at: u64| PlaySession {
            id: "steam:7".into(),
            title: "Cake".into(),
            parts: vec![Part { start: 1_800_000_000 + at * 86_400, seconds: if at == 1 { 9000 } else { 600 } }],
        };
        let mut app = App { config: Config::default(), ..Default::default() };
        app.receive(Msg::History(History::of((0..sessions).map(session))));
        app.receive(Msg::Library(vec![game]));
        app.receive(Msg::Achievements("steam:7".into(), answer));
        app.open_page();
        go(&mut app, &[Action::Down]);
        assert_eq!(app.strip, Strip::Yours);
        app
    }

    pub fn go(app: &mut App, actions: &[Action]) -> Option<Spot> {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
        app.spot()
    }

    #[test]
    fn directions_follow_the_picture() {
        use Action::*;
        let mut app = page(Achievements::Known(many()), 3);
        assert_eq!(app.summary().icons.len(), 14);
        for (action, spot) in [
            (Right, Spot::Rarest),
            (Down, Spot::Icon(4)),
            (Down, Spot::Icon(12)),
            (Right, Spot::Icon(13)),
            (Right, Spot::All),
            (Up, Spot::Icon(6)),
            (Down, Spot::All),
            (Right, Spot::Rating),
            // Without a rating there is no line for a note. The longest session is the one in the middle.
            (Down, Spot::Session(1)),
            (Right, Spot::Session(2)),
            (Right, Spot::Session(2)),
            (Left, Spot::Session(1)),
            (Left, Spot::Session(0)),
            (Left, Spot::All),
            (Left, Spot::Icon(13)),
            (Up, Spot::Icon(5)),
            (Up, Spot::Rarest),
            (Left, Spot::Latest),
            (Down, Spot::Icon(0)),
            (Up, Spot::Latest),
        ] {
            assert_eq!(go(&mut app, &[action]), Some(spot), "{action:?}");
        }
        go(&mut app, &[Up]);
        assert_eq!(app.strip, Strip::Buttons);
        go(&mut app, &[Down, Left]);
        assert!(app.menu);
        assert_eq!(go(&mut app, &[Right]), Some(Spot::Latest));
        go(&mut app, &[Back]);
        assert!(app.page_open && app.strip == Strip::Buttons);
    }

    #[test]
    fn small_games_have_no_empty_places() {
        let all = many();
        let two = summary(&all[..2], 14);
        assert_eq!((two.latest, two.rarest, two.icons), (Some(0), Some(1), vec![]));
        assert_eq!(summary(&all[..1], 14).rarest, None, "it is the latest already");
        let none = summary(&all[12..], 14);
        assert_eq!((none.latest, none.rarest, none.icons.len(), none.unlocked), (None, None, 14, 0));
        let mut app = page(Achievements::Known(all[12..15].to_vec()), 0);
        assert_eq!(app.spot(), Some(Spot::Icon(0)));
        assert_eq!(go(&mut app, &[Action::Right, Action::Right, Action::Right]), Some(Spot::All));
    }

    #[test]
    fn a_rating_can_be_kept_put_back_and_removed() {
        use Action::*;
        let mut app = page(Achievements::None, 0);
        let rating = |app: &App| app.config.rating("steam:7").map(Rating::halves);
        assert_eq!(app.spot(), Some(Spot::Rating));
        go(&mut app, &[Accept, Right, Right, Right]);
        assert_eq!((app.halves(), rating(&app), app.cue.take()), (3, None, Some(Cue::Toggle)));
        go(&mut app, &[Back]);
        assert_eq!((app.halves(), app.strip), (0, Strip::Yours));
        go(&mut app, &[Accept, Right, Accept]);
        assert_eq!((rating(&app), app.page.yours.held), (Some(1), None));
        go(&mut app, &[Yours(Spot::Star(9))]);
        assert_eq!(rating(&app), Some(9));
        go(&mut app, &[Yours(Spot::Star(9))]);
        assert_eq!(rating(&app), None);
        go(&mut app, &[Yours(Spot::Star(4)), Shelf]);
        assert_eq!(rating(&app), None);
    }

    #[test]
    fn what_is_open_takes_the_held_buttons() {
        use onlauncher_core::pad::Place;
        let buttons = [Place::Left, Place::SmallRight];
        let mut app = page(Achievements::Known(many()), 3);
        assert_eq!(buttons.map(|place| app.held(place)), [Some(Action::PutOn), Some(Action::Options)]);
        app.page.yours.spot = Spot::Rating;
        assert_eq!(buttons.map(|place| app.held(place)), [None, Some(Action::Options)]);
        for open in [Spot::Rating, Spot::Note, Spot::All] {
            app.page.yours.reset();
            app.config.rate("steam:7", Rating::from_halves(8));
            go(&mut app, &[Action::Yours(open)]);
            assert!(app.in_part_of_yours(), "{open:?}");
            assert_eq!(buttons.map(|place| app.held(place)), [None, None], "{open:?}");
        }
        app.page.yours.reset();
        go(&mut app, &[Action::Yours(Spot::Rating), Action::Play]);
        assert!(app.page.yours.held.is_some() && !app.launching);
    }

    #[test]
    fn a_note_is_typed_with_letters_or_a_keyboard() {
        use Action::*;
        let mut app = page(Achievements::None, 0);
        go(&mut app, &[Yours(Spot::Star(8))]);
        assert_eq!(go(&mut app, &[Down]), Some(Spot::Note));
        app.gamepad = true;
        go(&mut app, &[Accept, Accept, Right, Accept, Trailer, Accept]);
        assert_eq!((app.note(), app.typing()), ("Ab b", true));
        go(&mut app, &[Shelf, Back]);
        assert_eq!((app.config.note("steam:7"), app.typing()), ("Ab", false));

        app.gamepad = false;
        go(&mut app, &[Accept]);
        app.typed(&"é".repeat(200));
        assert_eq!(app.note().chars().count(), NOTE);
        go(&mut app, &[Back]);
        assert_eq!(app.note(), "Ab", "put back");
        go(&mut app, &[Accept]);
        app.erase(true);
        app.typed("Good  cake");
        // Another screen opens while it is still typed.
        app.deals = Some(Ok(vec![]));
        go(&mut app, &[Open(Tab::Deals)]);
        assert_eq!(app.config.note("steam:7"), "Good cake");
    }

    #[test]
    fn the_list_opens_at_the_same_one_and_filters() {
        use Action::*;
        let mut app = page(Achievements::Known(many()), 0);
        let named = |app: &App| {
            let list = app.page.yours.list.as_ref()?;
            Some(app.achieved()[*list.shown.get(list.at)?].name.clone())
        };
        go(&mut app, &[Right, Accept]);
        assert!(app.listing() && app.cue.take() == Some(Cue::Open));
        assert_eq!(named(&app).as_deref(), Some("u2"));
        assert_eq!(app.page.yours.list.as_ref().map(|list| list.at), Some(31), "the rarest is the last");
        go(&mut app, &[PageStep(1)]);
        assert_eq!(named(&app).as_deref(), Some("u2"));
        assert_eq!(app.page.yours.list.as_ref().map(|list| list.at), Some(2), "newest first");
        go(&mut app, &[PageStep(1)]);
        assert_eq!(named(&app).as_deref(), Some("l0"));
        go(&mut app, &[Up, Left, Left, Down, Down, Left]);
        assert_eq!(app.page.yours.list.as_ref().map(|list| (list.filter, list.at)), Some((super::Filter::All, 22)));
        assert_eq!(app.list_counts(), [32, 12, 20]);
        assert_eq!(go(&mut app, &[Back]), Some(Spot::Rarest));
        assert!(!app.listing());
    }

    #[test]
    fn connecting_leads_to_the_settings_and_back() {
        use Action::*;
        let mut app = page(Achievements::NotSetUp, 0);
        assert_eq!(app.spot(), Some(Spot::Help));
        go(&mut app, &[Accept]);
        assert_eq!((app.tab, app.page_open), (Tab::Settings, false));
        go(&mut app, &[Back, Back]);
        assert_eq!((app.tab, app.page_open, app.strip), (Tab::Library, true, Strip::Yours));
        // Only the way back leads there.
        go(&mut app, &[Accept, Open(Tab::Library)]);
        assert!(!app.page_open);
        go(&mut app, &[Open(Tab::Settings), Back]);
        assert!(!app.page_open);
    }

    #[test]
    fn a_late_answer_leaves_the_focus_alone() {
        let mut app = page(Achievements::None, 2);
        app.page.yours.known.clear();
        assert_eq!(go(&mut app, &[Action::Down]), Some(Spot::Session(1)));
        app.receive(Msg::Achievements("steam:7".into(), Achievements::Known(many())));
        assert_eq!(app.spot(), Some(Spot::Session(1)));
        app.receive(Msg::Achievements("steam:7".into(), Achievements::Private));
        assert_eq!(go(&mut app, &[Action::Left, Action::Left]), Some(Spot::Help));
        app.receive(Msg::Achievements("steam:7".into(), Achievements::None));
        assert_eq!(app.spot(), Some(Spot::Rating));
    }

    #[test]
    fn pictures_in_view_come_first_and_only_once() {
        let mut app = page(Achievements::Known(many()), 0);
        let names = |app: &App| app.wanted_pictures().into_iter().map(|one| one.name).collect::<Vec<_>>();
        assert_eq!(names(&app)[..3], ["u0", "u2", "u1"]);
        assert_eq!(names(&app).len(), 16);
        let known = app.wanted_pictures().into_iter().map(|one| (one.icon, None)).collect();
        app.receive(Msg::Pictures(known));
        assert!(names(&app).is_empty(), "what could not be fetched waits until the page opens again");
        go(&mut app, &[Action::Accept]);
        assert_eq!(names(&app).len(), 12, "those close to the one in focus");
        app.open_page();
        assert_eq!(names(&app).len(), 16);
    }
}
