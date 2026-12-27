//! The page with everything about the price of one game: every place that sells it, whether now is a good time, and
//! a price to wait for. It opens on top of whatever screen it was asked for on, and goes back there.
use super::{Action, App, Stage, Trailer};
use crate::{
    aside::{Phase, Trip},
    friends::Friends,
    sound::Cue,
    worker::{Msg, Worker},
};
use bevy::prelude::*;
use onlauncher_core::{
    Deal, Details, Game, LaunchTarget, Source,
    history::Date,
    meta::{
        self,
        deals::{
            self, KEY_SITES_NOTE, Mine, Money, Notice, Prices, Set, Shops, Wish, Wishes,
            shops::{self, By, Works, same_shop},
        },
        trailer::ffmpeg,
    },
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

pub enum News {
    Wishes(Wishes),
    /// The number of the page that asked comes with every answer.
    Prices(u64, Result<Box<Prices>, String>),
    /// What shops ask for a key. None if the source does not have the game.
    Shops(u64, Result<Option<Box<Shops>>, String>),
    Details(u64, Result<Box<Details>, String>),
    /// The bundles of Steam it is in, weighed against buying apart.
    Sets(u64, Vec<Set>),
    /// What a quiet look at the stores brought, and the wishes it left behind.
    Checked(Vec<Notice>, Wishes),
}

#[derive(Default)]
pub struct Shop {
    /// None until they are read.
    pub wishes: Option<Wishes>,
    pub sheet: Option<Sheet>,
    /// A script brings the prices, so nobody is asked.
    pub made_up: bool,
    /// Counts the pages, so that late answers can be told apart.
    opened: u64,
    /// The page that is open now, for those who are about to ask something for it.
    open: Arc<AtomicU64>,
    notices: VecDeque<String>,
    /// The offer that was opened last, which may have been bought.
    visited: Option<Deal>,
    /// The game in the library that went under the wished price, and that price.
    tagged: Option<(String, Money)>,
    /// Seconds since the last time it was asked whether a look is due.
    age: f32,
}

/// The buttons, from left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Buy {
    Open,
    Wish,
    Target,
    Trailer,
    /// Only after the page of a store was opened.
    Bought,
    /// Goes from the prices so far to what the game is about, and back.
    More,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Buttons,
    Shops,
    Chart,
}

/// What stands on the right side.
#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    Shop(Offer),
    /// Starts a group, and says what to know about it.
    Head(&'static str, &'static str),
    Note(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub name: String,
    pub note: String,
    /// What people give the shop, such as "4.4" out of 5.
    pub score: Option<String>,
    /// A second line below the note.
    pub hint: String,
    /// "about" or "from" goes in front of it.
    pub before: &'static str,
    /// None where nobody gives the price, so there is only a page to open.
    pub price: Option<String>,
    pub saving: u32,
    pub url: String,
}

pub struct Sheet {
    pub number: u64,
    pub title: String,
    pub appid: Option<u32>,
    /// What was known when it opened.
    pub deal: Deal,
    /// Art of a game in the library, and the id it is known by to the backdrop.
    pub game: Option<(String, Option<PathBuf>)>,
    pub logo: Option<PathBuf>,
    /// None until they are there.
    pub prices: Option<Result<Box<Prices>, String>>,
    /// Prices of keys. None until they are there.
    pub shops: Option<Result<Option<Box<Shops>>, String>>,
    /// Somebody was asked for them.
    asks_shops: bool,
    /// The cheapest key, when it costs less than every official offer, and the code for it.
    pub key: Option<(Deal, Option<String>)>,
    pub details: Option<Box<Details>>,
    pub sets: Vec<Set>,
    pub list: Vec<Entry>,
    /// The offer whose page was opened, when it saves something here.
    visited: Option<Deal>,
    /// It was bought, and this was its place on the wishlist.
    pub bought: Option<Option<(usize, Wish)>>,
    pub part: Part,
    pub button: usize,
    /// Counts only what can be opened.
    pub row: usize,
    /// What is chosen on the chart.
    pub point: usize,
    /// The wished price while it is being changed.
    pub wished: Option<Money>,
    /// It says what the game is about, not what it has cost.
    pub about: bool,
    /// Something was pressed without a pointer.
    pub tap: bool,
    pub since: f32,
}

/// A line of prices says something after so many seconds.
const CHART: u64 = 7 * 24 * 60 * 60;

impl Sheet {
    pub fn known(&self) -> Option<&Prices> {
        self.prices.as_ref()?.as_ref().ok().map(|prices| &**prices)
    }

    /// The best offer of all.
    pub fn best(&self) -> Option<&Deal> {
        self.key.as_ref().map(|(deal, _)| deal).or(self.official())
    }

    /// The best official offer: one that can be paid here, else the best from the United States.
    pub fn official(&self) -> Option<&Deal> {
        let known = self.known().and_then(|prices| prices.best().or(prices.offers.first()));
        let first = Some(&self.deal).filter(|deal| !deal.url.is_empty() && !deal.currency.is_empty());
        if self.known().is_some() { known } else { first }
    }

    pub fn offers(&self) -> impl Iterator<Item = &Offer> {
        self.list.iter().filter_map(|entry| if let Entry::Shop(offer) = entry { Some(offer) } else { None })
    }

    /// The keys that were found, if any.
    pub fn found(&self) -> Option<&Shops> {
        self.shops.as_ref()?.as_ref().ok()?.as_deref()
    }

    /// Finds out whether a key is the cheapest way to have the game. Prices in another currency never are.
    fn weigh(&mut self) {
        let official = self.official().filter(|deal| !deal.us_only).cloned();
        let first = self.found().and_then(|shops| shops.keys.iter().find(|key| key.about.is_none())).cloned();
        self.key = first
            .filter(|_| self.prices.is_some())
            .filter(|key| official.as_ref().is_none_or(|deal| key.price < deal.now()))
            .map(|key| {
                let price = key.price.units();
                let normal = official.map_or(price, |deal| deal.normal_price.max(deal.price));
                let deal = Deal {
                    title: self.title.clone(),
                    steam_appid: self.appid,
                    store: key.shop,
                    price,
                    normal_price: normal,
                    savings_percent: saving(price, normal),
                    currency: key.price.currency,
                    url: key.url,
                    ..Deal::default()
                };
                (deal, key.code)
            });
    }

    pub fn has_chart(&self) -> bool {
        let Some(points) = self.known().map(|prices| &prices.history.points) else { return false };
        points.first().zip(points.last()).is_some_and(|(first, last)| last.until.saturating_sub(first.from) >= CHART)
    }

    /// The chart is what is shown at the bottom.
    pub fn charts(&self) -> bool {
        self.has_chart() && !self.about
    }

    /// Prices are only watched on Steam, in the currency that is paid there.
    fn local(&self) -> Option<Money> {
        self.appid?;
        let best = self.official().filter(|deal| !deal.us_only && deal.price > 0.0)?;
        Some(best.now())
    }

    pub fn buttons(&self) -> Vec<Buy> {
        let details = self.details.as_ref();
        [
            self.best().map(|_| Buy::Open),
            Some(Buy::Wish),
            self.local().map(|_| Buy::Target),
            details.filter(|details| details.trailer.is_some() || details.trailer_url.is_some()).map(|_| Buy::Trailer),
            details.filter(|_| self.has_chart()).map(|_| Buy::More),
            // Last, so that no other button moves.
            self.visited.as_ref().map(|_| Buy::Bought),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The button in focus.
    pub fn focused(&self) -> Option<Buy> {
        (self.part == Part::Buttons).then(|| self.buttons().get(self.button).copied()).flatten()
    }

    fn focus(&mut self, button: Buy) {
        if let Some(at) = self.buttons().iter().position(|one| *one == button) {
            (self.part, self.button) = (Part::Buttons, at);
        }
    }
}

fn saving(price: f32, normal: f32) -> u32 {
    if normal > price { ((1.0 - price / normal) * 100.0).floor() as u32 } else { 0 }
}

/// A key or a gift. `normal` is the full price in the same currency.
fn key_offer(offer: &shops::Offer, gift: bool, normal: f32) -> Offer {
    let platform = crate::words::name(&offer.platform);
    let note = match (&offer.works, gift) {
        (Works::Everywhere, false) => format!("{platform} key, worldwide"),
        (Works::Europe, false) => format!("{platform} key for Europe"),
        (Works::In(place), false) => format!("{platform} key: {place}"),
        (Works::Everywhere, true) => "Gift, worldwide".into(),
        (Works::Europe, true) => "Gift for Europe".into(),
        (Works::In(place), true) => format!("Gift: {place}"),
    };
    let code = offer.code.as_ref().map(|code| crate::words::name(code));
    let hint = match (code, offer.by) {
        (Some(code), None) => format!("Code {code}"),
        (Some(code), Some(By::Card)) => format!("Code {code}, by card"),
        (Some(code), Some(By::PayPal)) => format!("Code {code}, with PayPal"),
        (None, _) if offer.official => "Official shop".into(),
        (None, Some(By::Card)) => "Pay by card".into(),
        (None, Some(By::PayPal)) => "Pay with PayPal".into(),
        (None, None) => String::new(),
    };
    let price = offer.about.as_ref().unwrap_or(&offer.price);
    Offer {
        name: offer.shop.clone(),
        // The real price goes first where the big one is only about right.
        note: if offer.about.is_some() { format!("{} there", offer.price) } else { note },
        score: offer.score.map(|score| format!("{score:.1}")),
        hint,
        before: if offer.about.is_some() { "about" } else { "" },
        price: Some(price.to_string()),
        saving: if offer.about.is_some() { 0 } else { saving(offer.price.units(), normal) },
        url: offer.url.clone(),
    }
}

/// Official offers and keys in one list, cheapest first. What is only about right comes last.
fn priced(prices: &Prices, shops: Option<&Shops>) -> Vec<Entry> {
    let keys = || shops.into_iter().flat_map(|shops| &shops.keys);
    let normal = prices.best().map_or(0.0, |deal| deal.normal_price);
    let (mut real, mut rough) = (vec![], vec![]);
    for deal in &prices.offers {
        let until = deal.ends.map(|ends| format!("until {}", deals::day(ends)));
        let (note, before, price) = match &deal.about {
            Some(about) if deal.us_only => (format!("{} in the US", deal.now()), "about", about.to_string()),
            _ if deal.us_only => ("US price".into(), "", deal.now().to_string()),
            _ => (until.unwrap_or_default(), "", deal.now().to_string()),
        };
        let offer = Offer {
            name: deal.store.clone(),
            note,
            score: None,
            hint: String::new(),
            before,
            price: Some(price),
            saving: deal.savings_percent,
            url: deal.url.clone(),
        };
        // What a shop asks here is better than what it asks in the United States.
        let better = keys().any(|key| key.about.is_none() && same_shop(&key.shop, &deal.store));
        match deal.us_only {
            true if !better => rough.push((deal.about.as_ref().map_or(u64::MAX, |about| about.cents), offer)),
            true => {}
            false => real.push((deal.now().cents, offer)),
        }
    }
    for key in keys() {
        if prices.offers.iter().any(|deal| !deal.us_only && same_shop(&key.shop, &deal.store)) {
            continue;
        }
        let list = if key.about.is_some() { &mut rough } else { &mut real };
        list.push((key.about.as_ref().unwrap_or(&key.price).cents, key_offer(key, false, normal)));
    }
    real.sort_by_key(|(cents, _)| *cents);
    rough.sort_by_key(|(cents, _)| *cents);
    real.into_iter().chain(rough).map(|(_, offer)| Entry::Shop(offer)).collect()
}

/// Gifts and larger editions, each in a group of their own.
fn more_keys(shops: &Shops, normal: f32) -> Vec<Entry> {
    /// More than these are never the better choice.
    const MOST: usize = 4;
    let mut list = vec![];
    if !shops.gifts.is_empty() {
        list.push(Entry::Head("Gifts", "Not a key: a seller adds you on Steam and sends you the game there."));
        list.extend(shops.gifts.iter().take(MOST).map(|gift| Entry::Shop(key_offer(gift, true, normal))));
    }
    if !shops.editions.is_empty() {
        list.push(Entry::Head("Keys for other editions", "The cheapest shop for each."));
        list.extend(shops.editions.iter().take(MOST).map(|key| {
            let offer = key_offer(key, false, 0.0);
            let name = key.edition.clone().unwrap_or_default();
            Entry::Shop(Offer {
                name,
                note: format!("{} key from {}", crate::words::name(&key.platform), crate::words::name(&key.shop)),
                ..offer
            })
        }));
    }
    list
}

/// What to say about the prices of keys.
fn about_keys(shops: &Result<Option<Box<Shops>>, String>) -> String {
    match shops {
        Err(problem) => problem.clone(),
        Ok(None) => "No key prices found for this game on AllKeyShop.".into(),
        Ok(Some(shops)) if shops.keys.is_empty() => "No shop on AllKeyShop has a key that works here right now.".into(),
        Ok(Some(shops)) => {
            let from =
                format!("Prices of keys come from AllKeyShop, {}, with all fees.", deals::age(shops.seen, now()));
            format!("{from} They change often. Most key shops are resellers and decide about refunds themselves.")
        }
    }
}

/// Everything there is to open, best first, and what has to be said about it.
fn entries(prices: &Prices, sheet: &Sheet, mine: &Mine) -> Vec<Entry> {
    let (title, appid) = (sheet.title.as_str(), sheet.appid);
    let shop = |name: &str, note: String, before, price: Option<String>, url: &str| {
        Entry::Shop(Offer {
            name: name.into(),
            note,
            score: None,
            hint: String::new(),
            before,
            price,
            saving: 0,
            url: url.into(),
        })
    };
    let found = sheet.found();
    let mut list = priced(prices, found);
    match &sheet.shops {
        Some(shops) => list.push(Entry::Note(about_keys(shops))),
        None if sheet.asks_shops => list.push(Entry::Note("Asking key shops…".into())),
        None => {}
    }
    list.extend(
        found.into_iter().flat_map(|shops| more_keys(shops, prices.best().map_or(0.0, |deal| deal.normal_price))),
    );
    for bundle in &prices.bundles {
        let price = bundle.tiers.first().map(|tier| tier.price.to_string());
        let until = bundle.ends.map(|ends| format!(", until {}", deals::day(ends))).unwrap_or_default();
        let new = match bundle.new_games(mine).first() {
            Some((new, _)) if bundle.tiers[0].games.len() > *new => format!(", {new} new to you"),
            _ => String::new(),
        };
        list.push(shop(&bundle.shop, format!("In a bundle{new}{until}"), "from", price, &bundle.url));
    }
    let links = prices
        .links
        .iter()
        .filter(|link| !found.is_some_and(|shops| shops.keys.iter().any(|key| same_shop(&key.shop, link.name))));
    list.extend(links.map(|link| shop(link.name, "Look for the price there".into(), "", None, &link.url)));
    for page in deals::bundle_pages() {
        list.push(shop(page.name, "Bundles of today".into(), "", None, &page.url));
    }
    list.extend(choices(prices, title, appid, &sheet.sets));
    if let Some(sites) = &prices.key_sites {
        if let Some((price, page)) = sites.best.as_ref().zip(sites.page.as_ref()) {
            list.push(Entry::Head("Key sites", KEY_SITES_NOTE));
            list.push(shop("GG.deals", "Lowest on key sites".into(), "from", Some(price.to_string()), page));
        }
        list.extend(sites.problem.clone().map(Entry::Note));
    }
    let seen = prices
        .offers
        .iter()
        .filter_map(|deal| deal.seen)
        .min()
        .map(|seen| format!("Prices are from {}.", deals::age(seen, now())));
    let abroad = prices.offers.iter().any(|deal| deal.us_only).then(|| "US prices come from CheapShark.".to_owned());
    // The advice may have said it already.
    let sale = deals::running(Date::today()).or_else(|| deals::next_sale(Date::today())).filter(|_| appid.is_some());
    let sale = sale.filter(|sale| prices.advice.as_ref().is_none_or(|advice| !advice.reason.contains(sale.name)));
    let sale = sale.map(|sale| format!("The {}.", sale.words()));
    let words: Vec<String> =
        [sale, seen, abroad, prices.rates_note.clone(), prices.problem.clone()].into_iter().flatten().collect();
    list.extend((!words.is_empty()).then(|| Entry::Note(words.join(" "))));
    list
}

/// Larger editions and bundles of the same store.
fn choices(prices: &Prices, title: &str, appid: Option<u32>, sets: &[Set]) -> Vec<Entry> {
    /// More than these is a wall of names.
    const MOST: usize = 5;
    let Some(appid) = appid else { return vec![] };
    let plain = |name: &str| name.trim().eq_ignore_ascii_case(title.trim());
    let more = prices
        .choices
        .iter()
        .filter(|choice| !choice.title.is_empty() && (choice.bundle.is_some() || !plain(&choice.title)));
    let mut offers: Vec<Entry> = more
        .take(MOST)
        .map(|choice| {
            let page = choice.bundle.map(|id| format!("https://store.steampowered.com/bundle/{id}/"));
            let url = page.unwrap_or_else(|| format!("https://store.steampowered.com/app/{appid}/"));
            let note = match sets.iter().find(|set| set.url == url) {
                Some(set) => set.note(),
                None if choice.bundle.is_some() && choice.games > 1 => format!("Bundle of {} on Steam", choice.games),
                None if choice.bundle.is_some() => "Bundle on Steam".into(),
                None => "On Steam".into(),
            };
            let (price, saving) = (Some(choice.price.now.to_string()), choice.price.percent);
            Entry::Shop(Offer {
                name: choice.title.clone(),
                note,
                score: None,
                hint: String::new(),
                before: "",
                price,
                saving,
                url,
            })
        })
        .collect();
    if !offers.is_empty() {
        offers.insert(0, Entry::Head("Editions and bundles", "More than the plain game, on Steam."));
    }
    offers
}

/// How far one press takes the wished price, in hundredths. Some currencies have far larger numbers.
fn step(normal: u64) -> u64 {
    match normal {
        ..15_000 => 100,
        15_000..150_000 => 1_000,
        _ => 10_000,
    }
}

impl App {
    /// Reads the wishes, once.
    pub fn read_wishes(&mut self, worker: &Worker) {
        if self.shop.wishes.is_none() && !cfg!(test) {
            worker.run(|| Msg::Shop(News::Wishes(Wishes::load())));
        }
    }

    pub fn open_prices(&mut self, deal: Deal, worker: &Worker) {
        self.read_wishes(worker);
        self.shop.opened += 1;
        let (number, title, appid) = (self.shop.opened, deal.title.clone(), deal.steam_appid);
        self.saw_news(&title, appid);
        self.shop.sheet = Some(Sheet {
            number,
            title: title.clone(),
            appid,
            deal,
            game: None,
            logo: None,
            prices: None,
            shops: None,
            asks_shops: false,
            key: None,
            details: None,
            sets: vec![],
            list: vec![],
            visited: None,
            bought: None,
            part: Part::Buttons,
            button: 0,
            row: 0,
            point: 0,
            wished: None,
            about: false,
            tap: false,
            since: 0.0,
        });
        if let Some(sheet) = &mut self.shop.sheet {
            sheet.visited =
                self.shop.visited.clone().filter(|deal| deal.title == sheet.title && deal.steam_appid == appid);
        }
        // Tests ask nobody.
        if cfg!(test) {
            return;
        }
        let config = self.config.clone();
        let name = title.clone();
        self.shop.open.store(number, Ordering::Relaxed);
        self.ask_shops(number, title.clone(), appid, worker);
        if !self.shop.made_up {
            worker.run(move || Msg::Shop(News::Prices(number, deals::prices_of(&name, appid, &config).map(Box::new))));
        }
        if let Some(appid) = appid {
            worker.run(move || Msg::Shop(News::Details(number, meta::details(&stranger(title, appid)).map(Box::new))));
            let (config, owned) = (self.config.clone(), Mine::games(&self.games));
            if !self.shop.made_up {
                worker.run(move || {
                    Msg::Shop(News::Sets(
                        number,
                        deals::sets_with(appid, owned.steam_ids(), &config).unwrap_or_default(),
                    ))
                });
            }
        }
    }

    /// Asks what a key costs, for the page that is open and for no other game.
    fn ask_shops(&mut self, number: u64, title: String, appid: Option<u32>, worker: &Worker) {
        let Some(sheet) = self.shop.sheet.as_mut().filter(|_| !self.config.hide_key_sites && !self.shop.made_up) else {
            return;
        };
        sheet.asks_shops = true;
        let (config, open) = (self.config.clone(), self.shop.open.clone());
        worker.run(move || {
            let shops = deals::shops_of(&title, appid, &config, || open.load(Ordering::Relaxed) == number);
            Msg::Shop(News::Shops(number, shops.map(|shops| shops.map(Box::new))))
        });
    }

    /// The prices of the selected game.
    pub(super) fn open_own_prices(&mut self, worker: &Worker) {
        let Some(game) = self.game().cloned() else { return };
        let known = self.offers(&game).first().cloned().unwrap_or_default();
        let deal = Deal {
            title: game.original_title().to_owned(),
            steam_appid: game.steam_appid.or(known.steam_appid),
            image: self.cover(&game),
            ..known
        };
        self.open_prices(deal, worker);
        let (hero, logo) = (self.hero(&game), self.logo(&game));
        if let Some(sheet) = &mut self.shop.sheet {
            (sheet.game, sheet.logo) = (Some((game.id, hero)), logo);
        }
    }

    pub fn close_prices(&mut self) {
        if self.shop.sheet.take().is_some() {
            self.shop.open.store(0, Ordering::Relaxed);
            self.trailer = None;
            self.touch();
        }
    }

    pub fn hear_shop(&mut self, news: News) {
        let shop = &mut self.shop;
        match news {
            News::Wishes(wishes) => {
                shop.wishes.get_or_insert(wishes);
                self.sort_market(false);
            }
            News::Prices(number, prices) => {
                let Some(sheet) = shop.sheet.as_mut().filter(|sheet| sheet.number == number) else { return };
                let focus = sheet.focused();
                // Without prices there are still places to look.
                sheet.point = prices.as_ref().map_or(0, |prices| prices.history.points.len().saturating_sub(1));
                sheet.prices = Some(prices);
                sheet.weigh();
                focus.into_iter().for_each(|button| sheet.focus(button));
                self.list_shops();
            }
            News::Shops(number, shops) => {
                let Some(sheet) = shop.sheet.as_mut().filter(|sheet| sheet.number == number) else { return };
                let focus = sheet.focused();
                sheet.shops = Some(shops);
                sheet.weigh();
                focus.into_iter().for_each(|button| sheet.focus(button));
                self.list_shops();
                self.tell_wished_key();
            }
            News::Sets(number, sets) => {
                let Some(sheet) = shop.sheet.as_mut().filter(|sheet| sheet.number == number) else { return };
                sheet.sets = sets;
                self.list_shops();
            }
            News::Details(number, details) => {
                let Some(sheet) = shop.sheet.as_mut().filter(|sheet| sheet.number == number) else { return };
                sheet.details = details.ok();
            }
            News::Checked(notices, checked) => {
                shop.notices.extend(notices.iter().map(Notice::words));
                for notice in &notices {
                    if let Notice::Under { title, steam_appid, price } = notice
                        && let Some(wish) = shop
                            .wishes
                            .iter_mut()
                            .flat_map(|wishes| &mut wishes.list)
                            .find(|wish| wish.is(title, Some(*steam_appid)))
                    {
                        wish.news = Some((price.clone(), now()));
                    }
                }
                // Only this is changed by a look. The user may have changed the rest in the meantime.
                for wish in shop.wishes.iter_mut().flat_map(|wishes| &mut wishes.list) {
                    if let Some(now) = checked.find(&wish.title, wish.steam_appid) {
                        wish.waiting = now.waiting;
                    }
                }
                if notices.iter().any(|notice| matches!(notice, Notice::Under { .. })) {
                    self.keep_wishes();
                }
            }
        }
    }

    /// Works out what stands on the right side.
    fn list_shops(&mut self) {
        let mine = Mine::games(&self.games);
        let Some(sheet) = &mut self.shop.sheet else { return };
        let list = match &sheet.prices {
            None => return,
            Some(Ok(prices)) => entries(prices, sheet, &mine),
            Some(Err(_)) => entries(&deals::places(&sheet.title), sheet, &mine),
        };
        // Whoever looks at a shop still does when others come in above it.
        let url = sheet.offers().nth(sheet.row).filter(|_| sheet.part == Part::Shops).map(|offer| offer.url.clone());
        sheet.list = list;
        sheet.row = url.and_then(|url| sheet.offers().position(|offer| offer.url == url)).unwrap_or(sheet.row);
    }

    /// The look in the background asks Steam alone, so this is said when the page is opened.
    fn tell_wished_key(&mut self) {
        let Some(sheet) = &self.shop.sheet else { return };
        let target = self.wish(&sheet.title, sheet.appid).and_then(|wish| wish.target.as_ref());
        let key = sheet.key.as_ref().map(|(deal, _)| (deal.now(), crate::words::name(&deal.store)));
        if let (Some(target), Some((price, store))) = (target, key)
            && price <= *target
        {
            let words = format!("{store} has it for {price}. You wished for {target}");
            self.say(words);
        }
    }

    /// Whoever looks at a game knows its price.
    pub(super) fn saw_news(&mut self, title: &str, appid: Option<u32>) {
        let mut list = self.shop.wishes.iter_mut().flat_map(|wishes| &mut wishes.list);
        if list.find(|wish| wish.is(title, appid)).is_some_and(|wish| wish.news.take().is_some()) {
            self.keep_wishes();
        }
    }

    /// "€6.24 now", for one game at a time. A price from yesterday may be gone.
    fn tag_news(&mut self) {
        const FRESH: u64 = 24 * 60 * 60;
        let time = now();
        let wishes = self.shop.wishes.iter().flat_map(|wishes| &wishes.list);
        let news = wishes.filter_map(|wish| {
            Some((wish, wish.news.as_ref().filter(|(_, seen)| time.saturating_sub(*seen) < FRESH)?))
        });
        let tagged = news.into_iter().find_map(|(wish, (price, _))| {
            let game = self.games.iter().find(|game| wish.is(game.original_title(), game.steam_appid))?;
            Some((game.id.clone(), price.clone()))
        });
        if tagged != self.shop.tagged {
            self.shop.tagged = tagged;
            self.touch();
        }
    }

    /// What is new about the price of this game.
    pub(super) fn price_news(&self, game: &Game) -> Option<String> {
        self.shop.tagged.as_ref().filter(|(id, _)| *id == game.id).map(|(_, price)| format!("{price} now"))
    }

    /// What the user has saved so far, by their own word.
    pub fn saved(&self) -> Option<String> {
        let sums = self.shop.wishes.as_ref()?.saved();
        // Amounts in several currencies are never added up.
        (!sums.is_empty()).then(|| sums.iter().map(Money::to_string).collect::<Vec<_>>().join(" and "))
    }

    /// Whether the game is on the wishlist, and the price to wait for.
    pub fn wish(&self, title: &str, appid: Option<u32>) -> Option<&deals::Wish> {
        self.shop.wishes.as_ref()?.find(title, appid)
    }

    pub(super) fn keep_wishes(&mut self) {
        if cfg!(test) {
            return;
        }
        if let Some(Err(error)) = self.shop.wishes.as_ref().map(Wishes::save) {
            self.fail(format!("Couldn't save your wishlist: {error}"));
        }
    }

    pub fn toggle_wish(&mut self, title: &str, appid: Option<u32>) {
        let Some(wishes) = &mut self.shop.wishes else { return };
        let gone = wishes.remove(title, appid).is_some();
        if !gone && !wishes.add(title, appid) {
            return self.fail("The wishlist is full");
        }
        self.cue = Some(Cue::Shelf);
        self.say(format!("{} is {} your wishlist", crate::words::name(title), if gone { "off" } else { "on" }));
        self.keep_wishes();
    }

    pub(super) fn act_prices(&mut self, action: Action) {
        if self.trailer.is_some() {
            return self.act_film(action);
        }
        let Some(sheet) = &mut self.shop.sheet else { return };
        if sheet.wished.is_some() {
            return self.act_target(action);
        }
        let (buttons, rows) = (sheet.buttons(), sheet.offers().count());
        sheet.button = sheet.button.min(buttons.len() - 1);
        let points = sheet.known().map_or(0, |prices| prices.history.points.len());
        match (action, sheet.part) {
            (Action::Back, Part::Buttons) => self.close_prices(),
            (Action::Back, _) => sheet.part = Part::Buttons,
            (Action::Left, Part::Buttons) if sheet.button == 0 => self.menu = true,
            (Action::Left, Part::Buttons) => sheet.button -= 1,
            (Action::Left, Part::Shops) => sheet.part = Part::Buttons,
            (Action::Right, Part::Buttons) if sheet.button + 1 < buttons.len() => sheet.button += 1,
            (Action::Right, Part::Buttons) if rows > 0 => sheet.part = Part::Shops,
            (Action::Up, Part::Shops) => sheet.row = sheet.row.saturating_sub(1),
            (Action::Down, Part::Shops) => sheet.row = (sheet.row + 1).min(rows.saturating_sub(1)),
            (Action::Down, Part::Buttons) if sheet.charts() => sheet.part = Part::Chart,
            (Action::Up, Part::Chart) => sheet.part = Part::Buttons,
            (Action::Left, Part::Chart) => sheet.point = sheet.point.saturating_sub(1),
            (Action::Right, Part::Chart) if sheet.point + 1 < points => sheet.point += 1,
            (Action::Right, Part::Chart) if rows > 0 => sheet.part = Part::Shops,
            (Action::PageStep(way), _) if rows > 0 => {
                let at =
                    if sheet.part == Part::Shops { sheet.row.saturating_add_signed(way as isize) } else { sheet.row };
                (sheet.part, sheet.row) = (Part::Shops, at.min(rows - 1));
            }
            (Action::Pick(row), _) if row < rows => {
                (sheet.part, sheet.row) = (Part::Shops, row);
                self.open_offer();
            }
            (Action::Accept, Part::Shops) => {
                sheet.tap = true;
                self.open_offer();
            }
            (Action::Side(at), _) if at < buttons.len() => {
                (sheet.part, sheet.button) = (Part::Buttons, at);
                self.push(buttons[at]);
            }
            (Action::Accept, Part::Buttons) => {
                sheet.tap = true;
                let button = buttons[sheet.button];
                self.push(button);
            }
            (Action::Shelf, _) => {
                sheet.focus(Buy::Wish);
                self.push(Buy::Wish);
            }
            (Action::Trailer, _) if buttons.contains(&Buy::Target) => {
                sheet.focus(Buy::Target);
                self.push(Buy::Target);
            }
            _ => {}
        }
    }

    fn open_offer(&mut self) {
        let url = self.shop.sheet.as_ref().and_then(|sheet| Some(sheet.offers().nth(sheet.row)?.url.clone()));
        let Some(url) = url else { return };
        let offers = self.shop.sheet.as_ref().and_then(Sheet::known).map(|prices| &prices.offers);
        let key = self.shop.sheet.as_ref().and_then(|sheet| sheet.key.as_ref()).map(|(deal, _)| deal);
        let deal = offers.into_iter().flatten().chain(key).find(|deal| deal.url == url).cloned();
        self.visit_store(deal);
        self.open_url(&url);
    }

    /// Remembers what may be bought now. An American price is not what is paid here.
    fn visit_store(&mut self, deal: Option<Deal>) {
        let Some(sheet) = &mut self.shop.sheet else { return };
        if let Some(deal) =
            deal.filter(|deal| !deal.us_only && deal.normal_price > deal.price && sheet.bought.is_none())
        {
            let deal = Deal { title: sheet.title.clone(), steam_appid: sheet.appid, ..deal };
            sheet.visited = Some(deal.clone());
            self.shop.visited = Some(deal);
        }
    }

    /// Says that the game was bought at the price that was opened, or takes that back.
    fn press_bought(&mut self) {
        let shop = &mut self.shop;
        let (Some(sheet), Some(wishes)) = (&mut shop.sheet, &mut shop.wishes) else { return };
        let Some(deal) = sheet.visited.clone() else { return };
        let words = match sheet.bought.take() {
            Some(wish) => {
                wishes.unbuy(&deal);
                wish.into_iter().for_each(|wish| wishes.put_back(wish));
                shop.visited = Some(deal);
                "Taken back".to_owned()
            }
            None => {
                let before = (deal.normal_price * 100.0).round() as u64;
                sheet.bought = Some(wishes.buy(&deal));
                shop.visited = None;
                format!(
                    "{} saved. The sum is on your own page",
                    Money::new(before.saturating_sub(deal.now().cents), &deal.currency)
                )
            }
        };
        self.cue = Some(Cue::Toggle);
        self.say(words);
        self.keep_wishes();
        self.sort_market(false);
    }

    fn push(&mut self, button: Buy) {
        let Some(sheet) = &mut self.shop.sheet else { return };
        match button {
            Buy::Open => {
                let Some(deal) = sheet.best().cloned() else { return };
                self.visit_store(Some(deal.clone()));
                self.open_url(&deal.url);
            }
            Buy::Wish => {
                let (title, appid) = (sheet.title.clone(), sheet.appid);
                self.toggle_wish(&title, appid);
            }
            Buy::Target => {
                let Some(price) = sheet.local() else { return };
                let wish = self.shop.wishes.as_ref().and_then(|wishes| wishes.find(&sheet.title, sheet.appid));
                let before =
                    wish.and_then(|wish| wish.target.clone()).filter(|target| target.currency == price.currency);
                // A quarter less than now, in round numbers.
                let step = step(price.cents);
                let usual = Money { cents: (price.cents * 3 / 4 / step).max(1) * step, ..price };
                sheet.wished = Some(before.unwrap_or(usual));
                self.cue = Some(Cue::Choose);
            }
            Buy::Trailer => self.show_film(ffmpeg().is_some()),
            Buy::Bought => self.press_bought(),
            Buy::More => {
                sheet.about = !sheet.about;
                self.cue = Some(Cue::Choose);
            }
        }
    }

    /// While the wished price is being changed.
    fn act_target(&mut self, action: Action) {
        let Some(sheet) = &mut self.shop.sheet else { return };
        let Some(wished) = &mut sheet.wished else { return };
        let normal = (sheet.deal.normal_price * 100.0) as u64;
        let step = step(normal.max(wished.cents));
        let most = normal.max(wished.cents).max(step);
        let mut change = |by: i64| {
            let next = wished.cents.saturating_add_signed(by * step as i64).clamp(step, most);
            self.cue = Some(if next == wished.cents { Cue::Edge } else { Cue::Move });
            wished.cents = next;
        };
        match action {
            Action::Left => change(-1),
            Action::Right => change(1),
            Action::Up => change(5),
            Action::Down => change(-5),
            Action::Accept | Action::Shelf | Action::Side(_) => {
                let target = sheet.wished.take().filter(|_| action != Action::Shelf);
                let (title, appid) = (sheet.title.clone(), sheet.appid);
                if let Some(wishes) = &mut self.shop.wishes {
                    if target.is_some() || wishes.find(&title, appid).is_some() {
                        wishes.wait_for(&title, appid, target.clone());
                    }
                    self.cue = Some(Cue::Shelf);
                    self.say(match target {
                        Some(target) => format!("onlauncher tells you when it is {target} or less on Steam"),
                        None => "No wished price any more".into(),
                    });
                    self.keep_wishes();
                }
            }
            Action::Back => {
                sheet.wished = None;
                self.cue = Some(Cue::Back);
            }
            _ => {}
        }
    }

    fn show_film(&mut self, plays_here: bool) {
        let Some((number, details)) = self.shop.sheet.as_ref().and_then(|s| Some((s.number, s.details.as_ref()?)))
        else {
            return;
        };
        match (details.trailer.clone(), details.trailer_url.clone()) {
            (Some(address), _) if plays_here => self.trailer = Some(Trailer::new(film(number), address)),
            (_, Some(url)) => self.open_url(&url),
            _ => {}
        }
    }

    fn act_film(&mut self, action: Action) {
        let Some(trailer) = &mut self.trailer else { return };
        trailer.presses += 1;
        match action {
            Action::Back => self.trailer = None,
            Action::Accept | Action::Trailer if trailer.stage == Stage::Failed => {
                self.trailer = None;
                self.show_film(false);
            }
            Action::Accept | Action::Trailer => trailer.paused = !trailer.paused,
            _ => {}
        }
    }

    /// The trailer that plays belongs to this page.
    pub(super) fn is_film(&self, game: &str) -> bool {
        self.shop.sheet.as_ref().is_some_and(|sheet| film(sheet.number) == game)
    }
}

fn film(number: u64) -> String {
    format!("prices:{number}")
}

/// A game that is not in the library, to ask about.
fn stranger(title: String, appid: u32) -> Game {
    Game {
        id: format!("deal:{appid}"),
        title,
        source: Source::Steam,
        platform: "PC".into(),
        launch: LaunchTarget::Uri(String::new()),
        install_dir: None,
        steam_appid: Some(appid),
        cover: None,
        hero: None,
        logo: None,
        playtime: None,
        last_played: None,
        original: None,
    }
}

impl App {
    /// Says something once nothing else is said, and the user is back from a game.
    pub fn say_later(&mut self, words: String) {
        self.shop.notices.push_back(words);
    }
}

/// Looks at the wishlist now and then, and says what is new, one thing at a time. Never while a game runs or
/// onlauncher has stepped aside.
pub fn tend(
    time: Res<Time>,
    trip: Res<Trip>,
    window: Option<Single<&Window>>,
    friends: Res<Friends>,
    worker: Res<Worker>,
    mut app: ResMut<App>,
    mut asked: Local<bool>,
) {
    /// Seconds from the start to the first look, and between two questions whether one is due.
    const FIRST: f32 = 60.0;
    const PAUSE: f32 = 300.0;
    let here = trip.phase == Phase::Home && app.playing.is_none() && window.is_some_and(|window| window.focused);
    let state = app.bypass_change_detection();
    if let Some(sheet) = &mut state.shop.sheet {
        sheet.since += time.delta_secs();
    }
    state.shop.age += time.delta_secs();
    if !here {
        return;
    }
    if !std::mem::replace(&mut *asked, true) {
        state.read_wishes(&worker);
    }
    state.tag_news();
    state.friends_play(friends.list.iter().filter_map(|friend| friend.playing.as_ref()?.steam_appid));
    state.tend_market(time.delta_secs(), &worker);
    if state.shop.age > FIRST && !scripted() {
        state.shop.age = FIRST - PAUSE;
        let config = state.config.clone();
        worker.run(move || {
            let notices = deals::check(&config).unwrap_or_default();
            Msg::Shop(News::Checked(notices, Wishes::load()))
        });
    }
    if state.toast.is_none()
        && !state.launching
        && !state.shop.notices.is_empty()
        && let Some(notice) = app.shop.notices.pop_front()
    {
        app.say(notice);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// A script takes pictures, and should not wait for the net.
fn scripted() -> bool {
    std::env::var_os("ONLAUNCHER_SHOTS").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Tab;
    use deals::{Advice, KeySites, Verdict};

    pub fn deal(store: &str, price: f32, us_only: bool) -> Deal {
        Deal {
            title: "Cake".into(),
            store: store.into(),
            price,
            normal_price: 20.0,
            currency: if us_only { "USD" } else { "EUR" }.into(),
            us_only,
            savings_percent: 50,
            steam_appid: Some(7),
            url: format!("https://{store}"),
            ..Deal::default()
        }
    }

    fn open(prices: Prices) -> App {
        let mut app = App {
            tab: Tab::Deals,
            config: Default::default(),
            deals: Some(Ok(vec![deal("Steam", 10.0, false)])),
            ..Default::default()
        };
        app.shop.wishes = Some(Wishes::default());
        app.act(Action::Accept, &Worker::default());
        app.hear_shop(News::Prices(1, Ok(Box::new(prices))));
        app
    }

    fn some() -> Prices {
        Prices {
            offers: vec![deal("Steam", 10.0, false), deal("GOG", 6.0, true)],
            key_sites: Some(KeySites {
                best: Some(Money::new(410, "EUR")),
                page: Some("https://gg".into()),
                ..KeySites::default()
            }),
            advice: Some(Advice { verdict: Verdict::Buy, reason: "It was never cheaper.".into() }),
            ..Prices::default()
        }
    }

    fn act(app: &mut App, actions: &[Action]) {
        actions.iter().for_each(|action| app.act(*action, &Worker::default()));
    }

    #[test]
    fn a_deal_opens_its_prices_and_back_returns_to_it() {
        let mut app = open(some());
        assert!(app.shop.sheet.is_some() && app.shop.sheet.as_ref().unwrap().focused() == Some(Buy::Open));
        assert_eq!(app.cue.take(), Some(Cue::Open));
        act(&mut app, &[Action::Back]);
        assert!(!app.shop.sheet.is_some() && app.tab == Tab::Deals && app.cue == Some(Cue::Back));
        act(&mut app, &[Action::Trailer, Action::TabStep(1)]);
        assert!(!app.shop.sheet.is_some() && app.tab == Tab::Add);
    }

    #[test]
    fn a_price_without_a_shop_stands_apart_and_never_wins() {
        let app = open(some());
        let sheet = app.shop.sheet.as_ref().unwrap();
        // Not the American price either, although its number is smaller.
        assert_eq!(sheet.best().unwrap().store, "Steam");
        let head = sheet.list.iter().position(|entry| matches!(entry, Entry::Head(..))).unwrap();
        let at = |name: &str| sheet.list.iter().position(|e| matches!(e, Entry::Shop(o) if o.name == name)).unwrap();
        assert!(at("Steam") < head && at("GOG") < head && at("GG.deals") > head);
        assert!(sheet.offers().find(|offer| offer.name == "GOG").unwrap().note.contains("US"));
    }

    fn key(shop: &str, cents: u64) -> shops::Offer {
        shops::Offer {
            shop: shop.into(),
            price: Money::new(cents, "EUR"),
            platform: "Steam".into(),
            url: format!("https://{shop}"),
            ..Default::default()
        }
    }

    fn names(app: &App) -> Vec<&str> {
        app.shop.sheet.as_ref().unwrap().offers().map(|offer| offer.name.as_str()).collect()
    }

    #[test]
    fn a_cheaper_key_is_the_best_price() {
        let mut app = open(Prices { offers: vec![deal("Steam", 10.0, false), deal("Fanatical", 6.0, true)], ..some() });
        app.shop.wishes.as_mut().unwrap().wait_for("Cake", Some(7), Some(Money::new(500, "EUR")));
        act(&mut app, &[Action::Right, Action::Right, Action::Right]);
        let keys = vec![
            shops::Offer { code: Some("CAKE".into()), ..key("K4G", 450) },
            key("Fanatical", 900),
            key("Gog", 1200),
        ];
        let gifts = vec![key("G2A", 100)];
        app.hear_shop(News::Shops(1, Ok(Some(Box::new(Shops { keys, gifts, ..Shops::default() })))));
        // The price that is paid here takes the place of the one from the United States, and a gift is no key.
        assert_eq!(names(&app)[..5], ["K4G", "Fanatical", "Steam", "Gog", "G2A"]);
        let sheet = app.shop.sheet.as_ref().unwrap();
        assert_eq!((sheet.best().unwrap().store.as_str(), sheet.best().unwrap().savings_percent), ("K4G", 77));
        // The shop that was in focus still is.
        assert_eq!((sheet.part, sheet.row), (Part::Shops, 2));
        assert!(app.toast.as_ref().is_some_and(|toast| format!("{toast:?}").contains("€4.50")));
        // The wished price is still about Steam.
        assert_eq!(sheet.local(), Some(Money::new(1000, "EUR")));
    }

    #[test]
    fn keys_never_win_unfairly() {
        let of = |keys| {
            let mut app = open(some());
            app.hear_shop(News::Shops(1, Ok(Some(Box::new(Shops { keys, ..Shops::default() })))));
            app.shop.sheet.unwrap().best().unwrap().store.clone()
        };
        assert_eq!(of(vec![key("K4G", 1000)]), "Steam");
        assert_eq!(of(vec![shops::Offer { about: Some(Money::new(900, "SEK")), ..key("K4G", 90) }]), "Steam");
        assert_eq!(of(vec![]), "Steam");
        for answer in [Ok(None), Err("AllKeyShop does not answer right now.".to_owned())] {
            let mut app = open(some());
            let before = names(&app).len();
            app.hear_shop(News::Shops(1, answer));
            assert_eq!(names(&app).len(), before);
            let notes = app
                .shop
                .sheet
                .as_ref()
                .unwrap()
                .list
                .iter()
                .filter(|entry| matches!(entry, Entry::Note(note) if note.contains("AllKeyShop")));
            assert_eq!(notes.count(), 1);
        }
    }

    #[test]
    fn hidden_key_shops_are_not_asked() {
        let mut app = open(some());
        app.config.hide_key_sites = true;
        app.ask_shops(1, "Cake".into(), Some(7), &Worker::default());
        assert!(!app.shop.sheet.as_ref().unwrap().asks_shops);
    }

    #[test]
    fn every_shop_can_be_reached() {
        let mut app = open(some());
        act(&mut app, &[Action::Right, Action::Right, Action::Right]);
        assert_eq!(app.shop.sheet.as_ref().unwrap().part, Part::Shops);
        act(&mut app, &[Action::Down; 30]);
        let sheet = app.shop.sheet.as_ref().unwrap();
        assert_eq!(sheet.row + 1, sheet.offers().count());
        act(&mut app, &[Action::Left]);
        assert_eq!(app.shop.sheet.as_ref().unwrap().focused(), Some(Buy::Target));
    }

    #[test]
    fn a_wished_price_puts_the_game_on_the_list() {
        let mut app = open(some());
        act(&mut app, &[Action::Trailer]);
        assert_eq!(app.shop.sheet.as_ref().unwrap().wished, Some(Money::new(700, "EUR")));
        act(&mut app, &[Action::Right, Action::Down, Action::Back]);
        assert!(app.wish("Cake", Some(7)).is_none());
        act(&mut app, &[Action::Accept, Action::Right, Action::Up, Action::Up, Action::Up, Action::Up]);
        // Never above the normal price, never nothing.
        assert_eq!(app.shop.sheet.as_ref().unwrap().wished, Some(Money::new(2000, "EUR")));
        act(&mut app, &[Action::Down, Action::Down, Action::Down, Action::Down, Action::Down, Action::Accept]);
        assert_eq!(app.wish("Cake", Some(7)).unwrap().target, Some(Money::new(100, "EUR")));
        act(&mut app, &[Action::Accept, Action::Shelf]);
        assert_eq!(app.wish("Cake", Some(7)).unwrap().target, None);
        act(&mut app, &[Action::Shelf]);
        assert!(app.wish("Cake", Some(7)).is_none());
    }

    #[test]
    fn editions_and_bundles_have_a_group_of_their_own() {
        let price =
            deals::Price { now: Money::new(1500, "EUR"), normal: Money::new(3000, "EUR"), percent: 50, ends: None };
        let choice =
            |title: &str, bundle, games| deals::Choice { title: title.into(), bundle, games, price: price.clone() };
        let choices = vec![choice("Cake", None, 1), choice("Cake Deluxe", None, 1), choice("All cakes", Some(9), 3)];
        let mut app = open(Prices { choices, ..some() });
        let names = |app: &App| -> Vec<(String, String)> {
            let offers = app.shop.sheet.as_ref().unwrap().offers();
            offers
                .filter(|offer| offer.url.contains("steampowered"))
                .map(|offer| (offer.name.clone(), offer.note.clone()))
                .collect()
        };
        let both =
            |note: &str| vec![("Cake Deluxe".to_owned(), "On Steam".to_owned()), ("All cakes".into(), note.into())];
        assert_eq!(names(&app), both("Bundle of 3 on Steam"));
        let money = |cents| Money::new(cents, "EUR");
        let url = "https://store.steampowered.com/bundle/9/".to_owned();
        let missing = vec!["Cake".into(), "Cake 2".into(), "Cake 3".into()];
        let set = Set {
            title: "All cakes".into(),
            url,
            price: money(1500),
            games: money(2400),
            everything: money(2400),
            missing,
            owned: 0,
        };
        app.hear_shop(News::Sets(1, vec![set.clone()]));
        assert_eq!(names(&app), both("3 games, €9.00 less than apart"));
        app.hear_shop(News::Sets(1, vec![Set { games: money(1200), ..set }]));
        assert_eq!(names(&app), both("3 games apart: only €12.00"));
    }

    #[test]
    fn only_what_was_bought_counts_as_saved() {
        let mut app = open(some());
        act(&mut app, &[Action::Shelf]);
        assert!(!app.shop.sheet.as_ref().unwrap().buttons().contains(&Buy::Bought));
        app.shop.sheet.as_mut().unwrap().focus(Buy::Open);
        act(&mut app, &[Action::Accept]);
        let at = app.shop.sheet.as_ref().unwrap().buttons().iter().position(|button| *button == Buy::Bought).unwrap();
        act(&mut app, &[Action::Side(at)]);
        assert!(app.wish("Cake", Some(7)).is_none() && app.saved().as_deref() == Some("€10.00"));
        // A second press takes it back, with the wish.
        act(&mut app, &[Action::Side(at)]);
        assert!(app.wish("Cake", Some(7)).is_some() && app.saved().is_none());
        // Dollars are not what is paid here.
        let mut app = open(some());
        act(&mut app, &[Action::Pick(1)]);
        assert!(!app.shop.sheet.as_ref().unwrap().buttons().contains(&Buy::Bought));
    }

    #[test]
    fn a_wished_price_is_told_once_at_home() {
        let mut app = open(some());
        act(&mut app, &[Action::Back]);
        app.games = vec![crate::state::tests::game("Cake", 0, 0), crate::state::tests::game("Tea", 0, 0)];
        let mut wishes = Wishes::default();
        for (title, id) in [("Bread", 3), ("Cake", 7), ("Tea", 8)] {
            wishes.add(title, Some(id));
        }
        app.shop.wishes = Some(wishes.clone());
        let under = |title: &str, steam_appid| Notice::Under {
            title: title.into(),
            steam_appid,
            price: Money::new(624, "EUR"),
        };
        app.hear_shop(News::Checked(vec![under("Bread", 3), under("Cake", 7), under("Tea", 8)], wishes));
        app.tag_news();
        let tags = |app: &App| [0, 1].map(|at| app.price_news(&app.games[at]));
        assert_eq!(tags(&app), [Some("€6.24 now".to_owned()), None]);
        app.saw_news("Cake", Some(7));
        app.tag_news();
        assert_eq!(tags(&app), [None, Some("€6.24 now".to_owned())]);
        // Nobody knows whether yesterday's price still holds.
        app.shop.wishes.as_mut().unwrap().list[2].news.as_mut().unwrap().1 -= 90_000;
        app.tag_news();
        assert_eq!(tags(&app), [None, None]);
    }

    #[test]
    fn late_and_failed_answers_do_no_harm() {
        let mut app = open(some());
        app.hear_shop(News::Prices(99, Err("late".into())));
        assert!(app.shop.sheet.as_ref().unwrap().known().is_some());
        app.hear_shop(News::Prices(1, Err("No internet".into())));
        let sheet = app.shop.sheet.as_ref().unwrap();
        // What was known when it opened is still there.
        assert_eq!((sheet.best().unwrap().store.as_str(), sheet.offers().count()), ("Steam", 3));
        act(
            &mut app,
            &[Action::Right, Action::Right, Action::Right, Action::Down, Action::PageStep(1), Action::Pick(3)],
        );
        let mut app = open(Prices::default());
        assert_eq!(app.shop.sheet.as_ref().unwrap().focused(), Some(Buy::Wish));
        act(&mut app, &[Action::Accept]);
        assert!(app.wish("Cake", Some(7)).is_some());
    }
}
