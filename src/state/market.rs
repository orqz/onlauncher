//! The state of Deals: its rows, free games, the wishlist, the search in all stores and the filters.
use super::{Action, App, Tab};
use crate::{
    sound::Cue,
    worker::{Msg, Worker},
    writing::Blank,
};
use onlauncher_core::{
    Deal, Source,
    history::now,
    meta::{
        self,
        deals::{self, Context, Filter, Found, Gift, History, Item, Mine, Money, Order, Shelf, Taste, Topic, Wish},
    },
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    time::Duration,
};

mod filters;
mod rows;
mod store;

pub use filters::{Line, Look};
use rows::Shown;
pub use rows::{Kind, Label, Word, gift_button, price_words};
pub use store::{List, Reach};

pub enum News {
    /// The input for the rows, and add-ons for the user's games.
    Learned(Taste, HashMap<u32, History>, Vec<Deal>, Vec<(Deal, u64)>),
    Gifts(Result<Vec<Gift>, String>),
    /// Prices of the games on the wishlist, and their history.
    Wished(HashMap<u32, Item>, HashMap<u32, History>, Option<String>),
    /// The first value is the number of the search.
    Found(u64, Result<Vec<Found>, String>),
    FromSteam(Result<Vec<Wish>, String>),
    /// The next games of the list with this number.
    Page(u64, Box<deals::Pages>, Result<Vec<Item>, String>),
    /// Wide pictures of games on sale, by Steam id.
    Pictures(Vec<(u32, Option<PathBuf>)>),
}

/// The focus.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    /// On the games.
    #[default]
    Games,
    /// On the names of the rows.
    Bar,
    Search,
    /// The filters, or importing the wishlist from Steam.
    Filter,
    Panel,
}

/// A part that was clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Word(usize),
    Search,
    Filter,
    /// A line in the filter panel.
    Line(usize),
    /// A step in a line.
    Step(usize, i32),
    /// The button next to the main one.
    Second,
    /// The button below the last game.
    More,
}

pub struct Search {
    pub term: String,
    number: u64,
    pub found: Option<Result<Vec<Found>, String>>,
}

#[derive(Default)]
pub struct Market {
    shown: Option<Shown>,
    pub words: Vec<Word>,
    /// The open row.
    pub row: usize,
    pub part: Part,
    /// The second button of the deal has the focus.
    pub second: bool,
    pub search: Option<Search>,
    /// The typed text, until the search starts.
    wanted: Option<String>,
    /// A profile to import the wishlist from.
    profile: Option<String>,
    fetching: bool,
    pub searches: u64,
    pub filter: Filter,
    /// Lists that continue in the store, the newest last.
    store: Vec<List>,
    turns: u64,
    /// A request to the store is running.
    asking: bool,
    /// The filter panel is open, with this line in focus.
    pub panel: Option<usize>,
    /// Covers per row. Set by the drawing.
    pub columns: usize,
    gifts: Option<Result<Vec<Gift>, String>>,
    context: Context,
    weekends: Vec<(Deal, u64)>,
    items: HashMap<u32, Item>,
    histories: HashMap<u32, History>,
    pub trouble: Option<String>,
    /// The games on the wishlist whose prices were requested.
    asked: Option<Vec<u32>>,
    learning: bool,
    /// Wide pictures by Steam id, or None for those that were requested and not found. And whether a request is
    /// running.
    pictured: HashMap<u32, Option<PathBuf>>,
    picturing: bool,
    gifting: bool,
    /// The last removed wish, and the seconds left to restore it.
    removed: Option<((usize, Wish), f32)>,
}

const DAY: u64 = 24 * 60 * 60;
/// Seconds to undo.
const UNDO: f32 = 5.0;

/// Why there is no game to show.
enum Nothing {
    Offline(String),
    /// No store sells it.
    Unknown,
    Filtered,
    /// The store has more, but nothing on the first pages fits the filters.
    SoFar,
    Wishes,
    Free,
    Deals,
}

/// What the user can do about it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WayOut {
    Again,
    Further,
    Clear,
    Search,
}

impl WayOut {
    pub fn word(self) -> &'static str {
        match self {
            WayOut::Again => "Try again",
            WayOut::Further => "Look further",
            WayOut::Clear => "Clear filters",
            WayOut::Search => "Search",
        }
    }
}

/// Everything that a press can change here, to choose its sound.
pub type Spot = (Part, usize, Option<usize>, bool, bool, Filter);

impl Market {
    pub fn kind(&self) -> Kind {
        self.words.get(self.row).map_or(Kind::Deals, |word| word.kind)
    }
    /// A grid of covers, instead of one large deal.
    pub fn covers(&self) -> bool {
        self.search.is_some() || self.panel.is_some() || matches!(self.kind(), Kind::Wishes | Kind::Store)
    }

    pub fn wishes_open(&self) -> bool {
        self.search.is_none() && self.panel.is_none() && self.kind() == Kind::Wishes
    }

    pub fn spot(&self) -> Spot {
        (self.part, self.row, self.panel, self.second, self.search.is_some(), self.filter.clone())
    }

    /// Forgets all prices, when the country changes.
    pub fn forget(&mut self) {
        *self = Self {
            filter: Filter { most: None, ..self.filter.clone() },
            searches: self.searches + 1,
            turns: self.turns,
            ..Self::default()
        };
    }

    /// The games on screen, and those in the lists behind them.
    pub fn on_screen(&mut self) -> impl Iterator<Item = &mut Deal> {
        let lists = self.store.iter_mut().flat_map(|list| &mut list.games).map(|(deal, _)| deal);
        self.shown.iter_mut().flat_map(|shown| &mut shown.deals).chain(lists)
    }

    /// Lists get replaced, while the pictures of their games stay.
    fn reattach_pictures(&mut self) {
        for deal in self.shown.iter_mut().flat_map(|shown| &mut shown.deals).filter(|deal| deal.image.is_none()) {
            deal.image = deal.steam_appid.and_then(|id| self.pictured.get(&id)?.clone());
        }
    }

    /// Searches all stores for this with the next frame.
    pub fn look_for(&mut self, term: String) {
        self.wanted = Some(term);
    }
}

impl App {
    /// The deals on screen, once they are loaded.
    pub fn sale(&self) -> &[Deal] {
        match (&self.market.shown, &self.deals) {
            (Some(shown), _) => &shown.deals,
            (None, Some(Ok(deals))) => deals,
            _ => &[],
        }
    }

    pub fn deal_label(&self, at: usize) -> Label {
        self.market.shown.as_ref().and_then(|shown| shown.labels.get(at).cloned()).unwrap_or_default()
    }

    pub fn gift(&self, at: usize) -> Option<&Gift> {
        let at = self.market.shown.as_ref()?.labels.get(at)?.gift?;
        self.market.gifts.as_ref()?.as_ref().ok()?.get(at)
    }

    /// The user's currency.
    pub fn currency(&self) -> &str {
        let feed = self.deals.iter().flatten().flatten().find(|deal| !deal.us_only);
        feed.map_or("EUR", |deal| &deal.currency)
    }
    /// The current sum of the wishlist, and the sum at the lowest prices onlauncher has seen.
    pub fn totals(&self) -> Option<deals::Totals> {
        let wishes = self.shop.wishes.as_ref().filter(|wishes| wishes.list.len() > 2)?;
        wishes.totals(&self.market.items, &self.market.histories)
    }

    /// Still loading.
    pub fn market_waits(&self) -> bool {
        match (&self.market.search, self.market.kind()) {
            (Some(search), _) => search.found.is_none(),
            (None, Kind::Free) => self.market.gifts.is_none(),
            (None, Kind::Wishes) => self.shop.wishes.is_none(),
            (None, Kind::Deals) => self.sale().is_empty() && (self.deals.is_none() || self.market.list_waits()),
            (None, Kind::Store) => self.market.list_waits(),
        }
    }

    fn nothing(&self) -> Nothing {
        let market = &self.market;
        let filtered = market.filter.count() > 0;
        match (&market.search, market.kind()) {
            (Some(Search { found: Some(Err(reason)), .. }), _) => Nothing::Offline(reason.clone()),
            (Some(Search { found: Some(Ok(found)), .. }), _) if found.is_empty() || !filtered => Nothing::Unknown,
            (Some(_), _) => Nothing::Filtered,
            (None, Kind::Wishes) => Nothing::Wishes,
            (None, Kind::Free) => match &market.gifts {
                Some(Err(reason)) => Nothing::Offline(reason.clone()),
                _ => Nothing::Free,
            },
            (None, kind) => match (&self.deals, market.list().map(|list| &list.reach)) {
                (_, Some(Reach::Failed(reason))) => Nothing::Offline(reason.clone()),
                (_, Some(Reach::Fruitless)) => Nothing::SoFar,
                (Some(Err(reason)), _) if kind == Kind::Deals && !filtered => Nothing::Offline(reason.clone()),
                _ if filtered => Nothing::Filtered,
                _ => Nothing::Deals,
            },
        }
    }

    /// A heading and a sentence for when there is nothing to show.
    pub fn market_words(&self) -> (&'static str, String) {
        match self.nothing() {
            Nothing::Offline(reason) => ("Can't reach the stores", reason),
            Nothing::Unknown => ("Nothing found", "Look for a part of the name, or in another spelling.".into()),
            Nothing::Filtered => ("No game fits", "Other filters may bring something back.".into()),
            Nothing::SoFar => ("No game fits so far", "The store has more to look through.".into()),
            Nothing::Wishes => ("Wish for something", "Search for a game, or bring your wishlist from Steam.".into()),
            Nothing::Free => ("Nothing free right now", "Epic has something new every Thursday.".into()),
            Nothing::Deals => ("No deals right now", "New ones turn up every day.".into()),
        }
    }

    /// The action of the button below them.
    pub fn market_way_out(&self) -> Option<WayOut> {
        match self.nothing() {
            Nothing::Offline(_) => Some(WayOut::Again),
            Nothing::Filtered => Some(WayOut::Clear),
            Nothing::SoFar => Some(WayOut::Further),
            Nothing::Wishes | Nothing::Unknown => Some(WayOut::Search),
            Nothing::Free | Nothing::Deals => None,
        }
    }

    /// There are new deals, so everything about them is requested again.
    pub(super) fn receive_deals(&mut self) {
        self.market.learning = false;
        self.sort_market(true);
    }

    pub fn receive_market(&mut self, news: News) {
        match news {
            News::Learned(taste, histories, extras, weekends) => {
                let market = &mut self.market;
                (market.context.taste, market.context.histories, market.weekends) = (taste, histories, weekends);
                if let Some(Ok(feed)) = &mut self.deals {
                    let start = feed.len();
                    feed.extend(extras);
                    market.context.extras = (start..feed.len()).collect();
                }
                self.sort_market(false);
            }
            News::Gifts(gifts) => {
                self.market.gifts = Some(gifts);
                self.sort_market(false);
            }
            News::Wished(items, histories, trouble) => {
                (self.market.items, self.market.histories, self.market.trouble) = (items, histories, trouble);
                self.sort_market(false);
            }
            News::Found(number, found) => {
                let line = self.market.line();
                let Some(search) = self.market.search.as_mut().filter(|search| search.number == number) else { return };
                search.found = Some(found);
                // The filters may have a line for the stores now, which moves the selected one.
                if self.market.panel.is_some() {
                    self.market.panel = self.market.lines().iter().position(|other| *other == line);
                }
                self.sort_market(true);
            }
            News::Page(number, pages, answer) => self.receive_page(number, *pages, answer),
            News::Pictures(found) => {
                self.market.picturing = false;
                self.market.pictured.extend(found);
                self.market.reattach_pictures();
                self.touch();
            }
            News::FromSteam(found) => {
                self.market.fetching = false;
                match found {
                    Ok(found) => {
                        let Some(wishes) = &mut self.shop.wishes else { return };
                        let new = found.iter().filter(|wish| wishes.add(&wish.title, wish.steam_appid)).count();
                        self.say(match new {
                            0 => "Everything on it is here already".to_owned(),
                            1 => "Added one game from Steam".into(),
                            _ => format!("Added {new} games from Steam"),
                        });
                        self.keep_wishes();
                        self.sort_market(false);
                    }
                    Err(reason) => self.fail(reason),
                }
            }
        }
    }

    /// Requests what is missing on the screen, once.
    pub fn update_market(&mut self, dt: f32, worker: &Worker) {
        if let Some((_, left)) = &mut self.market.removed {
            *left -= dt;
            if *left <= 0.0 {
                self.market.removed = None;
            }
        }
        if let Some(term) = self.market.wanted.take() {
            self.market.searches += 1;
            let number = self.market.searches;
            self.market.search = Some(Search { term: term.clone(), number, found: None });
            (self.market.part, self.market.panel) = (Part::Games, None);
            self.sort_market(true);
            let country = meta::price_country(&self.config);
            worker.run(move || Msg::Market(News::Found(number, deals::search(&term, &country))));
        }
        if let Some(profile) = self.market.profile.take() {
            self.market.fetching = true;
            let config = self.config.clone();
            worker.run(move || Msg::Market(News::FromSteam(deals::from_steam(&profile, &config))));
        }
        if self.tab != Tab::Deals || cfg!(test) {
            return;
        }
        self.update_store(dt, worker);
        self.fetch_deal_pictures(worker);
        let country = meta::price_country(&self.config);
        if !std::mem::replace(&mut self.market.gifting, true) {
            let country = country.clone();
            worker.run(move || Msg::Market(News::Gifts(deals::gifts(&country).map(|(gifts, _)| gifts))));
        }
        if let Some(Ok(feed)) = self.deals.as_ref().filter(|_| !self.market.learning) {
            self.market.learning = true;
            let ids: Vec<u32> = feed.iter().filter_map(|deal| deal.steam_appid).collect();
            let games: Vec<_> = self.games.iter().filter(|game| game.source != Source::Emulated).cloned().collect();
            let (country, currency) = (country.clone(), self.currency().to_owned());
            worker.run(move || {
                let taste = deals::taste(&games, &country);
                let extras = deals::more_for(&games, &Mine::games(&games), &country);
                let items = deals::ask(&ids, &country, Duration::from_secs(3600)).items;
                let weekends = deals::weekends(&items, now());
                let weekends =
                    weekends.into_iter().filter_map(|(id, ends)| Some((items.get(&id)?.deal()?, ends))).collect();
                Msg::Market(News::Learned(taste, deals::histories(&currency), extras, weekends))
            });
        }
        if let Some(wishes) = &self.shop.wishes {
            let ids = wishes.steam_ids();
            let new = self.market.asked.as_ref().is_none_or(|asked| ids.iter().any(|id| !asked.contains(id)));
            if new {
                self.market.asked = Some(ids.clone());
                let currency = self.currency().to_owned();
                worker.run(move || {
                    let answer = deals::ask(&ids, &country, Duration::from_secs(3600));
                    Msg::Market(News::Wished(answer.items, deals::histories(&currency), answer.problem))
                });
            }
        }
    }

    /// There are far more deals than anybody looks at, so only those near the selection get their picture.
    fn fetch_deal_pictures(&mut self, worker: &Worker) {
        const AHEAD: usize = 10;
        if self.market.picturing {
            return;
        }
        let covers = self.market.covers();
        // In the grid only for games without a cover.
        let without = |deal: &&Deal| !covers || self.deal_art(deal).is_some_and(|art| art.cover.is_none());
        let (before, ahead) = if covers { (2 * self.market.columns, 4 * self.market.columns) } else { (3, AHEAD) };
        let near = self.sale().iter().skip(self.deal.saturating_sub(before)).take(before + ahead);
        let ids: Vec<u32> =
            near.filter(|deal| deal.image.is_none()).filter(without).filter_map(|deal| deal.steam_appid).collect();
        let new: Vec<u32> = ids.into_iter().filter(|id| self.market.pictured.insert(*id, None).is_none()).collect();
        if !new.is_empty() {
            self.market.picturing = true;
            worker.run(move || Msg::Market(News::Pictures(deals::pictures(&new))));
        }
    }

    fn open_row(&mut self, row: usize) {
        let row = row.min(self.market.words.len().saturating_sub(1));
        if row != self.market.row || self.market.search.is_some() {
            (self.market.row, self.market.search) = (row, None);
            (self.deal_button, self.market.second) = (false, false);
            self.sort_market(true);
        }
    }

    fn ask_search(&mut self) {
        let text = self.market.search.as_ref().map(|search| search.term.clone()).unwrap_or_default();
        let blank = Blank { text, longest: 60, ..Blank::new("Search in all stores") };
        self.write_text(blank, |app, text| {
            if !text.is_empty() {
                app.market.look_for(text);
            }
        });
    }

    /// While the panel is open, it uses the buttons that change the screen elsewhere.
    pub fn market_holds_tabs(&self) -> bool {
        self.tab == Tab::Deals && !self.menu && self.market.panel.is_some() && self.shop.sheet.is_none()
    }

    pub fn act_deals(&mut self, action: Action, worker: &Worker) {
        let before = self.deal;
        let count = self.sale().len();
        match action {
            Action::View if self.market.wishes_open() => {}
            Action::View => return self.press_panel(),
            Action::Market(press) => self.press_market(press, worker),
            _ if self.market.part == Part::Panel => self.act_panel(action, worker),
            Action::PageStep(step) if self.market.search.is_none() && self.market.panel.is_none() => {
                let last = self.market.words.len().saturating_sub(1);
                self.open_row(self.market.row.saturating_add_signed(step as isize).min(last));
                return;
            }
            _ if self.market.part != Part::Games => self.act_bar(action),
            _ if count == 0 => self.act_nothing(action, worker),
            _ if self.market.covers() => self.act_covers(action, worker),
            _ => self.act_strip(action, worker),
        }
        if self.deal != before {
            self.settle = 0.0;
        }
    }

    fn press_market(&mut self, press: Press, worker: &Worker) {
        match press {
            Press::Word(row) => {
                (self.market.part, self.market.panel) = (Part::Games, None);
                self.open_row(row);
            }
            Press::Search => self.ask_search(),
            Press::Filter => self.press_panel(),
            Press::Line(line) => {
                (self.market.panel, self.market.part) = (Some(line), Part::Panel);
                self.act_panel(Action::Accept, worker);
            }
            Press::Step(line, way) => {
                (self.market.panel, self.market.part) = (Some(line), Part::Panel);
                self.act_panel(if way > 0 { Action::Right } else { Action::Left }, worker);
            }
            Press::More => self.go_on(),
            Press::Second => {
                (self.deal_button, self.market.second) = (true, true);
                self.act_second();
            }
        }
    }

    fn act_bar(&mut self, action: Action) {
        let last = self.market.words.len().saturating_sub(1);
        let market = &mut self.market;
        match (action, market.part) {
            (Action::Back | Action::Down, _) | (Action::Accept, Part::Bar) => market.part = Part::Games,
            (Action::Left, Part::Bar) if market.row == 0 => self.menu = true,
            (Action::Left, Part::Bar) => self.open_row(self.market.row - 1),
            (Action::Right, Part::Bar) if market.row == last => market.part = Part::Search,
            (Action::Right, Part::Bar) => self.open_row(self.market.row + 1),
            (Action::Left, Part::Search) => market.part = Part::Bar,
            (Action::Right, Part::Search) => market.part = Part::Filter,
            (Action::Left, Part::Filter) => market.part = Part::Search,
            (Action::Accept, Part::Search) => self.ask_search(),
            (Action::Accept, Part::Filter) => self.press_panel(),
            _ => {}
        }
    }

    /// Remembers games that friends play.
    pub fn friends_play(&mut self, ids: impl Iterator<Item = u32>) {
        let friends = &mut self.market.context.friends;
        let before = friends.len();
        friends.extend(ids);
        if friends.len() != before && !self.market.words.is_empty() {
            self.sort_market(false);
        }
    }

    /// There is nothing to choose from, only a button.
    fn act_nothing(&mut self, action: Action, worker: &Worker) {
        match action {
            Action::Back if self.market.search.is_some() => self.close_search_in_stores(),
            Action::Back => self.tab = Tab::Library,
            Action::Left if self.market.panel.is_some() => self.market.part = Part::Panel,
            Action::Left => self.menu = true,
            Action::Up if !self.market.words.is_empty() => self.market.part = Part::Bar,
            Action::Accept => match self.market_way_out() {
                Some(WayOut::Again) => {
                    self.cue = Some(Cue::Choose);
                    if let Some(search) = &self.market.search {
                        self.market.wanted = Some(search.term.clone());
                    } else if self.market.kind() == Kind::Free {
                        (self.market.gifting, self.market.gifts) = (false, None);
                    } else {
                        self.go_on();
                        if matches!(self.deals, Some(Err(_))) {
                            self.load_deals(worker);
                        }
                    }
                }
                Some(WayOut::Further) => self.go_on(),
                Some(WayOut::Clear) => {
                    self.market.filter = Filter::default();
                    self.cue = Some(Cue::Choose);
                    self.sort_market(true);
                }
                Some(WayOut::Search) => self.ask_search(),
                None => {}
            },
            _ => {}
        }
    }

    fn close_search_in_stores(&mut self) {
        self.market.search = None;
        self.market.searches += 1;
        self.sort_market(true);
    }

    fn act_covers(&mut self, action: Action, worker: &Worker) {
        let (columns, last, at) = (self.market.columns.max(1), self.sale().len() - 1, self.deal);
        match action {
            Action::Back if self.market.panel.is_some() => self.press_panel(),
            Action::Back if self.market.search.is_some() => self.close_search_in_stores(),
            Action::Back => self.tab = Tab::Library,
            Action::TabStep(way) if way < 0 => self.market.part = Part::Panel,
            Action::Left if at % columns == 0 && self.market.panel.is_some() => self.market.part = Part::Panel,
            Action::Left if at % columns == 0 => self.menu = true,
            Action::Left => self.deal -= 1,
            Action::Right if (at + 1) % columns != 0 => self.deal = (at + 1).min(last),
            Action::Up if at >= columns => self.deal -= columns,
            // Above the first line is the search that found these.
            Action::Up => self.market.part = if self.market.search.is_some() { Part::Search } else { Part::Bar },
            Action::Down if at / columns < last / columns => self.deal = (at + columns).min(last),
            Action::Down => self.go_on(),
            Action::PageStep(way) => {
                self.deal = at.saturating_add_signed(way as isize * 2 * columns as isize).min(last)
            }
            Action::Accept | Action::Trailer => {
                self.deal_tap = action == Action::Accept;
                self.open_deal(action == Action::Trailer && self.market.wishes_open(), worker);
            }
            Action::Pick(index) if index <= last => {
                self.deal = index;
                self.open_deal(false, worker);
            }
            Action::Shelf if self.market.wishes_open() => self.remove_wish(),
            Action::Shelf => self.wish_for_deal(),
            _ => {}
        }
    }

    /// Opens the page about its price, or the wished price right away.
    fn open_deal(&mut self, wished: bool, worker: &Worker) {
        let Some(deal) = self.sale().get(self.deal).cloned() else { return };
        self.open_prices(deal, worker);
        if wished {
            self.act_prices(Action::Trailer);
        }
    }

    fn wish_for_deal(&mut self) {
        let Some((title, appid)) = self.sale().get(self.deal).map(|deal| (deal.title.clone(), deal.steam_appid)) else {
            return;
        };
        self.toggle_wish(&title, appid);
        self.sort_market(false);
    }

    /// Removes a game from the wishlist, or restores the last one within a few seconds.
    fn remove_wish(&mut self) {
        if let Some((wish, _)) = self.market.removed.take() {
            let Some(wishes) = &mut self.shop.wishes else { return };
            self.toast = None;
            let title = wish.1.title.clone();
            wishes.put_back(wish);
            self.say(format!("{} is back", crate::words::name(&title)));
        } else {
            let Some((title, appid)) = self.sale().get(self.deal).map(|deal| (deal.title.clone(), deal.steam_appid))
            else {
                return;
            };
            let Some(gone) = self.shop.wishes.as_mut().and_then(|wishes| wishes.remove(&title, appid)) else { return };
            self.market.removed = Some((gone, UNDO));
            self.say(format!("{} is off your wishlist. The same button brings it back", crate::words::name(&title)));
        }
        self.cue = Some(Cue::Shelf);
        self.keep_wishes();
        self.sort_market(false);
    }

    /// "I have it" for a free game, the wishlist for others.
    fn act_second(&mut self) {
        self.deal_tap = true;
        let Some(gift) = self.gift(self.deal).cloned() else { return self.wish_for_deal() };
        let Some(wishes) = &mut self.shop.wishes else { return };
        if wishes.has_claimed(&gift) {
            wishes.undo_claim(&gift)
        } else {
            wishes.claim(&gift)
        }
        self.cue = Some(Cue::Toggle);
        self.keep_wishes();
        self.sort_market(false);
    }

    /// One large deal, with a row of others below it.
    fn act_strip(&mut self, action: Action, worker: &Worker) {
        let last = self.sale().len() - 1;
        match action {
            Action::Back if self.deal_button => self.deal_button = false,
            Action::Back => self.tab = Tab::Library,
            Action::Left if self.deal_button && self.market.second => self.market.second = false,
            Action::Left if self.deal_button || self.deal == 0 => self.menu = true,
            Action::Left => self.deal -= 1,
            Action::Right if self.deal_button => self.market.second = true,
            Action::Right if self.deal == last => self.go_on(),
            Action::Right => self.deal += 1,
            Action::Up if self.deal_button && !self.market.words.is_empty() => {
                (self.deal_button, self.market.part) = (false, Part::Bar);
            }
            Action::Up => (self.deal_button, self.market.second) = (true, false),
            Action::Down => self.deal_button = false,
            Action::Accept if self.deal_button && self.market.second => self.act_second(),
            Action::Shelf => self.act_second(),
            Action::Pick(index) if index != self.deal => {
                self.deal_button = false;
                self.deal = index.min(last);
            }
            Action::Accept | Action::Pick(_) => {
                self.deal_tap = action == Action::Accept;
                match self.gift(self.deal).map(|gift| gift.url.clone()) {
                    Some(url) => self.open_url(&url),
                    None => self.open_deal(false, worker),
                }
            }
            Action::Trailer => self.open_deal(false, worker),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::StoreFacts;

    fn deal(title: &str, id: u32, cents: u64, saving: u32) -> Deal {
        let price = cents as f32 / 100.0;
        Deal {
            title: title.into(),
            store: "Steam".into(),
            steam_appid: Some(id),
            price,
            normal_price: price * 100.0 / (100 - saving) as f32,
            savings_percent: saving,
            currency: "EUR".into(),
            facts: Some(StoreFacts { controller: id.is_multiple_of(2), ..StoreFacts::default() }),
            ..Deal::default()
        }
    }

    fn shop() -> App {
        let deals = vec![deal("Cake", 1, 499, 50), deal("Bread", 2, 1999, 20), deal("Jam", 4, 999, 75)];
        let mut app = App { tab: Tab::Deals, config: Default::default(), ..App::default() };
        app.shop.wishes = Some(Default::default());
        app.receive(Msg::Deals(Ok(deals)));
        app
    }

    fn act(app: &mut App, actions: &[Action]) {
        actions.iter().for_each(|action| app.act(*action, &Worker::default()));
    }

    fn titles(app: &App) -> Vec<&str> {
        app.sale().iter().map(|deal| deal.title.as_str()).collect()
    }

    fn answer(app: &mut App, found: Result<Vec<Found>, String>) {
        app.receive_market(News::Found(app.market.searches, found));
    }

    #[test]
    fn filters_change_what_is_shown_and_can_be_taken_back() {
        let mut app = shop();
        assert_eq!(app.sale().len(), 3);
        act(&mut app, &[Action::View]);
        assert_eq!((app.market.panel, app.market.part), (Some(0), Part::Panel));
        // The price goes down from "Any".
        for _ in 0..11 {
            act(&mut app, &[Action::Left]);
        }
        assert_eq!(app.market.say(Line::Price, "EUR").1, "€10");
        assert_eq!(app.sale().len(), 2);
        let controller = app.market.lines().iter().position(|line| *line == Line::Controller).unwrap();
        act(&mut app, &[Action::Market(Press::Line(controller))]);
        assert_eq!(titles(&app), ["Jam"]);
        assert_eq!((app.market.filter.count(), app.cue.take()), (2, Some(Cue::Toggle)));
        // X resets one line, and Y all of them.
        act(&mut app, &[Action::Shelf]);
        assert_eq!(app.sale().len(), 2);
        act(&mut app, &[Action::Trailer]);
        assert_eq!((app.sale().len(), app.market.filter.count()), (3, 0));
        // LB and RB stay on this screen, moving between the panel and the covers.
        act(&mut app, &[Action::TabStep(1)]);
        assert!(app.tab == Tab::Deals && app.market.part == Part::Games);
        act(&mut app, &[Action::Back]);
        assert!(app.market.panel.is_none() && app.tab == Tab::Deals);
    }

    #[test]
    fn every_line_of_the_filters_goes_both_ways() {
        for line in Market::default().lines().into_iter().filter(|line| ![Line::Surprise, Line::Clear].contains(line)) {
            let mut market = Market::default();
            let first = market.filter.clone();
            let way = if line == Line::Price { -1 } else { 1 };
            assert!(market.step(line, way) && market.filter != first, "{line:?}");
            assert!(market.step(line, -way) && market.filter == first, "{line:?}");
        }
    }

    #[test]
    fn a_line_for_the_stores_does_not_move_the_chosen_one() {
        let mut app = shop();
        act(&mut app, &[Action::View]);
        app.market.search = Some(Search { term: "cake".into(), number: 7, found: None });
        let order = |app: &App| app.market.lines().iter().position(|line| *line == Line::Order);
        app.market.panel = order(&app);
        let sold = |store: &str| Found {
            local: Some(Deal { store: store.into(), ..deal("Cake", 1, 499, 50) }),
            ..Found::default()
        };
        let before = app.market.panel;
        app.receive_market(News::Found(7, Ok(vec![sold("Steam"), sold("GOG")])));
        assert!(app.market.panel == order(&app) && app.market.panel != before);
    }

    #[test]
    fn a_search_can_be_kept_to_one_store() {
        let mut app = shop();
        app.market.look_for("cake".into());
        app.update_market(0.1, &Worker::default());
        assert!(!app.market.lines().contains(&Line::Store));
        let abroad = |store: &str| Deal {
            store: store.into(),
            us_only: true,
            currency: "USD".into(),
            facts: None,
            ..deal("Cake", 1, 300, 0)
        };
        let cake = Found {
            title: "Cake".into(),
            steam_appid: Some(1),
            local: Some(deal("Cake", 1, 499, 50)),
            abroad: vec![abroad("GOG")],
            ..Found::default()
        };
        let music = Found { title: "Cake Soundtrack".into(), abroad: vec![abroad("Fanatical")], ..Found::default() };
        answer(&mut app, Ok(vec![cake, music]));
        let stores = |app: &App| app.sale().iter().map(|deal| deal.store.clone()).collect::<Vec<_>>();
        assert_eq!(stores(&app), ["Steam", "Fanatical"]);
        act(&mut app, &[Action::View]);
        let at = |app: &App, line| app.market.lines().iter().position(|one| *one == line).unwrap();
        // Fanatical, then GOG.
        let store = at(&app, Line::Store);
        act(&mut app, &[Action::Market(Press::Line(store)), Action::Right]);
        assert_eq!((stores(&app), app.sale()[0].us_only), (vec!["GOG".to_owned()], true));
        act(&mut app, &[Action::Shelf]);
        let games = at(&app, Line::Games);
        act(&mut app, &[Action::Market(Press::Line(games))]);
        assert_eq!(titles(&app), ["Cake"]);
        // Without the search the filter for its stores is gone.
        act(&mut app, &[Action::Market(Press::Line(store)), Action::Back, Action::Back]);
        assert!(app.market.search.is_none() && app.market.filter.stores.is_empty());
    }

    #[test]
    fn a_surprise_opens_a_good_deal() {
        let mut app = shop();
        act(&mut app, &[Action::View]);
        let at = app.market.lines().iter().position(|line| *line == Line::Surprise).unwrap();
        act(&mut app, &[Action::Market(Press::Line(at))]);
        // Nothing is rated.
        assert!(app.shop.sheet.is_none() && app.toast.is_some());
        app.deals.as_mut().unwrap().as_mut().unwrap()[2].steam_positive = Some(95);
        app.sort_market(true);
        act(&mut app, &[Action::Right]);
        assert_eq!(app.market.line(), Line::Clear);
        act(&mut app, &[Action::Left, Action::Accept]);
        assert_eq!(app.shop.sheet.as_ref().unwrap().title, "Jam");
    }

    #[test]
    fn friends_have_a_row_only_when_they_play_something_on_sale() {
        let mut app = shop();
        let row = |app: &App| app.market.words.iter().any(|word| word.topic == Some(Topic::Friends));
        app.friends_play([99].into_iter());
        assert!(!row(&app));
        app.friends_play([4].into_iter());
        assert!(row(&app));
    }

    #[test]
    fn only_the_newest_search_is_answered() {
        let mut app = shop();
        app.market.look_for("cak".into());
        app.update_market(0.1, &Worker::default());
        let old = app.market.searches;
        assert!(app.market.covers() && app.market_waits() && app.sale().is_empty());
        app.market.look_for("cake".into());
        app.update_market(0.1, &Worker::default());
        app.receive_market(News::Found(old, Ok(vec![])));
        assert!(app.market_waits());
        let abroad = Deal {
            us_only: true,
            currency: "USD".into(),
            about: Some(Money::new(450, "EUR")),
            ..deal("Cake", 1, 500, 0)
        };
        let found = Found { title: "Cake".into(), steam_appid: Some(1), abroad: vec![abroad], ..Found::default() };
        answer(&mut app, Ok(vec![found]));
        // A price from another country is marked.
        assert_eq!(price_words(&app.sale()[0], &app.deal_label(0)), "about €4.50");
        act(&mut app, &[Action::Back]);
        assert_eq!((app.market.search.is_none(), app.sale().len()), (true, 3));
        app.market.look_for("nothing".into());
        app.update_market(0.1, &Worker::default());
        answer(&mut app, Err("No net.".into()));
        assert_eq!((app.market_words().1, app.market_way_out()), ("No net.".to_owned(), Some(WayOut::Again)));
    }

    #[test]
    fn a_wish_that_was_taken_away_comes_back() {
        let mut app = shop();
        act(&mut app, &[Action::Shelf, Action::Right, Action::Shelf]);
        let row = app.market.words.iter().position(|word| word.kind == Kind::Wishes).unwrap();
        assert_eq!(app.market.words[row].count, 2);
        act(&mut app, &[Action::Market(Press::Word(row))]);
        assert!(app.market.wishes_open());
        let before = titles(&app).join(" ");
        act(&mut app, &[Action::Shelf]);
        assert_eq!(app.sale().len(), 1);
        act(&mut app, &[Action::Shelf]);
        assert_eq!(titles(&app).join(" "), before);
        // Later the same button removes the next one.
        act(&mut app, &[Action::Shelf]);
        app.update_market(UNDO + 0.1, &Worker::default());
        act(&mut app, &[Action::Shelf]);
        assert!(app.sale().is_empty());
        assert_eq!(app.market_words().0, "Wish for something");
    }

    #[test]
    fn free_games_say_until_when_and_go_last_once_the_user_has_them() {
        let mut app = shop();
        let gift = |title: &str, hours: u64| Gift {
            title: title.into(),
            store: "Epic Games Store".into(),
            ends: Some(now() + hours * 3600 + 60),
            exact: true,
            ..Gift::default()
        };
        app.receive_market(News::Gifts(Ok(vec![gift("Pie", 5), gift("Tart", 50)])));
        assert_eq!(app.market.words[1], Word { name: "Free now".into(), count: 2, kind: Kind::Free, topic: None });
        act(&mut app, &[Action::PageStep(1)]);
        assert_eq!((titles(&app), app.deal_label(0).note.as_str()), (vec!["Pie", "Tart"], "5 hours left"));
        assert_eq!(gift_button(app.gift(0).unwrap()), "Get it on Epic");
        act(&mut app, &[Action::Shelf]);
        assert_eq!(titles(&app), ["Tart", "Pie"]);
        assert!(app.deal_label(1).done && app.market.words[1].count == 1);
    }

    #[test]
    fn pictures_that_come_later_find_their_games() {
        let mut app = shop();
        app.receive_market(News::Pictures(vec![(1, Some("cake.jpg".into())), (2, None)]));
        let with = |app: &App| app.sale().iter().filter(|deal| deal.image.is_some()).count();
        assert_eq!(with(&app), 1);
        // They stay when the row is built again.
        app.sort_market(true);
        assert_eq!(with(&app), 1);
        // Also when the same games arrive once more, without pictures.
        let mut again: Vec<Deal> = app.sale().to_vec();
        again.iter_mut().for_each(|deal| deal.image = None);
        app.receive(Msg::Deals(Ok(again)));
        assert_eq!(with(&app), 1);
    }

    #[test]
    fn the_words_are_above_the_button() {
        let mut app = shop();
        act(&mut app, &[Action::Up, Action::Up]);
        assert_eq!(app.market.part, Part::Bar);
        let last = app.market.words.len();
        for _ in 0..last {
            act(&mut app, &[Action::Right]);
        }
        assert_eq!(app.market.part, Part::Search);
        act(&mut app, &[Action::Right]);
        assert_eq!(app.market.part, Part::Filter);
        act(&mut app, &[Action::Down]);
        assert_eq!(app.market.part, Part::Games);
        // Another country has other prices, so everything starts anew.
        app.market.forget();
        assert!(app.market.words.is_empty());
    }
}
