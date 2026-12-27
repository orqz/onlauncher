//! What is on screen and what each button does. No drawing here.
mod browse;
pub mod market;
mod more;
mod own;
mod page;
pub mod prices;
mod scout;
mod updates;
mod watch;
mod yours;

use crate::{
    choices::{Choices, Removed},
    friends::Panel,
    grid::{self, Grid, Part},
    options::{self, Options},
    owned::Stores,
    picker::Picker,
    quick::{self, Quick},
    review::Review,
    settings::{self, Settings},
    sift,
    sound::Cue,
    stock::Stock,
    worker::{Beat, Msg, Worker, catch},
    writing::Writing,
    you::{self, You},
};
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
pub use browse::{Browse, Choice, Known};
#[cfg(test)]
pub use more::tests as more_tests;
pub use more::{Found, LINKS, Piece, date, day};
use onlauncher_core::{
    history::History,
    letters::Layout,
    library::Refused,
    meta::SharpArt,
    pad::{self, Brand},
    play::Session,
    *,
};
#[cfg(test)]
pub use own::tests as own_tests;
pub use page::{Below, Button, Page, Strip};
use std::{
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};
pub use watch::{Stage, Trailer};
#[cfg(test)]
pub use yours::tests as yours_tests;
pub use yours::{Filter, SESSIONS, Spot};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Library,
    Search,
    Deals,
    Add,
    Settings,
    /// Opens from the profile, so it is not in the menu.
    You,
}

impl Tab {
    /// In menu order, from top to bottom.
    pub const ALL: [Tab; 5] = [Tab::Library, Tab::Search, Tab::Deals, Tab::Add, Tab::Settings];
}

/// What is in focus on the home screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    Play,
    Favourite,
    List,
    /// The button below the list.
    All,
    /// The button that connects friends, or the open panel.
    Friends,
    /// At the top right. Opens You.
    Profile,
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
    /// A long way through a list.
    PageStep(i32),
    Quit,
    Open(Tab),
    /// Focuses the menu.
    Menu,
    Favourite,
    AllGames,
    /// Opens the search in All games.
    Search,
    /// A filter or a letter in All games was clicked.
    Filter(usize),
    Key(usize),
    /// Searches again for something from before.
    Past(usize),
    /// So was something in the panel with filters, a collection, an entry of the list over everything, or something
    /// in "What should I play?".
    Sift(sift::Spot),
    Tile(usize),
    Choose(usize),
    Ask(usize),
    Connect,
    /// Opens the friends panel, or closes it.
    Friends,
    /// Someone in it was clicked.
    Friend(usize),
    /// A card, deal, row or button was clicked.
    Pick(usize),
    /// Something further down the game page was clicked.
    PickOn(Strip, usize),
    /// Something in Deals besides the games was clicked.
    Market(market::Press),
    /// All prices of the game whose page is open.
    Prices,
    /// So was something in its third part.
    Yours(Spot),
    /// Or in its fourth.
    Piece(Piece),
    /// A button next to the list of folders was clicked.
    Side(usize),
    /// Something in the settings was clicked.
    Set(settings::Spot),
    /// Opens You, or goes back from there.
    You,
    /// Opens the year in review.
    Review,
    /// One of its pages was clicked.
    Turn(usize),
    /// A day in the chart was clicked.
    Day(usize),
    /// Opens or closes the filters.
    View,
    /// Shows the shelves and collections for a game.
    PutOn,
    /// Chooses a game for those who can't.
    Picker,
    /// The options of a game.
    Options,
    /// Opens or closes the quick menu.
    Quick,
    /// Something in them was clicked.
    Option(options::Spot),
    /// Something in the quick menu was clicked.
    QuickAt(quick::Spot),
    /// A row of a page like that was clicked.
    Row(usize),
    /// Shows all keys.
    Help,
    /// A key of the keyboard on screen was clicked, by row and column.
    Letter(usize, usize),
}

pub enum Row {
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

/// Looking for games, which happens once at a time so that an older answer never replaces a newer one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scan {
    Idle,
    Running,
    /// Running, but something was added in the meantime.
    Again,
    /// To be started with the next frame.
    Due,
}

/// A folder being read in the background.
pub struct Opening {
    path: PathBuf,
    /// Entered from the list, not returned to.
    deeper: bool,
    pub since: Instant,
}

const ASK_TO_QUIT: &str = "Press again to quit";
/// How many games the home screen picks out.
pub const PICKS: usize = 6;
/// Rows skipped at once in a long list.
const PAGE: usize = 8;

/// Everything an action can change about where the user is, to tell what it did.
struct Place {
    tab: Tab,
    menu: bool,
    searching: bool,
    grid: grid::Spot,
    spot: (Zone, usize, Strip, usize, usize, usize, usize, settings::Focus, usize),
    you: you::Spot,
    /// The friends panel, the game page, and a screenshot or trailer.
    page: (usize, bool, bool, bool, bool),
    shop: Option<(prices::Part, usize, usize, usize, bool)>,
    market: market::Spot,
    yours: yours::Place,
    question: Option<Question>,
    side: Option<usize>,
    folder: Option<PathBuf>,
    /// Whether the folder being read is a step deeper.
    opening: Option<bool>,
    quit: bool,
}

impl Place {
    /// The sound for getting from here to `now`, for actions that have none of their own.
    fn cue(&self, now: &Place, action: Action) -> Option<Cue> {
        // The app is gone before a sound could end.
        if now.quit {
            return None;
        }
        let back = action == Action::Back;
        if now.tab != self.tab {
            return Some(match action {
                Action::Back => Cue::Back,
                Action::AllGames => Cue::Open,
                _ => Cue::Tab,
            });
        }
        let deeper = now.page > self.page
            || now.searching && !self.searching
            || now.question.is_some() && now.question != self.question
            || now.opening == Some(true) && self.opening.is_none();
        if deeper && !back {
            return Some(Cue::Open);
        }
        let left = now.page != self.page
            || now.searching != self.searching
            || now.question != self.question
            || now.folder != self.folder
            || now.opening != self.opening;
        if left {
            return Some(Cue::Back);
        }
        if now.spot != self.spot
            || now.grid != self.grid
            || now.you != self.you
            || now.menu != self.menu
            || now.shop != self.shop
            || now.market != self.market
            || now.side != self.side
            || now.yours != self.yours
        {
            return Some(if back { Cue::Back } else { Cue::Move });
        }
        matches!(action, Action::Left | Action::Right | Action::Up | Action::Down | Action::Back).then_some(Cue::Edge)
    }
}

#[derive(Resource)]
pub struct App {
    pub tab: Tab,
    /// What is installed, then what the user owns besides that.
    pub games: Vec<Game>,
    /// How many of `games` are installed.
    pub installed: usize,
    pub stores: Stores,
    /// Counts how often the country changed, so that late prices of another one can be told apart.
    pub countries: u64,
    pub stock: Stock,
    /// What was played through onlauncher, read again with the library.
    pub history: History,
    pub grid: Grid,
    pub you: You,
    /// The list on the home screen, as indices into `games`.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub zone: Zone,
    /// What was just pressed without a pointer, so that it can give way.
    pub tap: Option<Zone>,
    /// The menu on the left has the focus, whatever the screen.
    pub menu: bool,
    pub settings: Settings,
    /// There is a button to connect friends with.
    pub can_connect: bool,
    pub friends: Panel,
    pub quick: Quick,
    /// The game that a shortcut asked for, by id or title.
    pub wanted: Option<String>,
    /// Those of the game in focus, while they are open.
    pub options: Option<Options>,
    /// Ids of games whose saves are being copied or put back, also after their options were closed.
    pub saving: Vec<String>,
    pub updates: updates::Updates,
    /// "What should I play?", over whatever screen it was asked on.
    pub picker: Option<Picker>,
    /// The year in review, over You.
    pub review: Option<Review>,
    /// A list over everything else.
    pub choices: Option<Choices>,
    /// Can still be brought back.
    pub removed: Option<Removed>,
    /// A line of text is being written, over everything else.
    pub writing: Option<Writing>,
    /// The keys of the keyboard on screen.
    pub layout: Layout,
    /// Game id to why it was picked.
    pub tags: HashMap<String, &'static str>,
    pub page_open: bool,
    /// Where the focus is on the game page: which strip, and which item in it.
    pub strip: Strip,
    pub focus: usize,
    pub page: Page,
    /// A screenshot fills the screen.
    pub viewing: bool,
    /// A trailer does.
    pub trailer: Option<Trailer>,
    pub loading: bool,
    pub scan: Scan,
    pub config: Config,
    pub saver: crate::saving::Saver,
    pub details: HashMap<String, Option<Result<Details, String>>>,
    /// Sharper pictures than the ones on disk, by game id.
    pub sharp: HashMap<String, SharpArt>,
    pub offers: HashMap<String, Option<Result<Vec<Deal>, String>>>,
    /// None while it is being looked up.
    pub beat: HashMap<String, Option<Beat>>,
    pub needs: HashMap<String, Vec<Requirement>>,
    pub shop: prices::Shop,
    pub market: market::Market,
    pub deals: Option<Result<Vec<Deal>, String>>,
    pub deal: usize,
    /// The button that opens the store has the focus, not the row of deals.
    pub deal_button: bool,
    /// A deal was opened without a pointer, so that it can give way.
    pub deal_tap: bool,
    /// Steam ids of deals whose scores were looked up.
    pub scored: HashSet<u32>,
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
    pub browse: Browse,
    pub toast: Option<(String, f32)>,
    /// The app closes at the end of the frame.
    pub quit: bool,
    /// How far a held direction or the wheel already is towards the next item, from -1 to 1.
    /// Add it to the selection to get a place that moves without steps.
    pub lean: Vec2,
    /// The sound for what just happened, until it is played.
    pub cue: Option<Cue>,
    /// Id of the game that is starting or running.
    pub playing: Option<String>,
    /// A game that just started. Taken by `aside`, which follows it.
    pub started: Option<(Game, Box<Session>)>,
    /// The start of that game is on screen. The game goes on without it.
    pub launching: bool,
    /// It was started from its page, so that is where to come back to.
    pub from_page: bool,
    /// Play was pressed on the game that is already running.
    pub resume: bool,
    pub gamepad: bool,
    /// A page over everything, such as the one with all keys.
    pub sheet: Option<crate::sheet::Sheet>,
    /// The screen saver is on.
    pub asleep: bool,
    /// The controller that was used last, and what is printed on it.
    pub pad: Option<Entity>,
    pub brand: Brand,
    /// Seconds that each button is down, by `Place`.
    pub down: [f32; pad::Place::ALL.len()],
    /// Seconds since the selection last moved.
    pub settle: f32,
    /// Goes up whenever the text on screen must be rebuilt.
    pub revision: u64,
}

impl Default for App {
    fn default() -> Self {
        let config = Config::load();
        Self {
            tab: Tab::Library,
            games: vec![],
            installed: 0,
            stores: default(),
            countries: 0,
            stock: default(),
            history: default(),
            grid: default(),
            you: default(),
            shown: vec![],
            selected: 0,
            zone: Zone::List,
            tap: None,
            menu: false,
            settings: default(),
            can_connect: false,
            friends: default(),
            quick: default(),
            wanted: None,
            options: None,
            saving: vec![],
            updates: default(),
            picker: None,
            review: None,
            choices: None,
            removed: None,
            writing: None,
            layout: default(),
            tags: default(),
            page_open: false,
            strip: Strip::Buttons,
            focus: 0,
            page: default(),
            viewing: false,
            trailer: None,
            loading: true,
            scan: Scan::Idle,
            details: default(),
            sharp: default(),
            offers: default(),
            beat: default(),
            needs: default(),
            shop: default(),
            market: default(),
            deals: None,
            deal: 0,
            deal_button: false,
            deal_tap: false,
            scored: default(),
            folder: None,
            trail: vec![],
            opening: None,
            locked: false,
            rows: browse::places(&config),
            config,
            saver: default(),
            row: 0,
            question: None,
            answer: 0,
            browse: default(),
            toast: None,
            quit: false,
            lean: Vec2::ZERO,
            cue: None,
            playing: None,
            started: None,
            launching: false,
            from_page: false,
            resume: false,
            gamepad: true,
            sheet: None,
            asleep: false,
            pad: None,
            brand: default(),
            down: default(),
            settle: 0.0,
            revision: 1,
        }
    }
}

impl App {
    pub fn game(&self) -> Option<&Game> {
        let (shown, selected) = self.current();
        shown.get(selected).map(|&i| &self.games[i])
    }

    /// The one selected at home, whatever screen is open.
    pub fn home_game(&self) -> Option<&Game> {
        self.shown.get(self.selected).map(|&i| &self.games[i])
    }

    /// The games to choose from on this screen, as indices into `games`, and which one is selected.
    pub fn current(&self) -> (&[usize], usize) {
        match self.tab {
            _ if self.review.is_some() => self.review.as_ref().map_or((&[], 0), |review| (&review.art, review.at)),
            _ if self.picker.is_some() => (self.picker.as_ref().map_or(&[], |picker| picker.won()), 0),
            // The art behind the collections is that of the selected one.
            Tab::Search if self.grid.in_tiles() => {
                (self.grid.tiles.get(self.grid.tile).map_or(&[], |tile| &tile.fan), 0)
            }
            Tab::Search => (&self.grid.shown, self.grid.selected),
            Tab::You => (&self.you.shown, self.you.place),
            _ => (&self.shown, self.selected),
        }
    }

    pub fn detail(&self, game: &Game) -> Option<&Details> {
        self.details.get(&game.id)?.as_ref()?.as_ref().ok()
    }

    /// The user's own pictures of a game. The game has them already, but sharper ones must not replace them.
    fn own_art(&self, game: &Game) -> Option<&OwnArt> {
        self.config.library.art.get(&game.id)
    }

    pub fn logo(&self, game: &Game) -> Option<PathBuf> {
        if self.own_art(game).is_some_and(|art| art.logo.is_some()) {
            return game.logo.clone();
        }
        self.sharp.get(&game.id).and_then(|sharp| sharp.logo.clone()).or_else(|| game.logo.clone())
    }

    pub fn cover(&self, game: &Game) -> Option<PathBuf> {
        if self.own_art(game).is_some_and(|art| art.cover.is_some()) {
            return game.cover.clone();
        }
        let sharp = self.sharp.get(&game.id).and_then(|sharp| sharp.cover.clone());
        sharp.or_else(|| game.cover.clone()).or_else(|| self.detail(game)?.cover.clone())
    }

    pub fn hero(&self, game: &Game) -> Option<PathBuf> {
        if self.own_art(game).is_some_and(|art| art.hero.is_some()) {
            return game.hero.clone();
        }
        let sharp = self.sharp.get(&game.id).and_then(|sharp| sharp.hero.clone());
        sharp.or_else(|| game.hero.clone()).or_else(|| self.detail(game)?.hero.clone())
    }

    /// Large art of a game on sale. None until the answer is there.
    pub fn deal_art(&self, deal: &Deal) -> Option<&SharpArt> {
        self.sharp.get(&meta::app_key(deal.steam_appid?))
    }

    /// The art behind everything. Blurred among all games, a cover does as well.
    pub fn scene(&self, game: &Game) -> Option<PathBuf> {
        let blurred = self.picker.is_none() && self.tab == Tab::Search && !self.page_open && !self.grid.is_row();
        self.hero(game).or_else(|| self.cover(game).filter(|_| blurred))
    }

    pub fn shelf(&self, game: &Game) -> Shelf {
        self.config.shelves.get(&game.id).copied().unwrap_or_default()
    }

    /// How far the backdrop recedes behind the current screen.
    pub fn dim(&self) -> f32 {
        match self.tab {
            _ if self.picker.is_some() || self.review.is_some() => 0.0,
            // The grid needs a calm background, while a row of games shows their art. The others blur it themselves.
            Tab::Search if !self.page_open && !self.grid.is_row() => 0.7,
            // The art itself is the light here.
            _ if self.config.comfort.dim_at_night && is_night(crate::clock::hour()) => 0.4,
            _ => 0.0,
        }
    }

    /// The game that the left side of the home screen and the page are about.
    pub fn front_game(&self) -> Option<&Game> {
        if self.page_open || self.options.is_some() { self.game() } else { self.home_game() }
    }

    /// Selects any game at home. One that is no pick joins them for now.
    pub fn bring(&mut self, index: usize) {
        if !self.shown.contains(&index) {
            self.list(None);
            self.shown.push(index);
        }
        let place = self.shown.iter().position(|&at| at == index).unwrap_or(0);
        if place != self.selected {
            self.selected = place;
            self.settle = 0.0;
        }
    }

    /// A game is in focus, so that buttons can do something with it.
    pub fn on_game(&self) -> bool {
        let here = match self.tab {
            _ if self.review.is_some()
                || self.options.is_some()
                || self.shop.sheet.is_some()
                || self.menu
                || self.launching
                || self.viewing
                || self.trailer.is_some()
                || self.choices.is_some() =>
            {
                false
            }
            _ if self.picker.is_some() => true,
            Tab::Library | Tab::Search | Tab::You if self.page_open => !self.in_part_of_yours() && !self.is_reading(),
            Tab::Library => !self.friends.open && !matches!(self.zone, Zone::All | Zone::Friends | Zone::Profile),
            Tab::Search => self.grid.part == Part::Games,
            Tab::You => self.you.part == you::Part::Games,
            _ => false,
        };
        here && self.game().is_some()
    }

    /// What holding a button does here, if anything. The names are those of an Xbox controller's places.
    pub fn held(&self, place: pad::Place) -> Option<Action> {
        match place {
            _ if self.launching || self.writing.is_some() => None,
            pad::Place::SmallLeft => {
                (!self.quick.open && self.sheet.is_none() && self.choices.is_none()).then_some(Action::Quick)
            }
            _ if self.quick.open || self.sheet.is_some() || self.choices.is_some() || self.shop.sheet.is_some() => None,
            // There it takes the rating back.
            pad::Place::Left if self.page_open && self.spot() == Some(Spot::Rating) => None,
            pad::Place::Left | pad::Place::Top
                if self.grid.marks.is_some() && self.tab == Tab::Search && !self.page_open =>
            {
                None
            }
            pad::Place::Left if self.on_game() => Some(Action::PutOn),
            pad::Place::SmallRight if self.on_game() => Some(Action::Options),
            pad::Place::Top
                if self.tab == Tab::Search && self.on_game() && !self.page_open && self.picker.is_none() =>
            {
                Some(Action::Picker)
            }
            _ => None,
        }
    }

    /// Going back from here would quit.
    pub fn at_root(&self) -> bool {
        let over = self.covered()
            || self.options.is_some()
            || self.choices.is_some()
            || self.picker.is_some()
            || self.shop.sheet.is_some();
        !over
            && self.tab == Tab::Library
            && !self.page_open
            && !self.friends.open
            && !self.menu
            && self.zone == Zone::List
    }

    /// Something lies over the whole screen, which then has to keep still.
    pub fn covered(&self) -> bool {
        self.writing.is_some() || self.quick.open || self.sheet.is_some() || self.asleep
    }

    /// Letters are typed rather than doing something.
    pub fn typing(&self) -> bool {
        self.writing.is_some() || !self.quick.open && self.sheet.is_none() && (self.searching() || self.filling())
    }

    pub fn typed(&mut self, text: &str) {
        match () {
            _ if self.writing.is_some() => self.write_in(text),
            _ if self.filling() => self.fill_in(text),
            _ => self.spell(text),
        }
    }

    /// Takes back a letter, or everything in a field.
    pub fn erase(&mut self, all: bool) {
        match () {
            _ if self.writing.is_some() => self.rub_out(all),
            _ if self.filling() => self.wipe(all),
            _ => self.unspell(),
        }
    }

    /// Fills the list on the home screen. The selection goes to `current` if it is still there.
    pub fn list(&mut self, current: Option<String>) {
        let picks = picks(&self.games[..self.installed], &self.config);
        self.tags = picks.iter().filter_map(|&(at, tag)| Some((self.games[at].id.clone(), tag?))).collect();
        self.shown = picks.into_iter().map(|(at, _)| at).collect();
        let at_home = !matches!(self.tab, Tab::Search | Tab::You);
        // An open page keeps its game, even one that is no pick any more.
        if at_home && (self.page_open || self.launching) {
            let open = self.games.iter().position(|game| Some(&game.id) == current.as_ref());
            self.shown.extend(open.filter(|at| !self.shown.contains(at)));
        }
        let place = self.shown.iter().position(|&i| Some(&self.games[i].id) == current.as_ref());
        self.selected = place.unwrap_or(0);
        if place.is_none() && at_home {
            // The game is gone, and its page must not turn into the page of another one.
            (self.page_open, self.viewing) = (false, false);
            self.settle = 0.0;
        }
        self.touch();
    }

    /// What there is to say about a game in a word or two. None when that would tell nothing.
    pub fn tag(&self, game: &Game) -> Option<String> {
        let shelf = match self.shelf(game) {
            Shelf::None => None,
            Shelf::Backlog => Some("Backlog"),
            Shelf::Playing => Some("Playing"),
            Shelf::Finished => Some("Finished"),
        };
        if let Some(words) = self.sorted_by(game) {
            return Some(words);
        }
        if let Some(words) = self.price_news(game) {
            return Some(words);
        }
        let words = self.tags.get(&game.id).copied().or(shelf);
        let console = || (game.source == Source::Emulated).then(|| game.platform.clone());
        words.map(String::from).or_else(|| hours(game)).or_else(console)
    }

    pub fn favourite(&self, game: &Game) -> bool {
        self.config.favourites.contains(&game.id)
    }

    pub fn beat(&self, game: &Game) -> Option<&Beat> {
        self.beat.get(&game.id)?.as_ref()
    }

    pub fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn say(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), 5.0));
        self.touch();
    }

    /// Like `say`, until something else is said.
    pub fn hold(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), f32::INFINITY));
        self.touch();
    }

    pub fn quiet(&mut self) {
        self.toast = None;
        self.touch();
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        self.cue = Some(Cue::Error);
        self.say(message);
    }

    pub fn save(&mut self) {
        // Tests must never write to the settings of whoever runs them.
        if cfg!(test) {
            return;
        }
        self.saver.save(&self.config);
    }

    pub fn check_saving(&mut self) {
        if let Some(error) = self.saver.problem() {
            match Config::closed() {
                Some(why) => self.fail(why),
                None => self.fail(format!("Couldn't save your settings: {error}")),
            }
        }
    }

    pub fn receive(&mut self, msg: Msg) {
        match msg {
            Msg::History(history) => {
                self.receive_history(history);
                self.page.yours.ask_again();
                self.page.own.ask_again();
            }
            Msg::Library(games) => {
                self.needs.clear();
                self.updates_are_old();
                self.scan = if self.scan == Scan::Again { Scan::Due } else { Scan::Idle };
                self.loading = self.scan == Scan::Due;
                self.fill(Some(games), None);
                self.keep_options();
            }
            Msg::Found(found, round) => self.learn_found(*found, round),
            Msg::Owned(owned, number) => self.receive_owned(owned, number),
            Msg::Installing(Err(error)) => return self.fail(error),
            Msg::Installing(Ok(())) => return,
            Msg::Details(id, result) => {
                self.keep_button(|app| drop(app.details.insert(id, Some(result))));
            }
            Msg::Offers(id, result) => {
                self.keep_button(|app| drop(app.offers.insert(id, Some(result))));
            }
            Msg::Beat(id, beat) => {
                // Its card comes before the offers, and the focus stays on the one it is on.
                let new = self.game().is_some_and(|game| game.id == id && self.beat(game).is_none());
                self.focus += (new && self.strip == Strip::Offers) as usize;
                self.beat.insert(id, Some(beat));
            }
            Msg::Needs(id, needs) => {
                self.needs.insert(id, needs);
            }
            Msg::Achievements(id, answer) => self.learn_achievements(id, answer),
            Msg::Pictures(pictures) => self.page.yours.learn_pictures(pictures),
            Msg::More(id, found) => self.learn_more(id, found),
            Msg::Own(id, shots, count) => self.learn_own(id, shots, count),
            Msg::Updates(waiting) => self.updates.waiting = waiting,
            Msg::Options(id, news) => self.hear_options(&id, news),
            Msg::Priced(msg, number) => {
                if number == self.countries {
                    self.receive(*msg);
                }
                return;
            }
            Msg::Deals(result) => {
                self.deals = Some(result);
                (self.deal, self.deal_button, self.settle) = (0, false, 0.0);
                self.learn_deals();
            }
            Msg::Scores(appid, (metacritic, positive)) => {
                let deals = self.deals.iter_mut().flatten().flatten().chain(self.market.on_screen());
                for deal in deals.filter(|deal| deal.steam_appid == Some(appid)) {
                    deal.metacritic = deal.metacritic.or(metacritic);
                    deal.steam_positive = deal.steam_positive.or(positive);
                }
            }
            Msg::Peek(path, round, look) => self.browse.learn(path, round, look),
            Msg::Folder(path, entries) => self.show_folder(path, entries),
            Msg::Settings(news) => self.hear(news),
            Msg::Quick(news) => return self.hear_quick(news),
            Msg::Shop(news) => self.hear_shop(news),
            Msg::Market(news) => return self.hear_market(news),
            Msg::Layout(layout) => self.layout = layout,
            Msg::Crashed => return self.crashed(),
            Msg::Saved(saved) => return self.hear_saved(saved),
            Msg::Launched(game, Err(refused)) => {
                if self.playing.as_ref().is_some_and(|id| *id != game.id) {
                    // Another game was started since, which matters more.
                    return;
                }
                self.playing = None;
                self.land();
                return match refused {
                    Refused::Saves(reason) => self.ask_to_play(game, reason),
                    Refused::Failed(reason) => self.fail(reason),
                };
            }
            Msg::Launched(game, Ok(session)) => {
                self.started = Some((game, session));
                return;
            }
            Msg::Picture(..) | Msg::FriendArt(..) => return,
        }
        self.touch();
    }

    /// Ends all waiting, as there is no telling whose answer is missing. Answers that still come are welcome.
    fn crashed(&mut self) {
        let sorry = "Something went wrong. Try again.";
        self.loading = false;
        self.scan = if self.scan == Scan::Again { Scan::Due } else { Scan::Idle };
        self.opening = None;
        self.details.values_mut().filter(|d| d.is_none()).for_each(|d| *d = Some(Err(sorry.into())));
        self.offers.values_mut().filter(|o| o.is_none()).for_each(|o| *o = Some(Err(sorry.into())));
        self.deals.get_or_insert_with(|| Err(sorry.into()));
        self.page.yours.give_up();
        self.page.more.give_up();
        self.fail(sorry);
    }

    /// Looks up the selected game once the selection has rested on it.
    pub fn fetch(&mut self, worker: &Worker) {
        if self.scan == Scan::Due && self.playing.is_none() {
            self.rescan(worker);
        }
        self.look_around(worker);
        self.fetch_options(worker);
        self.look_for_updates(worker);
        self.study(worker);
        if self.settle < 0.25 {
            return;
        }
        if self.tab == Tab::Deals {
            self.fetch_scores(worker);
        }
        let Some(game) = self.game().cloned() else { return };
        if !self.details.contains_key(&game.id) {
            self.details.insert(game.id.clone(), None);
            let game = game.clone();
            worker.run(move || Msg::Details(game.id.clone(), meta::details(&game)));
        }
        if self.page_open && !self.offers.contains_key(&game.id) {
            self.offers.insert(game.id.clone(), None);
            let (game, config, number) = (game.clone(), self.config.clone(), self.countries);
            worker.run(move || {
                let offers = meta::offers_in(&game, &meta::price_country(&config));
                Msg::Priced(Msg::Offers(game.id, offers).into(), number)
            });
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
            let game = game.clone();
            worker.run(move || Msg::Needs(game.id.clone(), emulators::requirements(&game, &config)));
        }
        if self.page_open {
            self.fetch_yours(&game, worker);
            self.fetch_more(&game, worker);
            self.fetch_pictures_of(&game, worker);
        }
    }

    /// Steam's own list of deals comes without scores.
    fn fetch_scores(&mut self, worker: &Worker) {
        let Some(deal) = self.sale().get(self.deal) else { return };
        let Some(appid) = deal.steam_appid.filter(|_| deal.metacritic.is_none() || deal.steam_positive.is_none())
        else {
            return;
        };
        if self.scored.insert(appid) {
            worker.run(move || Msg::Scores(appid, meta::scores(appid)));
        }
    }

    pub fn act(&mut self, action: Action, worker: &Worker) {
        if self.launching && action != Action::Quit {
            // Everything else has made way for the game.
            if action == Action::Back {
                self.land();
                self.cue = Some(Cue::Back);
                if let Some(title) = self.game().map(|game| crate::words::name(&game.title)) {
                    self.hold(format!("Still starting {title}"));
                }
            }
            return;
        }
        let before = self.place();
        let earlier = self.cue.take();
        self.perform(action, worker);
        self.cue = self.cue.or_else(|| before.cue(&self.place(), action)).or(earlier);
    }

    fn place(&self) -> Place {
        Place {
            tab: self.tab,
            menu: self.menu,
            searching: self.grid.search.is_some(),
            grid: self.grid.spot(),
            you: self.you.spot(),
            spot: (
                self.zone,
                self.selected,
                self.strip,
                self.focus,
                self.deal * 2 + self.deal_button as usize,
                self.row,
                self.answer,
                self.settings.focus(),
                self.friends.at,
            ),
            page: (
                self.grid.depth(),
                self.friends.open,
                self.page_open,
                self.shop.sheet.is_some(),
                self.viewing || self.trailer.is_some() || self.listing() || self.is_reading(),
            ),
            shop: self.shop.sheet.as_ref().map(|s| (s.part, s.button, s.row, s.point, s.wished.is_some())),
            market: self.market.spot(),
            yours: self.page.yours.place(),
            question: self.question.clone(),
            side: self.browse.button,
            folder: self.folder.clone(),
            opening: self.opening.as_ref().map(|o| o.deeper),
            quit: self.quit,
        }
    }

    fn perform(&mut self, action: Action, worker: &Worker) {
        self.touch();
        match action {
            Action::Quit => {
                self.quit = true;
                return;
            }
            _ if self.writing.is_some() => return self.act_writing(action),
            _ if self.quick.open => return self.act_quick(action, worker),
            _ if self.sheet.is_some() => return self.act_sheet(action),
            Action::Help => return self.open_sheet(crate::sheet::Page::Keys),
            Action::Quick => return self.toggle_quick(),
            _ if self.choices.is_some() => return self.act_choices(action, worker),
            _ if self.review.is_some() && !matches!(action, Action::Open(_)) => return self.act_review(action),
            Action::PutOn if self.on_game() => return self.offer_lists(),
            Action::Picker if self.shop.sheet.is_none() => return self.open_picker(),
            _ if self.picker.is_some()
                && !self.menu
                && !matches!(action, Action::Open(_) | Action::TabStep(_) | Action::Menu | Action::Search) =>
            {
                return self.act_picker(action, worker);
            }
            // The filters and what they found are next to each other, and these go from one to the other.
            Action::TabStep(_)
                if self.tab == Tab::Search && self.grid.sift.is_some() && !self.page_open && !self.menu =>
            {
                return self.act_grid(action, worker);
            }
            Action::TabStep(_) if self.is_reading() || self.options.is_some() => return,
            Action::Open(tab) => return self.open_tab(tab, worker),
            Action::TabStep(_) if self.market_holds_tabs() => {}
            Action::TabStep(step) => {
                // You comes before the first screen in the menu, and after the last.
                let at = Tab::ALL
                    .iter()
                    .position(|tab| *tab == self.tab)
                    .map_or(if step > 0 { -1 } else { 0 }, |at| at as i32);
                let next = (at + step).rem_euclid(Tab::ALL.len() as i32) as usize;
                return self.open_tab(Tab::ALL[next], worker);
            }
            Action::Menu if self.options.is_none() => {
                self.menu = true;
                return;
            }
            Action::You if self.tab != Tab::You || self.page_open || self.options.is_some() => return self.open_you(),
            Action::Search if self.tab != Tab::Search || self.page_open || self.options.is_some() => {
                self.open_tab(Tab::Search, worker)
            }
            _ if self.options.is_some() => return self.act_options(action, worker),
            Action::Options if options::fits(self.tab) && self.on_game() => return self.open_options(worker),
            _ if self.menu => return self.act_menu(action, worker),
            _ => {}
        }
        match self.tab {
            _ if self.shop.sheet.is_some() => self.act_prices(action),
            Tab::Library | Tab::Search | Tab::You if self.page_open => {
                self.act_page(action, worker);
                if !self.page_open {
                    // Its shelf may be another one now.
                    self.fill_you();
                }
            }
            Tab::You => self.act_you(action, worker),
            Tab::Library => self.act_library(action, worker),
            Tab::Deals => self.act_deals(action, worker),
            Tab::Add => self.act_add(action, worker),
            Tab::Settings => self.act_settings(action),
            Tab::Search => self.act_grid(action, worker),
        }
    }

    /// Where everybody may be.
    pub fn open_at_home(&mut self) {
        self.settings.leave();
        (self.tab, self.page_open, self.menu) = (Tab::Library, false, false);
    }

    pub fn open_tab(&mut self, tab: Tab, worker: &Worker) {
        if self.keeps_from(tab) {
            return;
        }
        self.close_friends();
        self.options = None;
        self.leave_yours();
        (self.picker, self.review) = (None, None);
        self.close_prices();
        self.tab = tab;
        self.page_open = false;
        self.menu = false;
        self.settings.leave();
        if tab == Tab::Deals {
            self.read_wishes(worker);
        }
        if tab == Tab::Deals && !matches!(self.deals, Some(Ok(_))) {
            self.load_deals(worker);
        }
        if tab == Tab::Deals {
            self.sort_market(false);
        }
    }

    fn load_deals(&mut self, worker: &Worker) {
        self.deals = None;
        let (config, number) = (self.config.clone(), self.countries);
        worker.run(move || {
            let deals = meta::deals::feed(&meta::price_country(&config)).map(|(deals, _)| deals);
            Msg::Priced(Msg::Deals(deals).into(), number)
        });
    }

    fn act_library(&mut self, action: Action, worker: &Worker) {
        if self.friends.open && self.act_friends(action, worker) {
            return;
        }
        let last = self.shown.len().saturating_sub(1);
        let before = self.selected;
        self.tap = match action {
            Action::Accept => Some(self.zone),
            Action::Play => Some(Zone::Play),
            Action::Favourite | Action::Trailer => Some(Zone::Favourite),
            _ => self.tap,
        };
        match (action, self.zone) {
            (Action::Up, Zone::All) | (Action::Down, Zone::Profile) => self.zone = Zone::List,
            (Action::Up, Zone::List) if self.selected == 0 => self.zone = Zone::Profile,
            (Action::Up, Zone::Profile) => {}
            (Action::Up, _) => self.selected = self.selected.saturating_sub(1),
            (Action::Down, Zone::List) if self.selected == last && self.has_more() => self.zone = Zone::All,
            (Action::Down, Zone::List | Zone::Play | Zone::Favourite) => self.selected = (self.selected + 1).min(last),
            (Action::PageStep(step), _) => {
                self.selected = self.selected.saturating_add_signed(step as isize * (PICKS as isize - 1)).min(last);
            }
            (Action::Accept, Zone::Profile) => self.open_you(),
            (Action::Left, Zone::Friends | Zone::Profile) => self.zone = Zone::List,
            (Action::Left, Zone::List | Zone::All) if self.game().is_some() => self.zone = Zone::Favourite,
            (Action::Left, Zone::Favourite) => self.zone = Zone::Play,
            (Action::Left, _) => self.menu = true,
            (Action::Right, Zone::Play) => self.zone = Zone::Favourite,
            (Action::Right, Zone::Favourite) => self.zone = Zone::List,
            (Action::Right, Zone::List | Zone::All | Zone::Profile) if self.can_connect => self.zone = Zone::Friends,
            (Action::Right, Zone::List | Zone::All | Zone::Profile) | (Action::Friends, _) => self.open_friends(),
            (Action::Accept, Zone::Play) | (Action::Play, _) => self.play(worker),
            (Action::Accept, Zone::Favourite) | (Action::Favourite | Action::Trailer, _) => self.toggle_favourite(),
            (Action::Accept, Zone::All) | (Action::AllGames, _) => {
                self.tab = Tab::Search;
                self.open_grid();
            }
            (Action::Accept, Zone::Friends) | (Action::Connect, _) => {
                self.open_tab(Tab::Settings, worker);
                self.show_connections();
            }
            (Action::Pick(index), _) if index != self.selected => {
                self.zone = Zone::List;
                self.selected = index.min(last);
            }
            (Action::Accept | Action::Pick(_), _) if self.game().is_some() => self.open_page(),
            (Action::Shelf, _) => self.cycle_shelf(),
            (Action::Back, zone) if zone != Zone::List => self.zone = Zone::List,
            (Action::Back, _) if matches!(&self.toast, Some((asked, _)) if asked == ASK_TO_QUIT) => self.quit = true,
            (Action::Back, _) => self.say(ASK_TO_QUIT),
            _ => {}
        }
        if self.selected != before {
            self.settle = 0.0;
        }
    }

    /// There is something to see in All games, so the button below the list is of use.
    pub fn has_more(&self) -> bool {
        !self.games.is_empty()
    }

    pub fn toggle_favourite(&mut self) {
        if self.asks_code() {
            return;
        }
        let Some(id) = self.game().map(|g| g.id.clone()) else { return };
        if !self.config.favourites.remove(&id) {
            self.config.favourites.insert(id);
        }
        self.cue = Some(Cue::Shelf);
        self.save();
    }

    /// The menu on the left. Going up and down in it changes the screen at once.
    fn act_menu(&mut self, action: Action, worker: &Worker) {
        let step = match action {
            Action::Up => -1,
            Action::Down => 1,
            // The circle is on the first screen while You is open.
            Action::Accept if self.tab == Tab::You => return self.open_tab(Tab::Library, worker),
            Action::Right | Action::Accept | Action::Back => {
                self.menu = false;
                return;
            }
            _ => return,
        };
        let at = Tab::ALL.iter().position(|tab| *tab == self.tab).unwrap_or(0) as i32;
        let next = Tab::ALL[(at + step).clamp(0, Tab::ALL.len() as i32 - 1) as usize];
        if next != self.tab {
            self.open_tab(next, worker);
            self.menu = true;
        }
    }

    /// Starts what a shortcut asked for, once the games are known.
    pub fn start_wanted(&mut self, worker: &Worker) {
        if self.launching {
            return;
        }
        let Some(wanted) = &self.wanted else { return };
        match library::pick(&self.games, wanted) {
            Ok(game) => {
                let id = game.id.clone();
                let at = self.games.iter().position(|game| game.id == id).unwrap_or(0);
                self.wanted = None;
                self.open_tab(Tab::Library, worker);
                self.bring(at);
                self.start(worker);
            }
            // It may still be found.
            Err(_) if self.scan != Scan::Idle => {}
            Err(problem) => {
                self.wanted = None;
                self.fail(problem);
            }
        }
    }

    pub fn play(&mut self, worker: &Worker) {
        if self.game().cloned().is_some_and(|game| self.keeps_from_playing(&game)) {
            return;
        }
        if self.installs() {
            return self.install(worker);
        }
        let Some(game) = self.game() else { return };
        // The copy the user wants to play, if several stores have it.
        let game = self.stock.entries.to_start(game, &self.config).clone();
        self.begin(game, false, worker);
    }

    /// The saves are being copied or put back, so the game has to wait. Says so.
    pub fn keeps_saves(&mut self, id: &str) -> bool {
        let busy = self.playing.as_deref() != Some(id) && self.saving.iter().any(|other| other == id);
        if busy {
            self.fail("The saves of this game are being copied. Try again in a moment");
        }
        busy
    }

    /// Every way to start a game ends here. With `anyway` it starts without a copy of its saves.
    pub fn begin(&mut self, game: Game, anyway: bool, worker: &Worker) {
        if self.keeps_saves(&game.id) {
            return;
        }
        self.launching = true;
        self.toast = None;
        self.cue = Some(Cue::Launch);
        // The way into a game starts at home.
        self.from_page = self.page_open;
        let (shown, selected) = self.current();
        if let Some(&index) =
            shown.get(selected).filter(|_| matches!(self.tab, Tab::Search | Tab::You) || self.picker.is_some())
        {
            (self.picker, self.page_open) = (None, false);
            self.bring(index);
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
            // Only this answer ends the way into a game, so it has to come.
            let started = catch(|| library::launch(&game, &config, anyway));
            let sorry = || Err(Refused::Failed("The game could not be started".into()));
            let session = started.unwrap_or_else(sorry).map(Box::new);
            Msg::Launched(game, session)
        });
    }

    /// The way into a game is over, because the game came to the screen, ended or never started.
    pub fn land(&mut self) {
        self.launching = false;
        if std::mem::take(&mut self.from_page) && self.tab == Tab::Library {
            self.open_page();
        }
    }

    pub fn cycle_shelf(&mut self) {
        let Some(game) = self.game() else { return };
        let next = match self.shelf(game) {
            Shelf::None => Shelf::Backlog,
            Shelf::Backlog => Shelf::Playing,
            Shelf::Playing => Shelf::Finished,
            Shelf::Finished => Shelf::None,
        };
        let id = game.id.clone();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
        self.config.put_on(&id, next, now);
        self.sort_grid();
        self.fill_you();
        self.cue = Some(Cue::Shelf);
        self.save();
    }

    pub fn open_url(&mut self, url: &str) {
        if self.asks_code() {
            return;
        }
        match library::open_url(url) {
            Ok(()) => {
                self.cue = Some(Cue::Choose);
                self.say("Opened in your browser");
            }
            Err(error) => self.fail(error),
        }
    }
}

/// The games worth showing first, and why. The rest of the places go to what was played last.
pub fn picks(games: &[Game], config: &Config) -> Vec<(usize, Option<&'static str>)> {
    let time = |game: &Game| u64::from(game.playtime.unwrap_or(0));
    let last = |game: &Game| game.last_played.unwrap_or(0);
    let on = |game: &Game, shelf| config.shelves.get(&game.id) == Some(&shelf);
    let mut picks: Vec<(usize, Option<&'static str>)> = vec![];
    let mut pick = |tag: Option<&'static str>, most: usize, rank: &dyn Fn(&Game) -> u64| {
        let mut found: Vec<_> = (0..games.len())
            .filter(|at| !picks.iter().any(|(picked, _)| picked == at) && rank(&games[*at]) > 0)
            .filter(|at| !config.library.hidden.contains(&games[*at].id))
            .collect();
        found.sort_by_key(|&at| std::cmp::Reverse(rank(&games[at])));
        let room = PICKS.saturating_sub(picks.len()).min(most);
        picks.extend(found.into_iter().take(room).map(|at| (at, tag)));
    };
    pick(Some("Last played"), 1, &last);
    // Only Steam tells whether a game was ever started.
    pick(Some("New"), 1, &|game| (game.source == Source::Steam && last(game) == 0 && time(game) == 0) as u64);
    pick(Some("Most played"), 1, &time);
    pick(Some("Favourite"), 2, &|game| if config.favourites.contains(&game.id) { 1 + last(game) } else { 0 });
    // Shelves have words of their own, and the rest is only there to fill the list.
    pick(None, 2, &|game| if on(game, Shelf::Playing) { 1 + last(game) } else { 0 });
    pick(None, 1, &|game| on(game, Shelf::Backlog) as u64);
    pick(None, PICKS, &last);
    pick(None, PICKS, &|_| 1);
    picks
}

/// Where a list's selection goes, or None if the action does not move it.
pub fn moved(at: usize, count: usize, action: Action) -> Option<usize> {
    let last = count.saturating_sub(1);
    match action {
        Action::Up => Some(at.saturating_sub(1)),
        Action::Down => Some((at + 1).min(last)),
        Action::PageStep(step) if step < 0 => Some(at.saturating_sub(PAGE)),
        Action::PageStep(_) => Some((at + PAGE).min(last)),
        Action::Pick(index) if index != at => Some(index.min(last)),
        _ => None,
    }
}

pub fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub fn home() -> PathBuf {
    data_dir().parent().map(PathBuf::from).unwrap_or_default()
}

/// "12 h played", from one hour on.
pub fn hours(game: &Game) -> Option<String> {
    game.playtime.filter(|time| *time >= 60).map(|time| format!("{} h played", time / 60))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Goes through the actions, waiting for folders to load after each one.
    pub fn go(app: &mut App, worker: &Worker, actions: &[Action]) {
        for &action in actions {
            app.act(action, worker);
            let start = Instant::now();
            while app.opening.is_some() && start.elapsed().as_secs() < 5 {
                worker.take(4).into_iter().for_each(|msg| app.receive(msg));
            }
        }
    }

    #[test]
    fn going_back_twice_quits() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Deals, deals: Some(Ok(vec![])), ..default() };
        go(&mut app, &worker, &[Action::Back, Action::Back]);
        assert!(!app.quit && app.toast.is_some());
        app.say("Something else");
        go(&mut app, &worker, &[Action::Back]);
        assert!(!app.quit);
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.quit);
    }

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
        app.bring(at);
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
        // A shortcut, `--play` and another onlauncher all come this way.
        app.wanted = Some("a".into());
        app.scan = Scan::Idle;
        app.start_wanted(&worker);
        waits(&mut app);
        app.begin(game("a", 0, 0), true, &worker);
        waits(&mut app);
        // The other one does not have to wait.
        app.wanted = Some("b".into());
        app.start_wanted(&worker);
        assert_eq!((app.launching, app.playing.as_deref()), (true, Some("b")));
    }

    #[test]
    fn holding_a_button_is_for_games() {
        let mut app = App { config: default(), ..default() };
        assert_eq!(app.held(pad::Place::Left), None);
        assert!(app.at_root());
        app.receive(Msg::Library(vec![game("a", 0, 0)]));
        assert_eq!(app.held(pad::Place::Left), Some(Action::PutOn));
        assert_eq!(app.held(pad::Place::SmallRight), Some(Action::Options));
        assert_eq!((app.held(pad::Place::Top), app.held(pad::Place::Bottom)), (None, None));
        app.zone = Zone::All;
        assert_eq!(app.held(pad::Place::Left), None);
        (app.tab, app.zone) = (Tab::Search, Zone::List);
        app.open_grid();
        assert_eq!(app.held(pad::Place::Top), Some(Action::Picker));
        app.menu = true;
        assert_eq!((app.held(pad::Place::Top), app.held(pad::Place::SmallLeft)), (None, Some(Action::Quick)));
        app.launching = true;
        assert_eq!(app.held(pad::Place::SmallLeft), None);
    }

    pub fn game(id: &str, playtime: u32, last_played: u64) -> Game {
        Game {
            id: id.into(),
            title: id.into(),
            source: Source::Steam,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: Some(playtime),
            last_played: Some(last_played),
            original: None,
        }
    }

    #[test]
    fn picks_are_different_games() {
        let games: Vec<_> = (0..9).map(|n| game(&n.to_string(), n * 60, (9 - n as u64) % 9)).collect();
        let mut config = Config::default();
        config.favourites.insert("8".into());
        config.shelves.insert("5".into(), Shelf::Backlog);
        let picks = picks(&games, &config);
        let tags: Vec<_> = picks.iter().map(|(_, tag)| *tag).collect();
        assert_eq!(tags, [Some("Last played"), Some("New"), Some("Most played"), None, None, None]);
        assert_eq!(picks[3].0, 5);
        let mut different: Vec<_> = picks.iter().map(|(at, _)| at).collect();
        different.sort();
        different.dedup();
        assert_eq!(different.len(), PICKS);
    }

    #[test]
    fn every_game_can_be_reached_and_the_place_is_kept() {
        let worker = Worker::default();
        let mut app = App { config: default(), ..default() };
        app.receive(Msg::Library((0..9).map(|n| game(&n.to_string(), 0, n)).collect()));
        go(&mut app, &worker, &[Action::Down; PICKS]);
        assert_eq!((app.selected, app.zone), (PICKS - 1, Zone::All));
        let before = app.game().map(|g| g.id.clone());
        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!((app.grid.shown.len(), app.tab, app.game().map(|g| g.id.clone())), (9, Tab::Search, before));
        go(&mut app, &worker, &[Action::Back]);
        assert_eq!((app.shown.len(), app.selected), (PICKS, PICKS - 1));
    }

    #[test]
    fn played_games_without_a_store_have_hours() {
        let mut app = App { config: default(), ..default() };
        let game = |id: &str, source| Game { source, playtime: None, last_played: None, ..game(id, 0, 0) };
        let part = history::Part { start: 1_800_000_000, seconds: 12 * 3600 + 60 };
        let session = |id: &str| history::PlaySession { id: id.into(), title: id.into(), parts: vec![part] };
        app.receive(Msg::History(History::of([session("rom")])));
        app.receive(Msg::Library(vec![game("other", Source::Local), game("rom", Source::Local)]));
        assert_eq!((app.shown[0], app.tag(&app.games[1]).as_deref()), (1, Some("Last played")));
        app.tags.clear();
        assert_eq!(app.tag(&app.games[1]).as_deref(), Some("12 h played"));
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

    #[test]
    fn an_open_page_never_changes_its_game() {
        let mut app = App { config: default(), ..default() };
        let games = |ids: std::ops::Range<u64>| Msg::Library(ids.map(|n| game(&n.to_string(), 0, n)).collect());
        app.receive(games(0..6));
        app.selected = app.shown.iter().position(|&at| app.games[at].id == "0").unwrap();
        app.open_page();
        // Newer games push it out of the picks.
        app.receive(games(0..20));
        assert_eq!((app.page_open, app.game().map(|g| g.id.as_str())), (true, Some("0")));
        app.viewing = true;
        app.receive(games(1..20));
        assert!(!app.page_open && !app.viewing);
    }

    #[test]
    fn games_are_looked_for_once_at_a_time() {
        let worker = Worker::default();
        let mut app = App { config: default(), scan: Scan::Running, ..default() };
        app.rescan(&worker);
        assert_eq!(app.scan, Scan::Again);
        // This answer does not know yet what was added.
        app.receive(Msg::Library(vec![]));
        assert_eq!((app.scan, app.loading), (Scan::Due, true));
        app.scan = Scan::Running;
        app.receive(Msg::Library(vec![]));
        assert_eq!((app.scan, app.loading), (Scan::Idle, false));
    }

    #[test]
    fn a_crash_ends_the_waiting() {
        let mut app = App { config: default(), scan: Scan::Running, ..default() };
        app.details.insert("0".into(), None);
        app.offers.insert("0".into(), None);
        app.receive(Msg::Crashed);
        assert!(!app.loading && app.scan == Scan::Idle && app.toast.is_some());
        assert!(matches!(app.details["0"], Some(Err(_))) && matches!(app.offers["0"], Some(Err(_))));
        assert!(matches!(app.deals, Some(Err(_))));
    }

    #[test]
    fn the_menu_changes_screens() {
        let worker = Worker::default();
        let mut app = App { deals: Some(Ok(vec![])), ..default() };
        go(&mut app, &worker, &[Action::Menu, Action::Down, Action::Down, Action::Down]);
        assert_eq!((app.tab, app.menu), (Tab::Add, true));
        go(&mut app, &worker, &[Action::Right]);
        assert!(!app.menu && app.tab == Tab::Add);
        // The buttons on the left come before the menu.
        go(&mut app, &worker, &[Action::Left]);
        assert!(!app.menu);
        go(&mut app, &worker, &[Action::Left, Action::Up]);
        assert_eq!(app.tab, Tab::Deals);
    }

    #[test]
    fn actions_have_the_right_sound() {
        let worker = Worker::default();
        let hear = |app: &mut App, steps: &[(Action, Option<Cue>)]| {
            for (step, (action, cue)) in steps.iter().enumerate() {
                app.act(*action, &worker);
                assert_eq!(app.cue.take(), *cue, "step {step}, {action:?}");
            }
        };
        // Deals that are there already, so nothing is looked up.
        let mut app = App { config: default(), deals: Some(Ok(vec![])), ..default() };
        app.receive(Msg::Library((0..9).map(|n| game(&n.to_string(), 0, n)).collect()));
        assert_eq!(app.cue, None);
        hear(
            &mut app,
            &[
                // The profile is above the list.
                (Action::Up, Some(Cue::Move)),
                (Action::Up, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Move)),
                (Action::Down, Some(Cue::Move)),
                (Action::Left, Some(Cue::Move)),
                (Action::Back, Some(Cue::Back)),
                (Action::Right, Some(Cue::Edge)),
                (Action::AllGames, Some(Cue::Open)),
                (Action::Right, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Move)),
                (Action::Search, Some(Cue::Open)),
                (Action::Right, Some(Cue::Move)),
                (Action::Accept, Some(Cue::Move)),
                (Action::Back, Some(Cue::Back)),
                (Action::Back, Some(Cue::Back)),
                (Action::Accept, Some(Cue::Open)),
                (Action::Right, Some(Cue::Move)),
                (Action::Trailer, Some(Cue::Error)),
                (Action::Back, Some(Cue::Back)),
            ],
        );
        // The menu, and the screens it leads to.
        hear(
            &mut app,
            &[
                (Action::Menu, Some(Cue::Move)),
                (Action::Menu, None),
                (Action::Up, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Tab)),
                (Action::Right, Some(Cue::Move)),
                (Action::Left, Some(Cue::Move)),
                (Action::Back, Some(Cue::Back)),
                (Action::TabStep(1), Some(Cue::Tab)),
                (Action::Open(Tab::Deals), None),
                (Action::Back, Some(Cue::Back)),
            ],
        );
        // Asking whether to quit is as far back as it goes. Friends are connected in the settings.
        hear(
            &mut app,
            &[
                (Action::Back, Some(Cue::Edge)),
                (Action::Connect, Some(Cue::Open)),
                (Action::Open(Tab::Library), Some(Cue::Tab)),
            ],
        );
        app.launching = true;
        app.receive(Msg::Launched(game("0", 0, 0), Err(Refused::Failed("no".into()))));
        assert_eq!(app.cue.take(), Some(Cue::Error));
        assert!(!app.launching);

        // While a game starts, all there is to do is to look away from it.
        app.launching = true;
        let selected = app.selected;
        hear(&mut app, &[(Action::Down, None), (Action::Accept, None), (Action::Back, Some(Cue::Back))]);
        assert!(!app.launching && app.selected == selected);

        // A game that was started from its page leads back there.
        app.open_page();
        // It runs already, so nothing is started here.
        app.playing = app.game().map(|game| game.id.clone());
        app.play(&worker);
        assert!(app.launching && !app.page_open);
        app.land();
        assert!(!app.launching && app.page_open);
        (app.page_open, app.playing, app.resume, app.cue) = (false, None, false, None);

        app.tab = Tab::Add;
        app.ask(Question::GameOrEmulator("cake".into()), 1);
        hear(
            &mut app,
            &[(Action::Accept, Some(Cue::Open)), (Action::Down, Some(Cue::Move)), (Action::Back, Some(Cue::Back))],
        );
        app.question = None;
        (app.tab, app.settings) = (Tab::Settings, default());
        hear(
            &mut app,
            &[(Action::Down, Some(Cue::Move)), (Action::Accept, Some(Cue::Move)), (Action::Back, Some(Cue::Back))],
        );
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

    #[test]
    fn deals_are_one_row_below_a_button() {
        let worker = Worker::default();
        let deal = Deal { title: "Cake".into(), steam_appid: Some(7), ..default() };
        let mut app = App { tab: Tab::Deals, config: default(), deals: Some(Ok(vec![deal; 9])), ..default() };
        let steps = [
            (Action::Left, (0, false, true), Some(Cue::Move)),
            (Action::Right, (0, false, false), Some(Cue::Move)),
            (Action::Right, (1, false, false), Some(Cue::Move)),
            (Action::Pick(8), (8, false, false), Some(Cue::Move)),
            (Action::Right, (8, false, false), Some(Cue::Edge)),
            (Action::Up, (8, true, false), Some(Cue::Move)),
            // The second button, and then nothing.
            (Action::Right, (8, true, false), Some(Cue::Move)),
            (Action::Right, (8, true, false), Some(Cue::Edge)),
            (Action::Back, (8, false, false), Some(Cue::Back)),
            (Action::Pick(3), (3, false, false), Some(Cue::Move)),
        ];
        for (action, place, cue) in steps {
            app.settle = 1.0;
            app.act(action, &worker);
            assert_eq!(((app.deal, app.deal_button, app.menu), app.cue.take()), (place, cue), "{action:?}");
        }
        // New art waits until the selection rests.
        assert_eq!(app.settle, 0.0);
        app.receive(Msg::Scores(7, (Some(90), None)));
        assert_eq!((app.sale()[3].metacritic, app.sale()[3].steam_positive), (Some(90), None));
        app.act(Action::Back, &worker);
        assert!(app.tab == Tab::Library);
    }
}
