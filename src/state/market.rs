//! What stands in Deals: the rows of it, free games, the wishlist, the search in all stores and the filters.
use super::{Action, App, Tab};
use crate::{
    sound::Cue,
    worker::{Msg, Worker},
    writing::Blank,
};
use onlauncher_core::{
    Deal, Source,
    meta::{
        self,
        deals::{
            self, Context, Filter, Found, GENRES, Gift, History, Item, Mine, Money, Order, Standing, Taste, Wish,
            arrange,
        },
    },
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    time::Duration,
};

pub enum News {
    /// What the rows are made with, and extras for the games of the user.
    Learned(Taste, HashMap<u32, History>, Vec<Deal>, Vec<(Deal, u64)>),
    Gifts(Result<(Vec<Gift>, Option<String>), String>),
    /// What the games on the wishlist cost, and what they have cost.
    Wished(HashMap<u32, Item>, HashMap<u32, History>, Option<String>),
    /// The number of the search comes with the answer.
    Found(u64, Result<Vec<Found>, String>),
    FromSteam(Result<Vec<Wish>, String>),
    /// Wide pictures of games on sale, by Steam id.
    Pictures(Vec<(u32, Option<PathBuf>)>),
}

/// Where the focus is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    /// On the games.
    #[default]
    Games,
    /// On the words for the rows.
    Bar,
    Search,
    /// The filters, or bringing the wishlist from Steam.
    Filter,
    Panel,
}

/// Something of this that was clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Word(usize),
    Search,
    Filter,
    /// A line in the panel.
    Line(usize),
    /// One step in it.
    Step(usize, i32),
    /// The button next to the main one.
    Second,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Deals,
    Free,
    Wishes,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Word {
    pub name: String,
    pub count: usize,
    pub kind: Kind,
}

/// What is said about a game besides its deal.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Label {
    /// The best reason to look.
    pub tag: Option<String>,
    /// In place of the price.
    pub price: Option<String>,
    /// In place of what is saved.
    pub note: String,
    /// It is good news.
    pub good: bool,
    pub gift: Option<usize>,
    /// The user has it.
    pub done: bool,
}

#[derive(Default)]
struct Shown {
    deals: Vec<Deal>,
    labels: Vec<Label>,
}

pub struct Search {
    pub term: String,
    number: u64,
    pub found: Option<Result<Vec<Found>, String>>,
}

/// A line in the panel of filters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Price,
    Saving,
    Rating,
    Genre,
    /// Only for a search, as the rows are from one store.
    Store,
    Linux,
    Controller,
    /// No music, videos or extras.
    Games,
    Owned,
    Order,
    /// Opens a good one of what is left.
    Surprise,
    Clear,
}

/// How a line looks.
pub enum Look {
    /// How full it is, from 0 to 1.
    Slider(f32),
    Switch(bool),
    List,
    Button,
}

#[derive(Default)]
pub struct Market {
    shown: Option<Shown>,
    pub words: Vec<Word>,
    /// Which of the words is open.
    pub row: usize,
    pub part: Part,
    /// The second button of the deal has the focus.
    pub second: bool,
    pub search: Option<Search>,
    /// What was typed, until somebody looks for it.
    wanted: Option<String>,
    /// A profile to get the wishlist from.
    profile: Option<String>,
    fetching: bool,
    searches: u64,
    pub filter: Filter,
    /// The panel is open, with this line in focus.
    pub panel: Option<usize>,
    /// How many covers stand side by side. The drawing knows.
    pub columns: usize,
    gifts: Option<Result<Vec<Gift>, String>>,
    context: Context,
    weekends: Vec<(Deal, u64)>,
    items: HashMap<u32, Item>,
    histories: HashMap<u32, History>,
    pub trouble: Option<String>,
    /// The games on the wishlist that were asked about.
    asked: Option<Vec<u32>>,
    learning: bool,
    /// Steam ids whose picture was asked for, and whether an answer is still missing.
    pictured: HashSet<u32>,
    picturing: bool,
    gifting: bool,
    /// A wish that was taken away, and the seconds left to bring it back.
    removed: Option<((usize, Wish), f32)>,
    /// A script brings everything, so nobody is asked.
    pub made_up: bool,
}

const LINES: [Line; 12] = [
    Line::Price,
    Line::Saving,
    Line::Rating,
    Line::Genre,
    Line::Store,
    Line::Linux,
    Line::Controller,
    Line::Games,
    Line::Owned,
    Line::Order,
    Line::Surprise,
    Line::Clear,
];
const ORDERS: [(Order, &str); 6] = [
    (Order::Best, "Best first"),
    (Order::Price, "Lowest price"),
    (Order::Saving, "Biggest saving"),
    (Order::Rating, "Best rated"),
    (Order::Newest, "Newest"),
    (Order::EndingSoon, "Ending soon"),
];
/// Whole units of the currency, percent, and points.
const PRICES: (u64, u64) = (60, 5);
const SAVINGS: (u32, u32) = (90, 10);
const RATINGS: (u32, u32, u32) = (50, 95, 5);
const DAY: u64 = 24 * 60 * 60;
/// Seconds to change one's mind.
const UNDO: f32 = 5.0;

/// Everything a press can change here, to tell what it did.
pub type Spot = (Part, usize, Option<usize>, bool, bool, Filter);

impl Market {
    pub fn lines(&self) -> Vec<Line> {
        let several = self.stores().len() > 1;
        let has = |line: &Line| match line {
            Line::Linux => cfg!(target_os = "linux"),
            Line::Store => several,
            _ => true,
        };
        LINES.into_iter().filter(has).collect()
    }

    /// Every store that sells something of what the search found.
    fn stores(&self) -> Vec<String> {
        let found = self.search.iter().filter_map(|search| search.found.as_ref()?.as_ref().ok()).flatten();
        let names: BTreeSet<&String> =
            found.flat_map(|found| found.local.iter().chain(&found.abroad)).map(|deal| &deal.store).collect();
        names.into_iter().cloned().collect()
    }

    pub fn kind(&self) -> Kind {
        self.words.get(self.row).map_or(Kind::Deals, |word| word.kind)
    }

    /// Covers side by side, instead of one large deal.
    pub fn covers(&self) -> bool {
        self.search.is_some() || self.panel.is_some() || self.kind() == Kind::Wishes
    }

    pub fn wishes_open(&self) -> bool {
        self.search.is_none() && self.panel.is_none() && self.kind() == Kind::Wishes
    }

    pub fn spot(&self) -> Spot {
        (self.part, self.row, self.panel, self.second, self.search.is_some(), self.filter.clone())
    }

    /// Prices of another country are something else.
    pub fn forget(&mut self) {
        *self = Self {
            filter: Filter { most: None, ..self.filter.clone() },
            searches: self.searches + 1,
            ..Self::default()
        };
    }

    /// The games on screen that have been sorted out.
    pub fn on_screen(&mut self) -> impl Iterator<Item = &mut Deal> {
        self.shown.iter_mut().flat_map(|shown| &mut shown.deals)
    }

    /// Looks for this in all stores with the next frame.
    pub fn look_for(&mut self, term: String) {
        self.wanted = Some(term);
    }

    pub fn look(&self, line: Line) -> Look {
        let filter = &self.filter;
        match line {
            Line::Price => {
                Look::Slider(filter.most.map_or(1.0, |most| (most / 100) as f32 / (PRICES.0 + PRICES.1) as f32))
            }
            Line::Saving => Look::Slider(filter.least_saving.unwrap_or(0) as f32 / SAVINGS.0 as f32),
            Line::Rating => {
                let (least, most, step) = RATINGS;
                Look::Slider(
                    filter
                        .least_rating
                        .map_or(0.0, |rating| (rating + step - least) as f32 / (most + step - least) as f32),
                )
            }
            Line::Linux => Look::Switch(filter.linux),
            Line::Controller => Look::Switch(filter.controller),
            Line::Games => Look::Switch(filter.hide_dlc),
            Line::Owned => Look::Switch(filter.hide_owned),
            Line::Genre | Line::Store | Line::Order => Look::List,
            Line::Surprise | Line::Clear => Look::Button,
        }
    }

    /// The name of a line, and what it is set to.
    pub fn say(&self, line: Line, currency: &str) -> (&'static str, String) {
        let filter = &self.filter;
        let any = || "Any".to_owned();
        match line {
            Line::Price => (
                "Price up to",
                filter.most.map_or_else(any, |most| {
                    let words = Money::new(most, currency).to_string();
                    words.trim_end_matches(".00").to_owned()
                }),
            ),
            Line::Saving => ("Discount", filter.least_saving.map_or_else(any, |least| format!("{least}%"))),
            Line::Rating => ("Rating", filter.least_rating.map_or_else(any, |least| least.to_string())),
            Line::Genre => {
                let name =
                    GENRES.iter().find(|(_, tag)| Some(*tag) == filter.genre).map(|(name, _)| (*name).to_owned());
                ("Genre", name.unwrap_or_else(any))
            }
            Line::Store => ("Store", filter.stores.first().cloned().unwrap_or_else(any)),
            Line::Games => ("Games only", String::new()),
            Line::Linux => ("Runs on Linux", String::new()),
            Line::Controller => ("With controller", String::new()),
            Line::Owned => ("Hide my games", String::new()),
            Line::Order => {
                ("Sort by", ORDERS.iter().find(|(order, _)| *order == filter.order).map_or("", |(_, name)| name).into())
            }
            Line::Surprise => ("Surprise me", String::new()),
            Line::Clear => ("Clear", String::new()),
        }
    }

    /// One step in a line. False when there is nothing further that way.
    fn step(&mut self, line: Line, way: i32) -> bool {
        let before = self.filter.clone();
        let stores = self.stores();
        let filter = &mut self.filter;
        // Goes through a list and, if it is `round`, starts again after the end.
        let next = |at: usize, count: usize| (at as i32 + way).rem_euclid(count as i32) as usize;
        match line {
            Line::Price => {
                // "Any" is behind the highest price.
                let (most, step) = PRICES;
                let at = (filter.most.map_or(most + step, |most| most / 100) as i64 + way as i64 * step as i64)
                    .clamp(step as i64, (most + step) as i64) as u64;
                filter.most = (at <= most).then_some(at * 100);
            }
            Line::Saving => {
                let (most, step) = SAVINGS;
                let at = filter.least_saving.unwrap_or(0).saturating_add_signed(way * step as i32).min(most);
                filter.least_saving = (at > 0).then_some(at);
            }
            Line::Rating => {
                let (least, most, step) = RATINGS;
                let at = filter
                    .least_rating
                    .unwrap_or(least - step)
                    .saturating_add_signed(way * step as i32)
                    .clamp(least - step, most);
                filter.least_rating = (at >= least).then_some(at);
            }
            Line::Genre => {
                let at = GENRES.iter().position(|(_, tag)| Some(*tag) == filter.genre).map_or(0, |at| at + 1);
                filter.genre = next(at, GENRES.len() + 1).checked_sub(1).map(|at| GENRES[at].1);
            }
            Line::Order => {
                let at = ORDERS.iter().position(|(order, _)| *order == filter.order).unwrap_or(0);
                filter.order = ORDERS[next(at, ORDERS.len())].0;
            }
            Line::Linux => filter.linux = way > 0,
            Line::Controller => filter.controller = way > 0,
            Line::Store => {
                let at = stores.iter().position(|store| filter.stores.contains(store)).map_or(0, |at| at + 1);
                filter.stores =
                    next(at, stores.len() + 1).checked_sub(1).map(|at| stores[at].clone()).into_iter().collect();
            }
            Line::Games => filter.hide_dlc = way > 0,
            Line::Owned => filter.hide_owned = way > 0,
            Line::Surprise | Line::Clear => {}
        }
        self.filter != before
    }

    fn clear_line(&mut self, line: Line) {
        let filter = &mut self.filter;
        match line {
            Line::Price => filter.most = None,
            Line::Saving => filter.least_saving = None,
            Line::Rating => filter.least_rating = None,
            Line::Genre => filter.genre = None,
            Line::Linux => filter.linux = false,
            Line::Controller => filter.controller = false,
            Line::Store => filter.stores.clear(),
            Line::Games => filter.hide_dlc = false,
            Line::Owned => filter.hide_owned = false,
            Line::Order => filter.order = Order::Best,
            Line::Surprise | Line::Clear => {}
        }
    }

    fn line(&self) -> Line {
        let lines = self.lines();
        lines[self.panel.unwrap_or(0).min(lines.len() - 1)]
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// "4 hours left", or "3 days left".
fn left(ends: u64, now: u64) -> String {
    let count = |number: u64, unit: &str| format!("{number} {unit}{} left", if number == 1 { "" } else { "s" });
    match ends.saturating_sub(now) {
        ..3600 => "Under an hour left".into(),
        seconds @ ..DAY => count(seconds / 3600, "hour"),
        seconds => count(seconds / DAY, "day"),
    }
}

/// Where a gift is to be had, in few words.
fn place(gift: &Gift) -> &str {
    if gift.source == "GamerPower" { "GamerPower" } else { gift.store.trim_end_matches(" Games Store") }
}

/// The page to open says what it will do.
pub fn gift_button(gift: &Gift) -> String {
    match gift.is_free(now()) {
        true if gift.source == "GamerPower" => "Get it through GamerPower".into(),
        true => format!("Get it on {}", place(gift)),
        false => format!("See it on {}", place(gift)),
    }
}

fn free(gifts: &[Gift], weekends: &[(Deal, u64)], claimed: impl Fn(&Gift) -> bool, currency: &str, now: u64) -> Shown {
    let mut all = vec![];
    for (at, gift) in gifts.iter().enumerate().filter(|(_, gift)| gift.ends.is_none_or(|ends| ends > now)) {
        let (free, done) = (gift.is_free(now), claimed(gift));
        let worth = gift.worth.clone().unwrap_or_default();
        let deal = Deal {
            title: gift.title.clone(),
            store: gift.store.clone(),
            normal_price: worth.units(),
            savings_percent: if worth.cents > 0 { 100 } else { 0 },
            // Worth is told in dollars, whatever is paid here.
            us_only: worth.cents > 0 && worth.currency != currency,
            currency: worth.currency,
            url: gift.url.clone(),
            image: gift.image.clone(),
            ends: gift.ends,
            ..Deal::default()
        };
        let starts = gift.starts.filter(|_| !free).map(deals::day);
        let note = match (&starts, gift.ends) {
            _ if done => "You have it".into(),
            (Some(starts), _) => format!("From {starts}"),
            (None, Some(ends)) if gift.exact => left(ends, now),
            (None, Some(_)) => gift.until().map(|day| format!("Until {day}")).unwrap_or_default(),
            (None, None) => String::new(),
        };
        let tag = match starts {
            Some(starts) => format!("Free from {starts}"),
            None if gift.source == "GamerPower" => "Yours to keep, says GamerPower".into(),
            None => "Yours to keep".into(),
        };
        let label =
            Label { tag: Some(tag), price: Some("Free".into()), note, gift: Some(at), done, ..Label::default() };
        all.push((deal, label));
    }
    for (deal, ends) in weekends.iter().filter(|(_, ends)| *ends > now) {
        let tag = Some(format!("Play for free until {}", deals::day(*ends)));
        all.push((deal.clone(), Label { tag, note: "Free weekend".into(), ..Label::default() }));
    }
    // What the user has is no news.
    all.sort_by_key(|(_, label)| label.done);
    let (deals, labels) = all.into_iter().unzip();
    Shown { deals, labels }
}

fn wished(wishes: &[Wish], order: Vec<(usize, Standing)>, items: &HashMap<u32, Item>, asking: bool) -> Shown {
    let mut shown = Shown::default();
    for (at, standing) in order {
        let wish = &wishes[at];
        let item = wish.steam_appid.and_then(|id| items.get(&id));
        let deal = item.and_then(Item::deal);
        let mut label = Label::default();
        match standing {
            Standing::Under => {
                label.note = wish
                    .target
                    .as_ref()
                    .map(|target| format!("under {}", target.to_string().trim_end_matches(".00")))
                    .unwrap_or_default();
                label.good = true;
            }
            Standing::ToGo(more) => label.note = format!("{more} to go"),
            Standing::Saving(percent) => {
                (label.note, label.good) =
                    if percent > 0 { (format!("−{percent}%"), true) } else { Default::default() }
            }
            Standing::Coming(day) => {
                label.price = Some(day.map_or("Not out yet".into(), |day| format!("Out {}", deals::day(day))));
            }
            Standing::Unknown => {
                let words = if asking {
                    ""
                } else if item.is_some_and(|item| item.free) {
                    "Free to play"
                } else {
                    "No price here"
                };
                label.price = Some(words.into());
            }
        }
        let bare = || Deal {
            title: wish.title.clone(),
            steam_appid: wish.steam_appid,
            store: "Steam".into(),
            ..Deal::default()
        };
        shown.deals.push(deal.unwrap_or_else(bare));
        shown.labels.push(label);
    }
    shown
}

/// With the best price of each, or the one in the store that is asked for.
fn from_search(found: &[Found], stores: &BTreeSet<String>) -> Vec<(Deal, Label)> {
    let one = |found: &Found| {
        let mut label = Label::default();
        let mut offers = found.local.iter().chain(&found.abroad);
        let first = offers.clone().next();
        let best = offers.find(|deal| stores.is_empty() || stores.contains(&deal.store)).or(first);
        if best.is_none() {
            let words = if found.free {
                "Free to play"
            } else if found.coming {
                "Not out yet"
            } else {
                "Not sold here"
            };
            label.price = Some(words.into());
        }
        let deal = best.cloned().unwrap_or_default();
        let (title, steam_appid) = (found.title.clone(), found.steam_appid.or(deal.steam_appid));
        let (image, facts) = (found.image.clone().or(deal.image.clone()), deal.facts.clone().or(found.facts.clone()));
        (Deal { title, steam_appid, image, facts, ..deal }, label)
    };
    found.iter().map(one).collect()
}

/// What a price looks like in few words. One from the United States always says so.
pub fn price_words(deal: &Deal, label: &Label) -> String {
    match (&label.price, &deal.about) {
        (Some(words), _) => words.clone(),
        (None, Some(about)) if deal.us_only => format!("about {about}"),
        _ => deal.now().to_string(),
    }
}

impl App {
    /// The deals on screen, once they are there.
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

    /// The currency that is paid here.
    pub fn currency(&self) -> &str {
        let feed = self.deals.iter().flatten().flatten().find(|deal| !deal.us_only);
        feed.map_or("EUR", |deal| &deal.currency)
    }

    /// What the wishlist costs now, and what it would at the lowest prices onlauncher has seen.
    pub fn totals(&self) -> Option<deals::Totals> {
        let wishes = self.shop.wishes.as_ref().filter(|wishes| wishes.list.len() > 2)?;
        wishes.totals(&self.market.items, &self.market.histories)
    }

    /// Still waiting for what is to be shown.
    pub fn market_waits(&self) -> bool {
        match (&self.market.search, self.market.kind()) {
            (Some(search), _) => search.found.is_none(),
            (None, Kind::Free) => self.market.gifts.is_none(),
            (None, Kind::Wishes) => self.shop.wishes.is_none(),
            (None, Kind::Deals) => self.deals.is_none(),
        }
    }

    /// A few words and a sentence for when there is nothing to show.
    pub fn market_words(&self) -> (&'static str, String) {
        let market = &self.market;
        let filtered = market.filter.count() > 0;
        match (&market.search, market.kind()) {
            (Some(Search { found: Some(Err(reason)), .. }), _) => ("Can't reach the stores", reason.clone()),
            (Some(Search { found: Some(Ok(found)), .. }), _) if found.is_empty() || !filtered => {
                ("Nothing found", "Look for a part of the name, or in another spelling.".into())
            }
            (Some(_), _) => ("No game fits", "Other filters may bring something back.".into()),
            (None, Kind::Wishes) => {
                ("Wish for something", "Search for a game, or bring your wishlist from Steam.".into())
            }
            (None, Kind::Free) => match &market.gifts {
                Some(Err(reason)) => ("Can't reach the stores", reason.clone()),
                _ => ("Nothing free right now", "Epic has something new every Thursday.".into()),
            },
            (None, Kind::Deals) => match &self.deals {
                Some(Err(reason)) => ("Can't reach the stores", reason.clone()),
                _ if filtered => ("No game fits", "Other filters may bring something back.".into()),
                _ => ("No deals right now", "New ones turn up every day.".into()),
            },
        }
    }

    /// What the button below those words does. Empty for nothing.
    pub fn market_way_out(&self) -> &'static str {
        match self.market_words().0 {
            "Can't reach the stores" => "Try again",
            "No game fits" => "Clear filters",
            "Wish for something" | "Nothing found" => "Search",
            _ => "",
        }
    }

    /// Works out what is on screen. The game in focus stays in focus unless `anew`.
    pub fn sort_market(&mut self, anew: bool) {
        let focus = self.sale().get(self.deal).map(|deal| (deal.title.clone(), deal.store.clone()));
        let now = now();
        self.market.context.now = now;
        // What can't be seen should not hide anything.
        if self.market.stores().len() < 2 {
            self.market.filter.stores.clear();
        }
        self.market.context.mine = Mine::games(self.games.iter());
        let empty = vec![];
        let feed = self.deals.as_ref().and_then(|deals| deals.as_ref().ok()).unwrap_or(&empty);
        let mut rows = deals::rows(feed, &self.market.context);
        let gifts: &[Gift] =
            self.market.gifts.as_ref().and_then(|gifts| gifts.as_ref().ok()).map_or(&[], |gifts| gifts);
        let wishes = self.shop.wishes.as_ref();
        let free = free(
            gifts,
            &self.market.weekends,
            |gift| wishes.is_some_and(|wishes| wishes.has_claimed(gift)),
            self.currency(),
            now,
        );

        // The words, with those that many people look for in front.
        let named = |name: &str, count, kind| Word { name: name.into(), count, kind };
        let mut words = vec![named("For you", 0, Kind::Deals)];
        let fresh = free.labels.iter().filter(|label| !label.done).count();
        if !free.deals.is_empty() {
            words.push(named("Free now", fresh, Kind::Free));
        }
        let first = |row: &deals::Row| ["Ending soon", "New lowest"].contains(&row.title.as_str());
        words.extend(rows.iter().filter(|row| first(row)).map(|row| named(&row.title, row.deals.len(), Kind::Deals)));
        words.push(named("Wishlist", wishes.map_or(0, |wishes| wishes.list.len()), Kind::Wishes));
        words.extend(
            rows.iter()
                .filter(|row| !first(row) && row.title != "For you")
                .map(|row| named(&row.title, 0, Kind::Deals)),
        );
        let open = self.market.words.get(self.market.row).map(|word| word.name.clone());
        self.market.row = words.iter().position(|word| Some(&word.name) == open.as_ref()).unwrap_or(0);
        self.market.words = words;
        let word = &self.market.words[self.market.row];

        let filter = &self.market.filter;
        let mine = &self.market.context.mine;
        let sieve = |all: Vec<(Deal, Label)>| {
            let (deals, labels): (Vec<Deal>, Vec<Label>) = all.into_iter().unzip();
            let places = arrange(&deals, filter, mine);
            Shown {
                deals: places.iter().map(|&at| deals[at].clone()).collect(),
                labels: places.iter().map(|&at| labels[at].clone()).collect(),
            }
        };
        let shown = match (&self.market.search, word.kind) {
            (Some(search), _) => {
                let found = search.found.as_ref().and_then(|found| found.as_ref().ok());
                Some(sieve(found.map(|found| from_search(found, &filter.stores)).unwrap_or_default()))
            }
            (None, Kind::Free) => Some(free),
            (None, Kind::Wishes) => wishes.map(|wishes| {
                let asking = self.market.items.is_empty() && self.market.trouble.is_none();
                wished(&wishes.list, wishes.sorted(&self.market.items), &self.market.items, asking)
            }),
            (None, Kind::Deals) if feed.is_empty() => None,
            (None, Kind::Deals) => {
                let row = rows.iter().position(|row| row.title == word.name).map(|at| rows.swap_remove(at));
                let mut places = row.map(|row| row.deals).unwrap_or_default();
                // Whoever looks for something looks through everything, and few deals are no reason for an empty row.
                if word.name == "For you"
                    && (self.market.panel.is_some()
                        || filter.count() > 0
                        || filter.order != Order::Best
                        || places.is_empty())
                {
                    let rest: Vec<usize> = (0..feed.len()).filter(|at| !places.contains(at)).collect();
                    places.extend(rest);
                }
                let label = |deal: &Deal| match (word.name.as_str(), deal.ends) {
                    ("Ending soon", Some(ends)) => {
                        let left = left(ends, now);
                        Label {
                            tag: Some(format!("−{}% on {}, {}", deal.savings_percent, deal.store, left.to_lowercase())),
                            note: left,
                            ..Label::default()
                        }
                    }
                    ("New lowest", _) => {
                        Label { tag: Some("Lowest price onlauncher has seen".into()), ..Label::default() }
                    }
                    _ => Label::default(),
                };
                Some(sieve(places.into_iter().map(|at| (feed[at].clone(), label(&feed[at]))).collect()))
            }
        };
        self.market.shown = shown;
        let same =
            |deal: &Deal| focus.as_ref().is_some_and(|(title, store)| *title == deal.title && *store == deal.store);
        let last = self.sale().len().saturating_sub(1);
        let kept = self.sale().iter().position(same).filter(|_| !anew);
        self.deal = kept.unwrap_or(if anew { 0 } else { self.deal.min(last) });
        if kept.is_none() {
            self.settle = 0.0;
        }
        self.touch();
    }

    /// There are new deals, so everything about them is asked again.
    pub(super) fn learn_deals(&mut self) {
        self.market.learning = false;
        self.sort_market(true);
    }

    pub fn hear_market(&mut self, news: News) {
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
                self.market.gifts = Some(gifts.map(|(gifts, _)| gifts));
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
                // The filters may have a line for the stores now, so the chosen one stands somewhere else.
                if self.market.panel.is_some() {
                    self.market.panel = self.market.lines().iter().position(|other| *other == line);
                }
                self.sort_market(true);
            }
            News::Pictures(found) => {
                self.market.picturing = false;
                let found: HashMap<u32, PathBuf> =
                    found.into_iter().filter_map(|(id, path)| Some((id, path?))).collect();
                for deal in self.deals.iter_mut().flatten().flatten().chain(self.market.on_screen()) {
                    if let Some(path) = deal.steam_appid.and_then(|id| found.get(&id)).filter(|_| deal.image.is_none())
                    {
                        deal.image = Some(path.clone());
                    }
                }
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

    /// What a script says was found.
    pub fn answer_search(&mut self, found: Result<Vec<Found>, String>) {
        let number = self.market.searches;
        self.hear_market(News::Found(number, found));
    }

    /// Asks for what is missing on the screen, once.
    pub fn tend_market(&mut self, dt: f32, worker: &Worker) {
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
            if !self.market.made_up {
                let country = meta::price_country(&self.config);
                worker.run(move || Msg::Market(News::Found(number, deals::search(&term, &country))));
            }
        }
        if let Some(profile) = self.market.profile.take() {
            self.market.fetching = true;
            let config = self.config.clone();
            worker.run(move || Msg::Market(News::FromSteam(deals::from_steam(&profile, &config))));
        }
        if self.tab != Tab::Deals || self.market.made_up || cfg!(test) {
            return;
        }
        self.fetch_deal_pictures(worker);
        let country = meta::price_country(&self.config);
        if !std::mem::replace(&mut self.market.gifting, true) {
            let country = country.clone();
            worker.run(move || Msg::Market(News::Gifts(deals::gifts(&country))));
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

    /// There are far more deals than anybody looks at, so only those near the selected one get their picture.
    fn fetch_deal_pictures(&mut self, worker: &Worker) {
        const AHEAD: usize = 10;
        if self.market.picturing {
            return;
        }
        let covers = self.market.covers();
        // Among covers only for games that have none.
        let without = |deal: &&Deal| !covers || self.deal_art(deal).is_some_and(|art| art.cover.is_none());
        let (before, ahead) = if covers { (2 * self.market.columns, 4 * self.market.columns) } else { (3, AHEAD) };
        let near = self.sale().iter().skip(self.deal.saturating_sub(before)).take(before + ahead);
        let ids: Vec<u32> =
            near.filter(|deal| deal.image.is_none()).filter(without).filter_map(|deal| deal.steam_appid).collect();
        let new: Vec<u32> = ids.into_iter().filter(|id| self.market.pictured.insert(*id)).collect();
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

    fn press_panel(&mut self) {
        if self.market.wishes_open() {
            if self.market.fetching {
                return;
            }
            if let Some(profile) = self.config.steam_profile.clone() {
                self.say("Asking Steam for your wishlist");
                return self.market.profile = Some(profile);
            }
            let blank = Blank::new("Your Steam profile: its address, or your Steam ID");
            return self.write_text(blank, |app, text| app.market.profile = Some(text).filter(|text| !text.is_empty()));
        }
        if self.market.panel.take().is_some() {
            self.market.part = Part::Games;
            self.cue = Some(Cue::Back);
        } else {
            if self.market.search.is_none() && self.market.kind() != Kind::Deals {
                self.market.row = 0;
            }
            (self.market.panel, self.market.part) = (Some(0), Part::Panel);
            self.cue = Some(Cue::Open);
        }
        self.sort_market(false);
    }

    /// The panel takes the buttons that change the screen elsewhere.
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
            Action::PageStep(step) if !self.market.covers() || self.market.wishes_open() => {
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

    fn act_panel(&mut self, action: Action, worker: &Worker) {
        let (line, last) = (self.market.line(), self.market.lines().len() - 1);
        let at = self.market.panel.unwrap_or(0);
        let changed = match action {
            Action::Back => return self.press_panel(),
            Action::TabStep(way) => {
                if way > 0 && !self.sale().is_empty() {
                    self.market.part = Part::Games;
                }
                return;
            }
            Action::Up => {
                self.market.panel = Some(at.saturating_sub(1));
                return;
            }
            Action::Down => {
                self.market.panel = Some((at + 1).min(last));
                return;
            }
            // The two buttons stand side by side.
            Action::Left if line == Line::Clear => {
                self.market.panel = Some(at - 1);
                return;
            }
            Action::Right if line == Line::Surprise => {
                self.market.panel = Some(at + 1);
                return;
            }
            Action::Accept if line == Line::Surprise => return self.surprise(worker),
            Action::Left => self.market.step(line, -1),
            Action::Right => self.market.step(line, 1),
            Action::Accept => match self.market.look(line) {
                Look::Switch(on) => self.market.step(line, if on { -1 } else { 1 }),
                Look::Button => {
                    self.market.filter = Filter::default();
                    true
                }
                Look::Slider(_) | Look::List => self.market.step(line, 1),
            },
            Action::Shelf => {
                self.market.clear_line(line);
                true
            }
            Action::Trailer => {
                self.market.filter = Filter::default();
                true
            }
            _ => return,
        };
        if changed {
            if matches!(self.market.look(line), Look::Switch(_)) {
                self.cue = Some(Cue::Toggle);
            }
            self.sort_market(true);
        }
    }

    /// Opens a good game on a good sale, one of those that fit the filters.
    fn surprise(&mut self, worker: &Worker) {
        let seed =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_nanos();
        // Not the same one twice, if there is another.
        let tries =
            (0..4).filter_map(|more| deals::surprise(self.sale(), &self.market.context.mine, u64::from(seed) + more));
        let found: Vec<usize> = tries.collect();
        match found.iter().find(|at| **at != self.deal).or(found.first()) {
            Some(&at) => {
                self.deal = at;
                self.open_deal(false, worker);
            }
            None => self.say("No game here is both loved and at half price"),
        }
    }

    /// Friends were seen in these games.
    pub fn friends_play(&mut self, ids: impl Iterator<Item = u32>) {
        let friends = &mut self.market.context.friends;
        let before = friends.len();
        friends.extend(ids);
        if friends.len() != before && !self.market.words.is_empty() {
            self.sort_market(false);
        }
    }

    /// There is nothing to choose from, only a way out.
    fn act_nothing(&mut self, action: Action, worker: &Worker) {
        match action {
            Action::Back if self.market.search.is_some() => self.close_search_in_stores(),
            Action::Back => self.tab = Tab::Library,
            Action::Left if self.market.panel.is_some() => self.market.part = Part::Panel,
            Action::Left => self.menu = true,
            Action::Up if !self.market.words.is_empty() => self.market.part = Part::Bar,
            Action::Accept => match self.market_way_out() {
                "Try again" => {
                    self.cue = Some(Cue::Choose);
                    if let Some(search) = &self.market.search {
                        self.market.wanted = Some(search.term.clone());
                    } else if self.market.kind() == Kind::Free {
                        (self.market.gifting, self.market.gifts) = (false, None);
                    } else {
                        self.load_deals(worker);
                    }
                }
                "Clear filters" => {
                    self.market.filter = Filter::default();
                    self.cue = Some(Cue::Choose);
                    self.sort_market(true);
                }
                "Search" => self.ask_search(),
                _ => {}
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
            // Over the first line there is the search that found these.
            Action::Up => self.market.part = if self.market.search.is_some() { Part::Search } else { Part::Bar },
            Action::Down if at / columns < last / columns => self.deal = (at + columns).min(last),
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
            Action::Shelf if self.market.wishes_open() => self.unwish(),
            Action::Shelf => self.wish_for_deal(),
            _ => {}
        }
    }

    /// Everything about its price, or the wished price right away.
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

    /// Takes a game off the wishlist, or brings back the last one within a few seconds.
    fn unwish(&mut self) {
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
            wishes.unclaim(&gift)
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
            Action::Right => self.deal = (self.deal + 1).min(last),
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
        // X takes back one line, and Y all of them.
        act(&mut app, &[Action::Shelf]);
        assert_eq!(app.sale().len(), 2);
        act(&mut app, &[Action::Trailer]);
        assert_eq!((app.sale().len(), app.market.filter.count()), (3, 0));
        // LB and RB stay on this screen, going between the panel and the covers.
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
        app.hear_market(News::Found(7, Ok(vec![sold("Steam"), sold("GOG")])));
        assert!(app.market.panel == order(&app) && app.market.panel != before);
    }

    #[test]
    fn a_search_can_be_kept_to_one_store() {
        let mut app = shop();
        app.market.look_for("cake".into());
        app.tend_market(0.1, &Worker::default());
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
        app.answer_search(Ok(vec![cake, music]));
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
        // Without the search nothing is left of its stores.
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
        let row = |app: &App| app.market.words.iter().any(|word| word.name == "Friends play these");
        app.friends_play([99].into_iter());
        assert!(!row(&app));
        app.friends_play([4].into_iter());
        assert!(row(&app));
    }

    #[test]
    fn only_the_newest_search_is_answered() {
        let mut app = shop();
        app.market.look_for("cak".into());
        app.tend_market(0.1, &Worker::default());
        let old = app.market.searches;
        assert!(app.market.covers() && app.market_waits() && app.sale().is_empty());
        app.market.look_for("cake".into());
        app.tend_market(0.1, &Worker::default());
        app.hear_market(News::Found(old, Ok(vec![])));
        assert!(app.market_waits());
        let abroad = Deal {
            us_only: true,
            currency: "USD".into(),
            about: Some(Money::new(450, "EUR")),
            ..deal("Cake", 1, 500, 0)
        };
        let found = Found { title: "Cake".into(), steam_appid: Some(1), abroad: vec![abroad], ..Found::default() };
        app.answer_search(Ok(vec![found]));
        // A price from elsewhere says so.
        assert_eq!(price_words(&app.sale()[0], &app.deal_label(0)), "about €4.50");
        act(&mut app, &[Action::Back]);
        assert_eq!((app.market.search.is_none(), app.sale().len()), (true, 3));
        app.market.look_for("nothing".into());
        app.tend_market(0.1, &Worker::default());
        app.answer_search(Err("No net.".into()));
        assert_eq!((app.market_words().1, app.market_way_out()), ("No net.".to_owned(), "Try again"));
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
        // Later the same button takes away the next one.
        act(&mut app, &[Action::Shelf]);
        app.tend_market(UNDO + 0.1, &Worker::default());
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
        app.hear_market(News::Gifts(Ok((vec![gift("Pie", 5), gift("Tart", 50)], None))));
        assert_eq!(app.market.words[1], Word { name: "Free now".into(), count: 2, kind: Kind::Free });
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
        app.hear_market(News::Pictures(vec![(1, Some("cake.jpg".into())), (2, None)]));
        let with = |app: &App| app.sale().iter().filter(|deal| deal.image.is_some()).count();
        assert_eq!(with(&app), 1);
        // They stay when the row is put together again.
        app.sort_market(true);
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
