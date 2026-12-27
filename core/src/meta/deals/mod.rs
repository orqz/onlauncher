//! Everything about paying as little as possible: prices in many stores, whether now is a good
//! time, a wishlist, free games, bundles, and rows of deals worth a look.
//!
//! Where it comes from, and what may be done with it. Without any key:
//! - Steam's public store answers, in the user's own currency. Valve does not document them.
//! - CheapShark (<https://apidocs.cheapshark.com>) compares many stores and knows the lowest price
//!   ever, all for the United States. It is free as long as people reach the stores through its
//!   links, and it wants to be asked when the user looks for something, not in the background.
//! - Epic's public list of free games. It is not documented either.
//! - GamerPower (<https://www.gamerpower.com/api-read>) lists giveaways, for a visible link back.
//! - The European Central Bank's daily rates, to give a dollar price as "about" so many euros. The
//!   bank must be named as the source, and that the amount was worked out from its rate.
//!
//! With a free key of the user's own:
//! - IsThereAnyDeal knows local prices, the lowest ever, and bundles.
//! - GG.deals knows the best price on key sites. It must be named as the source.
//!
//! Only linked to: Humble Bundle, whose terms rule out reading its pages by program, and the key
//! sites themselves, which have no open prices. GOG's catalogue is left out because its user
//! agreement is quoted as ruling out programs that use its services; its American prices come
//! from CheapShark.
//!
//! Amounts in different currencies are never compared: [`Money`] has no order between them.
use super::*;
use crate::history::{Date, now};
use crate::model::saved;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

mod find;
mod free;
mod itad;
mod judge;
mod keys;
mod pick;
mod rates;
mod sales;
mod seen;
mod steam;
mod watch;
mod wish;

pub use find::{Found, Prices, feed, pictures, places, prices_of, search};
pub use free::{Gift, gifts, weekends};
pub use itad::{Bundle, Tier, check as check_itad, ready as itad_ready};
pub use judge::{Advice, Known, Lowest, Mark, Set, Verdict, hours_per_unit, mark, sets_with};
pub use keys::{KEY_SITES_NOTE, KeySites, Link, bundle_pages, check as check_gg_deals, ready as key_sites_ready};
pub use pick::{Context, Filter, GENRES, Mine, Order, Row, Taste, arrange, more_for, rows, surprise, taste};
pub use rates::{Rates, rates};
pub use sales::{Sale, next_sale, running};
pub use seen::{History, Point, histories};
pub use steam::{Answer, Choice, Item, Price, ask};
pub(super) use steam::{currency, parse_price};
pub use watch::{Notice, check};
pub use wish::{Standing, Totals, Wish, Wishes, from_steam};

/// An amount in hundredths of a currency, the way stores count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Money {
    pub cents: u64,
    /// Three-letter code.
    pub currency: String,
}

impl Money {
    pub fn new(cents: u64, currency: &str) -> Self {
        Self { cents, currency: currency.into() }
    }

    /// None for nonsense.
    fn from_units(amount: f64, currency: &str) -> Option<Self> {
        let sane = (0.0..1e12).contains(&amount) && is_currency(currency);
        sane.then(|| Self::new((amount * 100.0).round() as u64, currency))
    }

    pub fn units(&self) -> f32 {
        self.cents as f32 / 100.0
    }

    fn same(&self, cents: u64) -> Self {
        Self::new(cents, &self.currency)
    }

    /// The larger of two amounts in the same currency.
    fn max_of(self, other: &Self) -> Self {
        if self < *other { other.clone() } else { self }
    }
}

/// None between two currencies: stores set prices per country, so an exchange rate would compare
/// prices that nobody can choose between.
impl PartialOrd for Money {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        (self.currency == other.currency).then(|| self.cents.cmp(&other.cents))
    }
}

impl std::fmt::Display for Money {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&money(self.units(), &self.currency))
    }
}

fn is_currency(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}

impl Deal {
    pub fn now(&self) -> Money {
        Money::new((f64::from(self.price.max(0.0)) * 100.0).round() as u64, &self.currency)
    }

    /// The better known of the two ratings: what players say, else what critics say.
    pub fn rating(&self) -> Option<u32> {
        self.steam_positive.or(self.metacritic)
    }

    /// One line to paste in a chat, e.g. "Cake is €5.00 on Steam (−50%), until 4 January. https://…"
    pub fn share(&self) -> String {
        let store = if self.us_only { format!("{} in the United States", self.store) } else { self.store.clone() };
        let saving = if self.savings_percent > 0 { format!(" (−{}%)", self.savings_percent) } else { String::new() };
        let until = self.ends.map(|ends| format!(", until {}", day(ends))).unwrap_or_default();
        format!("{} is {} on {store}{saving}{until}. {}", self.title, self.now(), self.url)
    }
}

/// Who sells a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seller {
    /// Where the game itself lives, such as Steam or GOG.
    Store,
    /// A shop that gets its keys from the publishers.
    KeySeller,
    /// A reseller, or a marketplace where people sell keys to each other.
    KeySite,
}

impl Seller {
    pub fn label(self) -> &'static str {
        match self {
            Seller::Store => "Official store",
            Seller::KeySeller => "Official key seller",
            Seller::KeySite => "Key site",
        }
    }

    /// None for a shop that is not known here. It is left out then, so that a service adding a
    /// marketplace to its official shops changes nothing.
    pub fn of(store: &str) -> Option<Self> {
        const STORES: &[&str] = &[
            "steam",
            "gog",
            "epicgamesstore",
            "epicgamestore",
            "uplay",
            "ubisoftstore",
            "eastore",
            "origin",
            "blizzard",
            "battlenet",
            "microsoftstore",
            "itchio",
        ];
        const KEY_SELLERS: &[&str] = &[
            "humblestore",
            "humblebundle",
            "greenmangaming",
            "gamersgate",
            "fanatical",
            "wingamestore",
            "macgamestore",
            "gamebillet",
            "gamesplanet",
            "gamesplanetuk",
            "gamesplanetde",
            "gamesplanetfr",
            "gamesplanetus",
            "indiegala",
            "indiegalastore",
            "allyouplay",
            "dreamgame",
            "nuuvem",
            "2game",
            "joybuggy",
            "zoomplatform",
        ];
        const KEY_SITES: &[&str] =
            &["kinguin", "g2a", "g2acom", "eneba", "cdkeys", "cdkeyscom", "loaded", "gamivo", "k4g"];
        let key = match_key(store);
        let one_of = |names: &[&str]| names.contains(&key.as_str());
        match () {
            () if one_of(STORES) => Some(Seller::Store),
            () if one_of(KEY_SELLERS) => Some(Seller::KeySeller),
            () if one_of(KEY_SITES) => Some(Seller::KeySite),
            () => None,
        }
    }

    pub(super) fn is_official(store: &str) -> bool {
        matches!(Self::of(store), Some(Seller::Store | Seller::KeySeller))
    }
}

/// CheapShark's link to a deal in one of its answers, which leads on to the store.
pub(super) fn link(item: &Value) -> Option<String> {
    // Ids arrive percent-encoded; anything else has no place in a link.
    let id = item["dealID"].as_str()?;
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"%-_.~".contains(&b);
    (!id.is_empty() && id.bytes().all(safe)).then(|| format!("{CHEAPSHARK}/redirect?dealID={id}"))
}

/// "4 January", in the user's own time zone, with the year when it is far away.
pub fn day(time: u64) -> String {
    const FAR: u64 = 300 * 24 * 60 * 60;
    let date = Date::of(time);
    let year = if now().abs_diff(time) > FAR { format!(" {}", date.year) } else { String::new() };
    date_words(date) + &year
}

/// "March", or "March 2025" when it was in another year.
fn month(time: u64) -> String {
    let date = Date::of(time);
    let year = if date.year == Date::today().year { String::new() } else { format!(" {}", date.year) };
    format!("{}{year}", month_name(date))
}

fn date_words(date: Date) -> String {
    format!("{} {}", date.day, month_name(date))
}

fn month_name(date: Date) -> &'static str {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    MONTHS.get(usize::from(date.month).wrapping_sub(1)).copied().unwrap_or_default()
}

/// How old a price is: "just now", "3 hours ago".
pub fn age(seen: u64, now: u64) -> String {
    let count = |number: u64, unit: &str| format!("{number} {unit}{} ago", if number == 1 { "" } else { "s" });
    match now.saturating_sub(seen) / 60 {
        0..=4 => "just now".into(),
        minutes @ 5..=59 => count(minutes, "minute"),
        minutes @ 60..=1439 => count(minutes / 60, "hour"),
        minutes => count(minutes / 1440, "day"),
    }
}

fn write_own<T: Default + Serialize + serde::de::DeserializeOwned>(path: &Path, value: &T) -> Result<(), String> {
    saved::save(path, value).map_err(|_| "This could not be saved. Is the disk full?".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn eur(cents: u64) -> Money {
        Money::new(cents, "EUR")
    }

    #[test]
    fn currencies_have_no_order_between_them() {
        assert!(eur(100) < eur(200));
        assert_eq!(eur(100).partial_cmp(&Money::new(100, "USD")), None);
        assert_eq!(eur(612).to_string(), "€6.12");
        assert_eq!(Money::from_units(3.35, "USD"), Some(Money::new(335, "USD")));
        assert_eq!(Money::from_units(-1.0, "USD"), None);
        assert_eq!(Money::from_units(1.0, "euro"), None);
        let deal = Deal { price: 6.12, currency: "EUR".into(), ..Deal::default() };
        assert_eq!(deal.now(), eur(612));
    }

    #[test]
    fn sellers_are_told_apart() {
        for (store, seller) in [
            ("Steam", Some(Seller::Store)),
            ("Epic Games Store", Some(Seller::Store)),
            ("GreenManGaming", Some(Seller::KeySeller)),
            ("Humble Store", Some(Seller::KeySeller)),
            ("Kinguin", Some(Seller::KeySite)),
            ("G2A.com", Some(Seller::KeySite)),
            ("Some New Shop", None),
            ("", None),
        ] {
            assert_eq!(Seller::of(store), seller, "{store}");
        }
        assert!(!Seller::is_official("Eneba") && Seller::is_official("GOG"));
    }

    #[test]
    fn says_how_old_a_price_is() {
        for (minutes, expected) in
            [(0, "just now"), (59, "59 minutes ago"), (60, "1 hour ago"), (300, "5 hours ago"), (3000, "2 days ago")]
        {
            assert_eq!(age(1_000_000, 1_000_000 + minutes * 60), expected);
        }
        // A clock that was set back.
        assert_eq!(age(10, 5), "just now");
    }

    #[test]
    fn a_deal_fits_in_one_line() {
        let mut deal = Deal {
            title: "Cake".into(),
            store: "Steam".into(),
            price: 5.0,
            currency: "EUR".into(),
            savings_percent: 50,
            url: "https://example.com/".into(),
            ..Deal::default()
        };
        assert_eq!(deal.share(), "Cake is €5.00 on Steam (−50%). https://example.com/");
        (deal.us_only, deal.currency, deal.savings_percent) = (true, "USD".into(), 0);
        assert_eq!(deal.share(), "Cake is $5.00 on Steam in the United States. https://example.com/");
    }

    #[test]
    fn a_broken_file_is_kept() {
        let dir = crate::emulators::host::TempDir::new("deals-own");
        let path = dir.file("wishes.json", b"{ nonsense");
        assert_eq!(saved::load::<Wishes>(&path, None).list.len(), 0);
        assert_eq!(fs::read(dir.0.join("wishes.broken-1.json")).unwrap(), b"{ nonsense");
    }

    #[test]
    fn a_broken_wishlist_goes_back_one_change() {
        let dir = crate::emulators::host::TempDir::new("deals-back");
        let path = dir.0.join("wishes.json");
        let mut wishes = Wishes::default();
        for title in ["Quail Quest", "Cake"] {
            wishes.add(title, None);
            write_own(&path, &wishes).unwrap();
        }
        assert_eq!(saved::load::<Wishes>(&path, None), wishes);
        fs::write(&path, "{ nonsense").unwrap();
        let back: Wishes = saved::load(&path, None);
        assert_eq!(back.list.iter().map(|wish| &*wish.title).collect::<Vec<_>>(), ["Quail Quest"]);
    }

    /// Prints what real answers turn into. Its cache is in the temporary folder, like in every test.
    #[test]
    #[ignore = "uses the network"]
    fn live() {
        let config = Config { country: Some("PT".into()), ..Config::default() };
        for found in search("hades", "PT").unwrap().iter().take(6) {
            let local = found.local.as_ref().map(Deal::share);
            let abroad = found.abroad.first().map(|deal| (deal.share(), deal.about.as_ref().map(Money::to_string)));
            println!("{} | {local:?} | {abroad:?} | picture {}", found.title, found.image.is_some());
        }
        for (title, id) in [("Hades", 1145360), ("Portal 2", 620), ("The Witcher 3: Wild Hunt", 292030)] {
            let prices = prices_of(title, Some(id), &config).unwrap();
            println!("== {title}: {:?} {:?}", prices.advice, prices.mark);
            for deal in &prices.offers {
                println!(
                    "  {} | about {:?} | {:?}",
                    deal.share(),
                    deal.about.as_ref().map(Money::to_string),
                    Seller::of(&deal.store)
                );
            }
            println!("  {:?}", prices.lowest.iter().map(Lowest::words).collect::<Vec<_>>());
            println!(
                "  {:?} {:?} {:?}",
                prices.problem,
                prices.rates_note,
                prices.choices.iter().map(|c| &c.title).collect::<Vec<_>>()
            );
            let item = ask(&[id], "PT", HOUR).items.remove(&id).unwrap();
            for set in judge::sets(&item, &BTreeSet::new(), "PT").unwrap() {
                println!("  {} {} {}", set.title, set.price, set.words());
            }
        }
        let (deals, problem) = feed("PT").unwrap();
        println!("== {} deals, {problem:?}", deals.len());
        for row in rows(&deals, &Context { now: now(), ..Context::default() }) {
            let titles: Vec<_> =
                row.deals.iter().take(5).map(|&at| format!("{} {}", deals[at].title, deals[at].now())).collect();
            println!("  {} ({}): {titles:?}", row.title, row.deals.len());
        }
        let (gifts, problem) = gifts("PT").unwrap();
        println!("== {} gifts, {problem:?}", gifts.len());
        for gift in gifts.iter().take(8) {
            println!(
                "  {} | {} | {:?} | {:?} | picture {} | {}",
                gift.title,
                gift.store,
                gift.starts.map(day),
                gift.until(),
                gift.image.is_some(),
                gift.url
            );
        }
        println!("== first look: {:?}, second: {:?}", check(&config), check(&config));
    }
}
