//! What is on screen and what each button does. No drawing here.
use crate::worker::{Msg, Worker};
use bevy::{platform::collections::HashMap, prelude::*};
use onlauncher_core::{library::Added, *};
use std::path::PathBuf;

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
}

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Play,
    Shelf,
    Trailer,
    Offer,
}

pub enum Row {
    AddFolder,
    Up,
    Entry(PathBuf),
}

pub const DEAL_COLUMNS: usize = 4;

#[derive(Resource)]
pub struct App {
    pub tab: Tab,
    pub games: Vec<Game>,
    /// Indices into `games` after filtering.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub filter: usize,
    pub page_open: bool,
    pub focus: usize,
    pub loading: bool,
    pub config: Config,
    pub details: HashMap<String, Option<Result<Details, String>>>,
    pub offers: HashMap<String, Option<Result<Vec<Deal>, String>>>,
    pub needs: HashMap<String, Vec<Requirement>>,
    pub deals: Option<Result<Vec<Deal>, String>>,
    pub deal: usize,
    pub folder: Option<PathBuf>,
    pub rows: Vec<Row>,
    pub row: usize,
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
            focus: 0,
            loading: true,
            config: Config::load(),
            details: default(),
            offers: default(),
            needs: default(),
            deals: None,
            deal: 0,
            folder: None,
            rows: places(),
            row: 0,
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
            (Tab::Library, true) => 0.62,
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
        }
        buttons
    }

    pub fn best_offer(&self, game: &Game) -> Option<&Deal> {
        self.offers.get(&game.id)?.as_ref()?.as_ref().ok()?.first()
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
            Msg::Needs(id, needs) => {
                self.needs.insert(id, needs);
            }
            Msg::Deals(result) => self.deals = Some(result),
            Msg::Folder(path, entries) => {
                self.rows = [Row::AddFolder, Row::Up].into_iter().chain(entries.into_iter().map(Row::Entry)).collect();
                self.folder = Some(path);
                self.row = if self.rows.len() > 2 { 2 } else { 0 };
            }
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
            Tab::Deals => self.act_deals(action),
            Tab::Add => self.act_add(action, worker),
        }
    }

    fn open_tab(&mut self, tab: Tab, worker: &Worker) {
        self.tab = tab;
        self.page_open = false;
        if tab == Tab::Deals && !matches!(self.deals, Some(Ok(_))) {
            self.deals = None;
            worker.run(|| Msg::Deals(meta::top_deals()));
        }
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
                self.page_open = true;
                self.focus = 0;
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

    fn act_page(&mut self, action: Action, worker: &Worker) {
        let buttons = self.buttons();
        match action {
            Action::Back | Action::Down => self.page_open = false,
            Action::Left => self.focus = self.focus.saturating_sub(1),
            Action::Right => self.focus = (self.focus + 1).min(buttons.len() - 1),
            Action::Play => self.play(worker),
            Action::Shelf => self.cycle_shelf(),
            Action::Trailer => self.trailer(),
            Action::Accept | Action::Pick(_) => {
                if let Action::Pick(index) = action {
                    self.focus = index;
                }
                match buttons.get(self.focus) {
                    Some(Button::Play) => self.play(worker),
                    Some(Button::Shelf) => self.cycle_shelf(),
                    Some(Button::Trailer) => self.trailer(),
                    Some(Button::Offer) => {
                        if let Some(url) = self.game().and_then(|g| self.best_offer(g)).map(|d| d.url.clone()) {
                            self.open_url(&url);
                        }
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

    fn act_deals(&mut self, action: Action) {
        let Some(Ok(deals)) = &self.deals else { return };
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
            Action::Back => self.tab = Tab::Library,
            _ => {}
        }
    }

    fn act_add(&mut self, action: Action, worker: &Worker) {
        match action {
            Action::Up => self.row = self.row.saturating_sub(1),
            Action::Down => self.row = (self.row + 1).min(self.rows.len().saturating_sub(1)),
            Action::Back if self.folder.is_some() => self.leave_folder(worker),
            Action::Back => self.tab = Tab::Library,
            Action::Pick(index) if index != self.row => self.row = index,
            Action::Accept | Action::Pick(_) => match self.rows.get(self.row) {
                Some(Row::Up) => self.leave_folder(worker),
                Some(Row::AddFolder) => {
                    if let Some(folder) = self.folder.clone() {
                        self.add(folder, worker);
                    }
                }
                Some(Row::Entry(path)) => {
                    let path = path.clone();
                    if path.is_dir() && path.extension().is_none_or(|e| e != "app") {
                        self.enter_folder(path, worker);
                    } else {
                        self.add(path, worker);
                    }
                }
                None => {}
            },
            _ => {}
        }
    }

    fn enter_folder(&mut self, path: PathBuf, worker: &Worker) {
        worker.run(move || {
            let entries = list(&path);
            Msg::Folder(path, entries)
        });
    }

    fn leave_folder(&mut self, worker: &Worker) {
        match self.folder.as_ref().and_then(|f| f.parent()).map(PathBuf::from) {
            Some(parent) => self.enter_folder(parent, worker),
            None => {
                self.folder = None;
                self.rows = places();
                self.row = 0;
            }
        }
    }

    fn add(&mut self, path: PathBuf, worker: &Worker) {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        match library::add_path(&path, &mut self.config) {
            Ok(added) => {
                self.say(match added {
                    Added::Game => format!("{name} is in your library"),
                    Added::Emulator(emulator) => format!("{emulator} is ready to use"),
                    Added::RomFolder => format!("Games in {name} are in your library"),
                });
                self.save();
                self.rescan(worker);
            }
            Err(error) => self.say(error),
        }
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

/// Starting points for finding games: common folders, then drives.
fn places() -> Vec<Row> {
    let home = data_dir().parent().map(PathBuf::from).unwrap_or_default();
    let mut places: Vec<_> = ["Downloads", "Desktop", "Documents", "Games"].iter().map(|f| home.join(f)).collect();
    places.push(home);
    #[cfg(windows)]
    places.extend((b'C'..=b'Z').map(|d| PathBuf::from(format!("{}:\\", d as char))));
    #[cfg(not(windows))]
    places.extend(["/", "/mnt", "/media", "/run/media", "/Volumes", "/Applications"].map(PathBuf::from));
    places.into_iter().filter(|p| p.is_dir()).map(Row::Entry).collect()
}

/// Folders first, then files, leaving out hidden files and ones that are never games.
fn list(path: &std::path::Path) -> Vec<PathBuf> {
    const SKIP: [&str; 16] = [
        "dll", "txt", "ini", "log", "dat", "json", "xml", "png", "jpg", "ico", "pdf", "html", "sys", "msi", "url",
        "lnk",
    ];
    let mut entries: Vec<_> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(['.', '$'])))
        .map(|p| (!p.is_dir(), p))
        .filter(|(file, p)| {
            !file || p.extension().is_none_or(|e| !SKIP.contains(&e.to_string_lossy().to_lowercase().as_str()))
        })
        .collect();
    entries.sort_by_key(|(file, p)| (*file, p.to_string_lossy().to_lowercase()));
    entries.into_iter().map(|(_, p)| p).collect()
}
