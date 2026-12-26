//! What is on screen and what each button does. No drawing here.
use crate::worker::{Beat, Msg, Worker};
use bevy::{platform::collections::HashMap, prelude::*};
use onlauncher_core::{library::Added, *};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Library,
    Deals,
    Add,
}

impl Tab {
    pub const ALL: [(Tab, &str); 3] = [(Tab::Library, "Library"), (Tab::Deals, "Deals"), (Tab::Add, "Add games")];
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Accept,
    Back,
    Play,
    Shelf,
    Trailer,
    TabStep(i32),
    FilterStep(i32),
    Open(Tab),
    Filter(usize),
    /// A card, deal, row or button was clicked.
    Pick(usize),
    /// Something further down the game page was clicked.
    PickOn(Strip, usize),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Play,
    Shelf,
    Trailer,
    Offer,
    Beat,
}

/// The rows of things to choose from on a game's page, from top to bottom.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Strip {
    Buttons,
    Screenshots,
    Offers,
}

pub enum Row {
    AddFolder,
    Up,
    Entry(Entry),
}

pub struct Entry {
    pub path: PathBuf,
    pub folder: bool,
}

/// What has to be known before a picked file can be added.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    GameOrEmulator(PathBuf),
    EmulatorConsole(PathBuf),
    RomConsole(PathBuf),
}

/// A folder being read in the background.
pub struct Opening {
    path: PathBuf,
    /// Entered from the list, not returned to.
    deeper: bool,
    pub since: Instant,
}

pub const DEAL_COLUMNS: usize = 4;
/// How many offers the game page shows.
pub const OFFERS: usize = 5;
/// Rows skipped at once in a long list.
const PAGE: usize = 8;

#[derive(Resource)]
pub struct App {
    pub tab: Tab,
    pub games: Vec<Game>,
    /// Indices into `games` after filtering.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub filter: usize,
    pub page_open: bool,
    /// Where the focus is on the game page: which strip, and which item in it.
    pub strip: Strip,
    pub focus: usize,
    /// A screenshot fills the screen.
    pub viewing: bool,
    pub loading: bool,
    pub config: Config,
    pub details: HashMap<String, Option<Result<Details, String>>>,
    pub offers: HashMap<String, Option<Result<Vec<Deal>, String>>>,
    /// None while it is being looked up.
    pub beat: HashMap<String, Option<Beat>>,
    pub needs: HashMap<String, Vec<Requirement>>,
    pub deals: Option<Result<Vec<Deal>, String>>,
    pub deal: usize,
    /// The folder shown in Add games. None is the list of places to start from.
    pub folder: Option<PathBuf>,
    /// Where going back leads, oldest first.
    pub trail: Vec<Option<PathBuf>>,
    pub opening: Option<Opening>,
    /// The folder could not be read.
    pub locked: bool,
    pub rows: Vec<Row>,
    pub row: usize,
    pub question: Option<Question>,
    pub answer: usize,
    pub toast: Option<(String, f32)>,
    pub gamepad: bool,
    /// Seconds since the selection last moved.
    pub settle: f32,
    /// Goes up whenever the text on screen must be rebuilt.
    pub revision: u64,
}

impl Default for App {
    fn default() -> Self {
        Self {
            tab: Tab::Library,
            games: vec![],
            shown: vec![],
            selected: 0,
            filter: 0,
            page_open: false,
            strip: Strip::Buttons,
            focus: 0,
            viewing: false,
            loading: true,
            config: Config::load(),
            details: default(),
            offers: default(),
            beat: default(),
            needs: default(),
            deals: None,
            deal: 0,
            folder: None,
            trail: vec![],
            opening: None,
            locked: false,
            rows: places(),
            row: 0,
            question: None,
            answer: 0,
            toast: None,
            gamepad: true,
            settle: 0.0,
            revision: 1,
        }
    }
}

impl App {
    pub fn game(&self) -> Option<&Game> {
        self.shown.get(self.selected).map(|&i| &self.games[i])
    }

    pub fn detail(&self, game: &Game) -> Option<&Details> {
        self.details.get(&game.id)?.as_ref()?.as_ref().ok()
    }

    pub fn cover(&self, game: &Game) -> Option<PathBuf> {
        game.cover.clone().or_else(|| self.detail(game)?.cover.clone())
    }

    pub fn hero(&self, game: &Game) -> Option<PathBuf> {
        game.hero.clone().or_else(|| self.detail(game)?.hero.clone())
    }

    pub fn shelf(&self, game: &Game) -> Shelf {
        self.config.shelves.get(&game.id).copied().unwrap_or_default()
    }

    /// How far the backdrop recedes behind the current screen.
    pub fn dim(&self) -> f32 {
        match (self.tab, self.page_open) {
            (Tab::Library, false) => 0.0,
            (Tab::Library, true) if self.strip == Strip::Buttons => 0.82,
            (Tab::Library, true) => 0.95,
            _ => 0.86,
        }
    }

    pub fn filters(&self) -> Vec<String> {
        let mut platforms: Vec<_> = self.games.iter().map(|g| g.platform.clone()).collect();
        platforms.sort();
        platforms.dedup();
        let fixed = ["All games", "Playing", "Backlog", "Finished"].map(String::from);
        fixed.into_iter().chain(platforms).collect()
    }

    fn apply_filter(&mut self) {
        let name = self.filters().get(self.filter).cloned().unwrap_or_default();
        self.shown = (0..self.games.len())
            .filter(|&i| {
                let game = &self.games[i];
                match self.filter {
                    0 => true,
                    1 => self.shelf(game) == Shelf::Playing,
                    2 => self.shelf(game) == Shelf::Backlog,
                    3 => self.shelf(game) == Shelf::Finished,
                    _ => game.platform == name,
                }
            })
            .collect();
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
        self.touch();
        self.settle = 0.0;
    }

    pub fn buttons(&self) -> Vec<Button> {
        let mut buttons = vec![Button::Play, Button::Shelf];
        if let Some(game) = self.game() {
            if self.detail(game).is_some_and(|d| d.trailer_url.is_some()) {
                buttons.push(Button::Trailer);
            }
            if self.best_offer(game).is_some() {
                buttons.push(Button::Offer);
            }
            if self.beat(game).is_some() {
                buttons.push(Button::Beat);
            }
        }
        buttons
    }

    pub fn beat(&self, game: &Game) -> Option<&Beat> {
        self.beat.get(&game.id)?.as_ref()
    }

    /// The cheapest offers, best first. Empty until they are known.
    pub fn offers(&self, game: &Game) -> &[Deal] {
        match self.offers.get(&game.id) {
            Some(Some(Ok(offers))) => &offers[..offers.len().min(OFFERS)],
            _ => &[],
        }
    }

    pub fn best_offer(&self, game: &Game) -> Option<&Deal> {
        self.offers(game).first()
    }

    /// How many items each strip of the game page has, leaving out empty strips.
    fn strips(&self) -> Vec<(Strip, usize)> {
        let Some(game) = self.game() else { return vec![] };
        let strips = [
            (Strip::Buttons, self.buttons().len()),
            (Strip::Screenshots, self.detail(game).map_or(0, |d| d.screenshots.len())),
            (Strip::Offers, self.offers(game).len()),
        ];
        strips.into_iter().filter(|(_, items)| *items > 0).collect()
    }

    pub fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn say(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), 5.0));
        self.touch();
    }

    pub fn rescan(&mut self, worker: &Worker) {
        self.loading = true;
        let config = self.config.clone();
        worker.run(move || Msg::Library(library::scan(&config)));
    }

    fn save(&mut self) {
        if let Err(error) = self.config.save() {
            self.say(format!("Couldn't save your settings: {error}"));
        }
    }

    pub fn receive(&mut self, msg: Msg) {
        match msg {
            Msg::Library(games) => {
                let current = self.game().map(|g| g.id.clone());
                self.games = games;
                self.needs.clear();
                self.loading = false;
                self.apply_filter();
                if let Some(at) = self.shown.iter().position(|&i| Some(&self.games[i].id) == current.as_ref()) {
                    self.selected = at;
                }
            }
            Msg::Details(id, result) => {
                self.details.insert(id, Some(result));
            }
            Msg::Offers(id, result) => {
                self.offers.insert(id, Some(result));
            }
            Msg::Beat(id, beat) => {
                self.beat.insert(id, Some(beat));
            }
            Msg::Needs(id, needs) => {
                self.needs.insert(id, needs);
            }
            Msg::Deals(result) => {
                self.deals = Some(result);
                self.deal = 0;
            }
            Msg::Folder(path, entries) => self.show_folder(path, entries),
            Msg::Launched(Err(error)) => return self.say(error),
            Msg::Launched(Ok(())) => return,
            Msg::Picture(..) => return,
        }
        self.touch();
    }

    /// Looks up the selected game once the selection has rested on it.
    pub fn fetch(&mut self, worker: &Worker) {
        if self.settle < 0.25 {
            return;
        }
        let Some(game) = self.game().cloned() else { return };
        if !self.details.contains_key(&game.id) {
            self.details.insert(game.id.clone(), None);
            let game = game.clone();
            worker.run(move || Msg::Details(game.id.clone(), meta::details(&game)));
        }
        if self.page_open && !self.offers.contains_key(&game.id) {
            self.offers.insert(game.id.clone(), None);
            let (id, title) = (game.id.clone(), game.title.clone());
            worker.run(move || Msg::Offers(id, meta::deals_for(&title)));
        }
        if self.page_open && !self.beat.contains_key(&game.id) {
            self.beat.insert(game.id.clone(), None);
            let (game, config) = (game.clone(), self.config.clone());
            worker.run(move || {
                // Without times there is still a page to open, so errors need no message.
                let times = meta::beat_times(&game, &config).ok().flatten();
                let link = times.as_ref().and_then(|t| t.url.clone()).unwrap_or_else(|| meta::beat_link(&game));
                Msg::Beat(game.id, Beat { times, link })
            });
        }
        if self.page_open && !self.needs.contains_key(&game.id) {
            self.needs.insert(game.id.clone(), vec![]);
            let config = self.config.clone();
            worker.run(move || Msg::Needs(game.id.clone(), emulators::requirements(&game, &config)));
        }
    }

    pub fn act(&mut self, action: Action, worker: &Worker) {
        self.touch();
        match action {
            Action::Open(tab) => return self.open_tab(tab, worker),
            Action::TabStep(step) => {
                let at = Tab::ALL.iter().position(|t| t.0 == self.tab).unwrap_or(0) as i32;
                let next = (at + step).rem_euclid(Tab::ALL.len() as i32) as usize;
                return self.open_tab(Tab::ALL[next].0, worker);
            }
            _ => {}
        }
        match self.tab {
            Tab::Library if self.page_open => self.act_page(action, worker),
            Tab::Library => self.act_library(action, worker),
            Tab::Deals => self.act_deals(action, worker),
            Tab::Add => self.act_add(action, worker),
        }
    }

    fn open_tab(&mut self, tab: Tab, worker: &Worker) {
        self.tab = tab;
        self.page_open = false;
        if tab == Tab::Deals && !matches!(self.deals, Some(Ok(_))) {
            self.load_deals(worker);
        }
    }

    fn load_deals(&mut self, worker: &Worker) {
        self.deals = None;
        worker.run(|| Msg::Deals(meta::top_deals()));
    }

    fn act_library(&mut self, action: Action, worker: &Worker) {
        let last = self.shown.len().saturating_sub(1);
        let before = self.selected;
        match action {
            Action::Left => self.selected = self.selected.saturating_sub(1),
            Action::Right => self.selected = (self.selected + 1).min(last),
            Action::FilterStep(step) => {
                self.filter = (self.filter as i32 + step).rem_euclid(self.filters().len() as i32) as usize;
                self.selected = 0;
                self.apply_filter();
            }
            Action::Filter(index) => {
                self.filter = index;
                self.selected = 0;
                self.apply_filter();
            }
            Action::Pick(index) if index != self.selected => self.selected = index.min(last),
            Action::Accept | Action::Up | Action::Pick(_) if self.game().is_some() => {
                self.open_page();
            }
            Action::Play => self.play(worker),
            Action::Shelf => self.cycle_shelf(),
            Action::Trailer => self.trailer(),
            _ => {}
        }
        if self.selected != before {
            self.settle = 0.0;
        }
    }

    fn open_page(&mut self) {
        self.page_open = true;
        self.viewing = false;
        self.strip = Strip::Buttons;
        self.focus = 0;
        // Being offline earlier shouldn't leave the page empty for good.
        if let Some(id) = self.game().map(|g| g.id.clone()) {
            if matches!(self.details.get(&id), Some(Some(Err(_)))) {
                self.details.remove(&id);
            }
            if matches!(self.offers.get(&id), Some(Some(Err(_)))) {
                self.offers.remove(&id);
            }
        }
    }

    fn act_page(&mut self, action: Action, worker: &Worker) {
        let strips = self.strips();
        let Some(at) = strips.iter().position(|(strip, _)| *strip == self.strip) else {
            // A rescan can take away what was in focus.
            self.viewing = false;
            self.strip = Strip::Buttons;
            self.focus = 0;
            self.page_open &= action != Action::Back;
            return;
        };
        let last = strips[at].1 - 1;
        self.focus = self.focus.min(last);
        match action {
            Action::Left => self.focus = self.focus.saturating_sub(1),
            Action::Right => self.focus = (self.focus + 1).min(last),
            Action::Back | Action::Accept | Action::Up | Action::Down | Action::PickOn(..) if self.viewing => {
                self.viewing = false;
            }
            _ if self.viewing => {}
            Action::Back => self.page_open = false,
            Action::Up if at > 0 => (self.strip, self.focus) = (strips[at - 1].0, 0),
            Action::Down if at + 1 < strips.len() => (self.strip, self.focus) = (strips[at + 1].0, 0),
            Action::Play => self.play(worker),
            Action::Shelf if self.strip == Strip::Buttons => self.cycle_shelf(),
            Action::Trailer => self.trailer(),
            Action::Accept => self.choose(worker),
            Action::Pick(index) => {
                (self.strip, self.focus) = (Strip::Buttons, index);
                self.choose(worker);
            }
            Action::PickOn(strip, index) => {
                (self.strip, self.focus) = (strip, index);
                self.choose(worker);
            }
            _ => {}
        }
    }

    /// Does what the focused item on the game page is for.
    fn choose(&mut self, worker: &Worker) {
        let offer = match self.strip {
            Strip::Screenshots => {
                self.viewing = true;
                return;
            }
            Strip::Offers => self.focus,
            Strip::Buttons => match self.buttons().get(self.focus) {
                Some(Button::Play) => return self.play(worker),
                Some(Button::Shelf) => return self.cycle_shelf(),
                Some(Button::Trailer) => return self.trailer(),
                Some(Button::Offer) => 0,
                Some(Button::Beat) => {
                    if let Some(link) = self.game().and_then(|g| self.beat(g)).map(|b| b.link.clone()) {
                        self.open_url(&link);
                    }
                    return;
                }
                None => return,
            },
        };
        if let Some(url) = self.game().and_then(|g| self.offers(g).get(offer)).map(|d| d.url.clone()) {
            self.open_url(&url);
        }
    }

    fn act_deals(&mut self, action: Action, worker: &Worker) {
        if action == Action::Back {
            self.tab = Tab::Library;
            return;
        }
        let deals = match &self.deals {
            Some(Ok(deals)) => deals,
            Some(Err(_)) if action == Action::Accept => return self.load_deals(worker),
            _ => return,
        };
        let last = deals.len().saturating_sub(1);
        match action {
            Action::Left => self.deal = self.deal.saturating_sub(1),
            Action::Right => self.deal = (self.deal + 1).min(last),
            Action::Up if self.deal >= DEAL_COLUMNS => self.deal -= DEAL_COLUMNS,
            Action::Down => self.deal = (self.deal + DEAL_COLUMNS).min(last),
            Action::Pick(index) if index != self.deal => self.deal = index.min(last),
            Action::Accept | Action::Pick(_) => {
                if let Some(url) = deals.get(self.deal).map(|d| d.url.clone()) {
                    self.open_url(&url);
                }
            }
            _ => {}
        }
    }

    fn act_add(&mut self, action: Action, worker: &Worker) {
        if let Some(question) = self.question.clone() {
            return self.act_question(question, action, worker);
        }
        if let Some(row) = moved(self.row, self.rows.len(), action) {
            self.row = row;
            return;
        }
        match action {
            Action::Back if self.opening.is_some() => self.opening = None,
            Action::Back => match self.trail.last().cloned() {
                Some(Some(folder)) => self.open_folder(folder, false, worker),
                Some(None) => self.show_places(),
                None => self.tab = Tab::Library,
            },
            Action::Accept | Action::Pick(_) if self.opening.is_none() => match self.rows.get(self.row) {
                Some(Row::Up) => self.leave_folder(worker),
                Some(Row::AddFolder) => {
                    if let Some(folder) = self.folder.clone() {
                        self.add(folder, worker);
                    }
                }
                Some(Row::Entry(Entry { path, folder: true })) => self.open_folder(path.clone(), true, worker),
                Some(Row::Entry(entry)) => self.add(entry.path.clone(), worker),
                None => {}
            },
            _ => {}
        }
    }

    /// How many answers the open question has.
    pub fn answers(&self) -> usize {
        match self.question {
            Some(Question::GameOrEmulator(_)) => 2,
            Some(_) => emulators::consoles().count(),
            None => 0,
        }
    }

    fn ask(&mut self, question: Question, answer: usize) {
        self.question = Some(question);
        self.answer = answer;
    }

    fn act_question(&mut self, question: Question, action: Action, worker: &Worker) {
        if let Some(answer) = moved(self.answer, self.answers(), action) {
            self.answer = answer;
            return;
        }
        match (action, question) {
            (Action::Back, Question::EmulatorConsole(path)) => self.ask(Question::GameOrEmulator(path), 1),
            (Action::Back, _) => self.question = None,
            (Action::Accept | Action::Pick(_), Question::GameOrEmulator(path)) => {
                if self.answer == 1 {
                    return self.ask(Question::EmulatorConsole(path), 0);
                }
                self.question = None;
                library::add_game(&path, &mut self.config);
                self.added(format!("{} is in your library", name_of(&path)), worker);
            }
            (Action::Accept | Action::Pick(_), Question::EmulatorConsole(path)) => {
                let Some((id, console)) = emulators::consoles().nth(self.answer) else { return };
                self.question = None;
                match emulators::use_for_console(id, &path, &mut self.config) {
                    Ok(()) => {
                        // It may have been added as a game by mistake before.
                        self.config.local_games.retain(|game| *game != path);
                        self.added(format!("{console} games now open with {}", name_of(&path)), worker);
                    }
                    Err(error) => self.say(error),
                }
            }
            (Action::Accept | Action::Pick(_), Question::RomConsole(path)) => {
                let Some((id, _)) = emulators::consoles().nth(self.answer) else { return };
                self.question = None;
                self.config.rom_systems.insert(path.to_string_lossy().into_owned(), id.into());
                self.add(path, worker);
            }
            _ => {}
        }
    }

    fn open_folder(&mut self, path: PathBuf, deeper: bool, worker: &Worker) {
        self.opening = Some(Opening { path: path.clone(), deeper, since: Instant::now() });
        worker.run(move || {
            let entries = list(&path);
            Msg::Folder(path, entries)
        });
    }

    fn show_folder(&mut self, path: PathBuf, entries: Option<Vec<Entry>>) {
        // Anything else is an answer to a folder the user has already moved on from.
        let Some(opening) = self.opening.take_if(|o| o.path == path) else { return };
        let left = self.folder.replace(path);
        if opening.deeper {
            self.trail.push(left.clone());
        } else if self.trail.last() == Some(&self.folder) {
            self.trail.pop();
        }
        self.locked = entries.is_none();
        let entries = entries.unwrap_or_default();
        let add = (!entries.is_empty()).then_some(Row::AddFolder);
        self.rows = add.into_iter().chain([Row::Up]).chain(entries.into_iter().map(Row::Entry)).collect();
        self.row = if opening.deeper { None } else { self.row_of(left.as_deref()) }.unwrap_or(if self.rows.len() > 2 {
            2
        } else {
            0
        });
    }

    fn show_places(&mut self) {
        let left = self.folder.take();
        self.trail.clear();
        self.locked = false;
        self.rows = places();
        self.row = self.row_of(left.as_deref()).unwrap_or(0);
    }

    fn row_of(&self, wanted: Option<&Path>) -> Option<usize> {
        self.rows.iter().position(|row| matches!(row, Row::Entry(e) if Some(&*e.path) == wanted))
    }

    fn leave_folder(&mut self, worker: &Worker) {
        match self.folder.as_ref().and_then(|f| f.parent()).map(PathBuf::from) {
            Some(parent) => self.open_folder(parent, false, worker),
            None => self.show_places(),
        }
    }

    fn add(&mut self, path: PathBuf, worker: &Worker) {
        let name = name_of(&path);
        let message = match library::add_path(&path, &mut self.config) {
            Ok(Added::Game) => format!("{name} is in your library"),
            Ok(Added::Emulator(emulator)) => format!("{emulator} is ready to use"),
            Ok(Added::RomFolder) => format!("Games in {name} are in your library"),
            Ok(Added::GameOrEmulator(path)) => return self.ask(Question::GameOrEmulator(path), 0),
            Ok(Added::WhichConsole(path)) => return self.ask(Question::RomConsole(path), 0),
            Err(error) => return self.say(error),
        };
        self.added(message, worker);
    }

    fn added(&mut self, message: String, worker: &Worker) {
        self.say(message);
        self.save();
        self.rescan(worker);
    }

    fn play(&mut self, worker: &Worker) {
        let Some(game) = self.game().cloned() else { return };
        self.say(format!("Starting {}", game.title));
        let config = self.config.clone();
        worker.run(move || Msg::Launched(library::launch(&game, &config)));
    }

    fn cycle_shelf(&mut self) {
        let Some(game) = self.game() else { return };
        let next = match self.shelf(game) {
            Shelf::None => Shelf::Backlog,
            Shelf::Backlog => Shelf::Playing,
            Shelf::Playing => Shelf::Finished,
            Shelf::Finished => Shelf::None,
        };
        let id = game.id.clone();
        self.config.shelves.insert(id, next);
        self.save();
    }

    fn trailer(&mut self) {
        let url = self.game().and_then(|g| self.detail(g)?.trailer_url.clone());
        match url {
            Some(url) => self.open_url(&url),
            None => self.say("No trailer found for this game"),
        }
    }

    fn open_url(&mut self, url: &str) {
        match library::open_url(url) {
            Ok(()) => self.say("Opened in your browser"),
            Err(error) => self.say(error),
        }
    }
}

/// Where a list's selection goes, or None if the action does not move it.
fn moved(at: usize, count: usize, action: Action) -> Option<usize> {
    let last = count.saturating_sub(1);
    match action {
        Action::Up => Some(at.saturating_sub(1)),
        Action::Down => Some((at + 1).min(last)),
        Action::FilterStep(step) if step < 0 => Some(at.saturating_sub(PAGE)),
        Action::FilterStep(_) => Some((at + PAGE).min(last)),
        Action::Pick(index) if index != at => Some(index.min(last)),
        _ => None,
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub fn home() -> PathBuf {
    data_dir().parent().map(PathBuf::from).unwrap_or_default()
}

/// Starting points for finding games: common folders, then drives.
fn places() -> Vec<Row> {
    let home = home();
    let mut places: Vec<_> = ["Downloads", "Desktop", "Documents", "Games"].iter().map(|f| home.join(f)).collect();
    places.push(home);
    #[cfg(windows)]
    places.extend((b'C'..=b'Z').map(|d| PathBuf::from(format!("{}:\\", d as char))));
    #[cfg(not(windows))]
    places.extend(["/", "/mnt", "/media", "/run/media", "/Volumes", "/Applications"].map(PathBuf::from));
    places.into_iter().filter(|p| p.is_dir()).map(|path| Row::Entry(Entry { path, folder: true })).collect()
}

/// Folders first, then files, leaving out hidden files and ones that are never games.
fn list(path: &Path) -> Option<Vec<Entry>> {
    const SKIP: [&str; 16] = [
        "dll", "txt", "ini", "log", "dat", "json", "xml", "png", "jpg", "ico", "pdf", "html", "sys", "msi", "url",
        "lnk",
    ];
    let mut entries: Vec<_> = std::fs::read_dir(path)
        .ok()?
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with(['.', '$']))
        .map(|e| {
            let path = e.path();
            // A Mac program is a folder, but is picked like a file.
            let folder = path.is_dir() && path.extension().is_none_or(|e| e != "app");
            Entry { path, folder }
        })
        .filter(|e| {
            let kind = e.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            e.folder || !SKIP.contains(&kind.as_str())
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.folder, e.path.to_string_lossy().to_lowercase()));
    Some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes through the actions, waiting for folders to load after each one.
    fn go(app: &mut App, worker: &Worker, actions: &[Action]) {
        for &action in actions {
            app.act(action, worker);
            let start = Instant::now();
            while app.opening.is_some() && start.elapsed().as_secs() < 5 {
                worker.take(4).into_iter().for_each(|msg| app.receive(msg));
            }
        }
    }

    fn selected(app: &App) -> String {
        match app.rows.get(app.row) {
            Some(Row::Entry(entry)) => name_of(&entry.path),
            Some(Row::Up) => "up".into(),
            Some(Row::AddFolder) => "add".into(),
            None => "nothing".into(),
        }
    }

    #[test]
    fn browsing_keeps_the_place() {
        let root = std::env::temp_dir().join(format!("onlauncher-browse-{}", std::process::id()));
        for folder in ["a", "b/inner", "c"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::fs::write(root.join("b/readme.txt"), "").unwrap();
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, ..default() };
        app.rows = vec![Row::Entry(Entry { path: root.clone(), folder: true })];

        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.rows.len()), ("a", 5));
        go(&mut app, &worker, &[Action::Down, Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.rows.len()), ("inner", 3));
        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.rows.len(), app.locked), ("up", 1, false));
        go(&mut app, &worker, &[Action::Back]);
        assert_eq!(selected(&app), "inner");
        // The row for going up lands in the same place as going back.
        go(&mut app, &worker, &[Action::Up, Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.trail.len()), ("b", 1));
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.folder.is_none() && app.trail.is_empty());
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.tab == Tab::Library);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_folders_and_late_answers() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, ..default() };
        app.open_folder("/no/such/folder".into(), true, &worker);
        app.receive(Msg::Folder("/other".into(), Some(vec![])));
        assert!(app.folder.is_none());
        app.receive(Msg::Folder("/no/such/folder".into(), list(Path::new("/no/such/folder"))));
        assert!(app.locked && app.rows.len() == 1);
    }

    #[test]
    fn questions_go_back_one_step() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, ..default() };
        app.ask(Question::GameOrEmulator("cake".into()), 0);
        go(&mut app, &worker, &[Action::Down, Action::Down, Action::Accept]);
        assert_eq!(app.question, Some(Question::EmulatorConsole("cake".into())));
        go(&mut app, &worker, &[Action::FilterStep(1), Action::Back]);
        assert_eq!((app.question.clone(), app.answer), (Some(Question::GameOrEmulator("cake".into())), 1));
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.question.is_none() && app.tab == Tab::Add);
    }

    #[test]
    fn deals_can_always_be_left() {
        let worker = Worker::default();
        for deals in [None, Some(Err(String::new())), Some(Ok(vec![]))] {
            let mut app = App { tab: Tab::Deals, deals, ..default() };
            go(&mut app, &worker, &[Action::Down, Action::Back]);
            assert!(app.tab == Tab::Library);
        }
    }
}
