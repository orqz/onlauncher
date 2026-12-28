//! The state of the app: what is on screen and what each button does.
mod action;
mod browse;
mod home;
mod launch;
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
    worker::{Beat, Msg, PANICKED, Worker, catch},
    writing::Writing,
    you::{self, You},
};
pub use action::{Action, Tab};
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
pub use browse::{Browse, Choice, Known};
pub use home::{PICKS, Zone, hours, picks};
pub use launch::Stop;
#[cfg(test)]
pub use more::tests as more_tests;
pub use more::{Found, LINKS, Piece, date};
use onlauncher_core::{
    history::{self, History},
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
    time::Instant,
};
pub use watch::{Stage, Trailer};
#[cfg(test)]
pub use yours::tests as yours_tests;
pub use yours::{Filter, SESSIONS, Spot};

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

/// A scan for games. Only one runs at a time, so that an older answer never replaces a newer one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scan {
    Idle,
    Running,
    /// Running, but something was added in the meantime.
    Again,
    /// Starts with the next frame.
    Due,
}

/// A folder that is being read in the background.
pub struct Opening {
    path: PathBuf,
    /// Entered from the list, not returned to.
    deeper: bool,
    pub since: Instant,
}

/// Rows skipped at once in a long list.
const PAGE: usize = 8;

#[derive(Resource)]
pub struct App {
    pub tab: Tab,
    /// Installed games, then those the user only owns.
    pub games: Vec<Game>,
    /// How many of `games` are installed.
    pub installed: usize,
    pub stores: Stores,
    /// Goes up when the country changes, so that late prices of another one can be told apart.
    pub countries: u64,
    pub stock: Stock,
    /// The history of games started from onlauncher, read again with the library.
    pub history: History,
    pub grid: Grid,
    pub you: You,
    /// The list on the home screen, as indices into `games`.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub zone: Zone,
    /// The part that was just pressed without a pointer, so that it still moves.
    pub tap: Option<Zone>,
    /// The menu on the left has the focus, whatever the screen.
    pub menu: bool,
    pub settings: Settings,
    /// The button to connect friends is visible.
    pub can_connect: bool,
    pub friends: Panel,
    pub quick: Quick,
    /// The game to start for a shortcut, by id or title.
    pub wanted: Option<String>,
    /// The options of the game in focus, while they are open.
    pub options: Option<Options>,
    /// Ids of games whose saves are being copied or restored, even after their options were closed.
    pub saving: Vec<String>,
    pub updates: updates::Updates,
    /// "What should I play?", on top of the current screen.
    pub picker: Option<Picker>,
    /// The year in review, on top of You.
    pub review: Option<Review>,
    /// The list on top of everything else.
    pub choices: Option<Choices>,
    /// The last deleted collection, while it can be restored.
    pub removed: Option<Removed>,
    /// The text field on top of everything else.
    pub writing: Option<Writing>,
    /// The layout of the on-screen keyboard.
    pub layout: Layout,
    /// Game id to the reason why it was picked.
    pub tags: HashMap<String, &'static str>,
    pub page_open: bool,
    /// The focus on the game page: the strip, and the item in it.
    pub strip: Strip,
    pub focus: usize,
    pub page: Page,
    /// A screenshot fills the screen.
    pub viewing: bool,
    /// A trailer fills the screen.
    pub trailer: Option<Trailer>,
    pub loading: bool,
    pub scan: Scan,
    pub config: Config,
    pub saver: crate::saving::Saver,
    pub details: HashMap<String, Option<Result<Details, String>>>,
    /// Sharper pictures than the ones on disk, by game id.
    pub sharp: HashMap<String, SharpArt>,
    pub offers: HashMap<String, Option<Result<Vec<Deal>, String>>>,
    /// None while it is loading.
    pub beat: HashMap<String, Option<Beat>>,
    pub needs: HashMap<String, Vec<Requirement>>,
    pub shop: prices::Shop,
    pub market: market::Market,
    pub deals: Option<Result<Vec<Deal>, String>>,
    pub deal: usize,
    /// The button that opens the store has the focus, not the row of deals.
    pub deal_button: bool,
    /// A deal was opened without a pointer, so that it still moves.
    pub deal_tap: bool,
    /// Steam ids of deals whose scores were looked up.
    pub scored: HashSet<u32>,
    /// The folder shown in Add games. None is the list of starting places.
    pub folder: Option<PathBuf>,
    /// Previous folders for going back, oldest first.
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
    /// Why the game that is starting is not there yet.
    pub waits: Option<String>,
    /// Its store has a window to show, and whether the user wants to see it.
    pub store: bool,
    pub shows_store: bool,
    /// Whether that game can be stopped, and whether the user wants it.
    pub stop: Option<Stop>,
    pub stops: bool,
    /// It takes so long that the desktop is offered, and whether the user wants it.
    pub desktop: bool,
    pub shows_desktop: bool,
    /// The app closes at the end of the frame.
    pub quit: bool,
    /// Progress of a held direction or the wheel to the next item, from -1 to 1. Add it to the selection for a
    /// continuous position.
    pub lean: Vec2,
    /// The sound for the last event, until it is played.
    pub cue: Option<Cue>,
    /// Id of the game that is starting or running.
    pub playing: Option<String>,
    /// A game that just started. Taken by `aside`, which follows it.
    pub started: Option<(Game, Box<Session>)>,
    /// The start screen of that game is visible. The game goes on without it.
    pub launching: bool,
    /// It was started from its page, which opens again afterwards.
    pub from_page: bool,
    /// Play was pressed on the game that is already running.
    pub resume: bool,
    pub gamepad: bool,
    /// A page on top of everything, such as the one with all keys.
    pub sheet: Option<crate::sheet::Sheet>,
    /// The screensaver is on.
    pub asleep: bool,
    /// The last used controller, and its button labels.
    pub pad: Option<Entity>,
    pub brand: Brand,
    /// Seconds that each button is held, by `Place`.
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
            waits: None,
            store: false,
            shows_store: false,
            stop: None,
            stops: false,
            desktop: false,
            shows_desktop: false,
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
    /// Whether the selection has rested for a moment. While it runs through a list, the texts for it are not built.
    pub fn settled(&self) -> bool {
        self.settle > 0.07
    }

    pub fn game(&self) -> Option<&Game> {
        let (shown, selected) = self.current();
        shown.get(selected).map(|&i| &self.games[i])
    }

    /// The games of this screen, as indices into `games`, and the selected one.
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

    /// The real cover of a game, not a generated one.
    pub fn found_cover(&self, game: &Game) -> Option<PathBuf> {
        if self.own_art(game).is_some_and(|art| art.cover.is_some()) {
            return game.cover.clone();
        }
        let sharp = self.sharp.get(&game.id).and_then(|sharp| sharp.cover.clone());
        sharp.or_else(|| game.cover.clone()).or_else(|| self.detail(game)?.cover.clone())
    }

    /// For small places next to the title.
    pub fn tile(&self, game: &Game) -> Option<PathBuf> {
        self.found_cover(game).or_else(|| Some(self.stock.drawn.get(&game.id)?.tile.clone()))
    }

    /// The cover, or else the generated one.
    pub fn cover(&self, game: &Game) -> Option<PathBuf> {
        self.found_cover(game).or_else(|| Some(self.stock.drawn.get(&game.id)?.cover.clone()))
    }

    pub fn hero(&self, game: &Game) -> Option<PathBuf> {
        if self.own_art(game).is_some_and(|art| art.hero.is_some()) {
            return game.hero.clone();
        }
        let sharp = self.sharp.get(&game.id).and_then(|sharp| sharp.hero.clone());
        let found = sharp.or_else(|| game.hero.clone()).or_else(|| self.detail(game)?.hero.clone());
        found.or_else(|| Some(self.stock.drawn.get(&game.id)?.hero.clone()))
    }

    /// Large art of a game on sale. None until it is loaded.
    pub fn deal_art(&self, deal: &Deal) -> Option<&SharpArt> {
        self.sharp.get(&meta::app_key(deal.steam_appid?))
    }

    /// The background art. Behind the grid it is blurred, so a cover is enough.
    pub fn scene(&self, game: &Game) -> Option<PathBuf> {
        let blurred = self.picker.is_none() && self.tab == Tab::Search && !self.page_open && !self.grid.is_row();
        self.hero(game).or_else(|| self.cover(game).filter(|_| blurred))
    }

    pub fn shelf(&self, game: &Game) -> Shelf {
        self.config.shelves.get(&game.id).copied().unwrap_or_default()
    }

    /// How much the background is dimmed behind the current screen.
    pub fn dim(&self) -> f32 {
        match self.tab {
            _ if self.picker.is_some() || self.review.is_some() => 0.0,
            // The grid needs a calm background, while a row of games shows their art. The other screens blur it
            // themselves.
            Tab::Search if !self.page_open && !self.grid.is_row() => 0.7,
            // At night the art is the main source of light.
            _ if self.config.comfort.dim_at_night && is_night(crate::clock::hour()) => 0.4,
            _ => 0.0,
        }
    }

    /// The game shown on the left of the home screen and on the page.
    pub fn front_game(&self) -> Option<&Game> {
        if self.page_open || self.options.is_some() { self.game() } else { self.home_game() }
    }

    /// Whether a game is in focus that buttons can act on.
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

    /// Whether going back from here would quit.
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

    /// Whether something covers the whole screen, which then has to keep still.
    pub fn covered(&self) -> bool {
        self.writing.is_some() || self.quick.open || self.sheet.is_some() || self.asleep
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

    /// Like `say`, but stays until the next message.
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
        // Tests must never write to the user's settings.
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
            Msg::Found(found, round) => self.receive_found(*found, round),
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
                // Its card comes before the offers, and the focus stays on the current one.
                let new = self.game().is_some_and(|game| game.id == id && self.beat(game).is_none());
                self.focus += (new && self.strip == Strip::Offers) as usize;
                self.beat.insert(id, Some(beat));
            }
            Msg::Needs(id, needs) => {
                self.needs.insert(id, needs);
            }
            Msg::Achievements(id, answer) => self.receive_achievements(id, answer),
            Msg::Pictures(pictures) => self.page.yours.receive_pictures(pictures),
            Msg::Alike(id, found) => return self.offer_alike(&id, found),
            Msg::Same(id, done) => return self.receive_same(&id, done),
            Msg::More(id, found) => self.receive_more(id, found),
            Msg::Own(id, shots, count) => self.receive_own(id, shots, count),
            Msg::Updates(waiting) => self.updates.waiting = waiting,
            Msg::Options(id, news) => self.receive_options(&id, news),
            Msg::Priced(msg, number) => {
                if number == self.countries {
                    self.receive(*msg);
                }
                return;
            }
            Msg::Deals(result) => {
                self.deals = Some(result);
                (self.deal, self.deal_button, self.settle) = (0, false, 0.0);
                self.receive_deals();
            }
            Msg::Scores(appid, (metacritic, positive)) => {
                let deals = self.deals.iter_mut().flatten().flatten().chain(self.market.on_screen());
                for deal in deals.filter(|deal| deal.steam_appid == Some(appid)) {
                    deal.metacritic = deal.metacritic.or(metacritic);
                    deal.steam_positive = deal.steam_positive.or(positive);
                }
            }
            Msg::Peek(path, round, look) => self.browse.receive(path, round, look),
            Msg::Folder(path, entries) => self.show_folder(path, entries),
            Msg::Settings(news) => self.receive_settings(news),
            Msg::Quick(news) => return self.receive_quick(news),
            Msg::Shop(news) => self.receive_shop(news),
            Msg::Market(news) => return self.receive_market(news),
            Msg::Layout(layout) => self.layout = layout,
            Msg::Crashed => return self.crashed(),
            Msg::Saved(saved) => return self.receive_saved(saved),
            Msg::Launched(game, Err(refused)) => {
                if self.playing.as_ref().is_some_and(|id| *id != game.id) {
                    // Another game was started since, which matters more.
                    return;
                }
                self.playing = None;
                self.close_start_screen();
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

    /// Clears every loading state, as it is unknown whose answer is missing. Late answers are still accepted.
    fn crashed(&mut self) {
        self.loading = false;
        self.scan = if self.scan == Scan::Again { Scan::Due } else { Scan::Idle };
        self.opening = None;
        self.details.values_mut().filter(|d| d.is_none()).for_each(|d| *d = Some(Err(PANICKED.into())));
        self.offers.values_mut().filter(|o| o.is_none()).for_each(|o| *o = Some(Err(PANICKED.into())));
        self.deals.get_or_insert_with(|| Err(PANICKED.into()));
        self.market.give_up(PANICKED);
        self.page.yours.give_up();
        self.page.more.give_up();
        self.fail(PANICKED);
    }

    /// Looks up the selected game once the selection has rested on it.
    pub fn fetch(&mut self, worker: &Worker) {
        if self.scan == Scan::Due && self.playing.is_none() {
            self.rescan(worker);
        }
        self.look_around(worker);
        self.fetch_options(worker);
        self.look_for_updates(worker);
        self.look_up_new(worker);
        if self.settle < 0.25 {
            return;
        }
        // The grid of covers has no room for scores.
        if self.tab == Tab::Deals && (!self.market.covers() || self.shop.sheet.is_some()) {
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
                let offers = meta::deals::offers(&game, &config);
                Msg::Priced(Msg::Offers(game.id, offers).into(), number)
            });
        }
        if self.page_open && !self.beat.contains_key(&game.id) {
            self.beat.insert(game.id.clone(), None);
            let (game, config) = (game.clone(), self.config.clone());
            worker.run(move || {
                // Without times the link still works, so errors need no message.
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

    /// Steam's own list of deals has no scores.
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

    fn load_deals(&mut self, worker: &Worker) {
        self.deals = None;
        let (config, number) = (self.config.clone(), self.countries);
        worker.run(move || {
            let deals = meta::deals::feed(&meta::price_country(&config)).map(|(deals, _)| deals);
            Msg::Priced(Msg::Deals(deals).into(), number)
        });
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

/// The new selection in a list, or None if the action does not move it.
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

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing;

    /// Runs the actions, waiting for folders to load after each one.
    pub fn go(app: &mut App, worker: &Worker, actions: &[Action]) {
        for &action in actions {
            app.act(action, worker);
            let start = Instant::now();
            while app.opening.is_some() && start.elapsed().as_secs() < 5 {
                worker.take(4).into_iter().for_each(|msg| app.receive(msg));
            }
        }
    }

    pub fn game(id: &str, playtime: u32, last_played: u64) -> Game {
        Game { playtime: Some(playtime), last_played: Some(last_played), ..testing::game(id, id, Source::Steam) }
    }

    #[test]
    fn games_are_looked_for_once_at_a_time() {
        let worker = Worker::default();
        let mut app = App { config: default(), scan: Scan::Running, ..default() };
        app.rescan(&worker);
        assert_eq!(app.scan, Scan::Again);
        // This answer is from before the game was added.
        app.receive(Msg::Library(vec![]));
        assert_eq!((app.scan, app.loading), (Scan::Due, true));
        app.scan = Scan::Running;
        app.receive(Msg::Library(vec![]));
        assert_eq!((app.scan, app.loading), (Scan::Idle, false));
    }

    #[test]
    fn a_crash_stops_the_loading_state() {
        let mut app = App { config: default(), scan: Scan::Running, ..default() };
        app.details.insert("0".into(), None);
        app.offers.insert("0".into(), None);
        app.receive(Msg::Crashed);
        assert!(!app.loading && app.scan == Scan::Idle && app.toast.is_some());
        assert!(matches!(app.details["0"], Some(Err(_))) && matches!(app.offers["0"], Some(Err(_))));
        assert!(matches!(app.deals, Some(Err(_))));
    }
}
