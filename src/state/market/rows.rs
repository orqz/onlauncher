//! The rows of Deals: their games and labels.
use super::*;
use onlauncher_core::meta::deals::{Standing, arrange};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Deals,
    /// Everything in the store, not only what is on sale.
    Store,
    Free,
    Wishes,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Word {
    pub name: String,
    pub count: usize,
    pub kind: Kind,
    /// What its row is about.
    pub topic: Option<Topic>,
}

/// The labels of a game besides its deal.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Label {
    /// The best reason to look at it.
    pub tag: Option<String>,
    /// Shown instead of the price.
    pub price: Option<String>,
    /// Shown instead of the discount.
    pub note: String,
    /// Highlights good news.
    pub good: bool,
    pub gift: Option<usize>,
    /// The user has it.
    pub done: bool,
}

#[derive(Default)]
pub(super) struct Shown {
    pub(super) deals: Vec<Deal>,
    pub(super) labels: Vec<Label>,
    /// Steam ids of the games in a list that continues, so that nothing comes twice.
    ids: HashSet<u32>,
}

impl Shown {
    fn new(all: Vec<(Deal, Label)>) -> Self {
        let (deals, labels): (Vec<Deal>, Vec<Label>) = all.into_iter().unzip();
        Self { ids: deals.iter().filter_map(|deal| deal.steam_appid).collect(), deals, labels }
    }

    pub(super) fn add(&mut self, deal: Deal, label: Label) {
        if deal.steam_appid.is_none_or(|id| self.ids.insert(id)) {
            self.deals.push(deal);
            self.labels.push(label);
        }
    }
}

/// Such as "4 hours left" or "3 days left".
fn left(ends: u64, now: u64) -> String {
    let count = |number: u64, unit: &str| format!("{number} {unit}{} left", if number == 1 { "" } else { "s" });
    match ends.saturating_sub(now) {
        ..3600 => "Under an hour left".into(),
        seconds @ ..DAY => count(seconds / 3600, "hour"),
        seconds => count(seconds / DAY, "day"),
    }
}

pub(super) fn ending(deal: &Deal, now: u64) -> Label {
    let Some(left) = deal.ends.map(|ends| left(ends, now)) else { return Label::default() };
    let tag = format!("−{}% on {}, {}", deal.savings_percent, deal.store, left.to_lowercase());
    Label { tag: Some(tag), note: left, ..Label::default() }
}

/// A short name of the store with a free game.
fn place(gift: &Gift) -> &str {
    if gift.source == "GamerPower" { "GamerPower" } else { gift.store.trim_end_matches(" Games Store") }
}

/// The button names the page that it opens.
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
            // The usual price is given in dollars, whatever the user's currency.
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
    // Games the user has come last.
    all.sort_by_key(|(_, label)| label.done);
    Shown::new(all)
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

/// With the best price of each, or the one in the chosen store.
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

/// A short text for a price. One from the United States is always marked.
pub fn price_words(deal: &Deal, label: &Label) -> String {
    match (&label.price, &deal.about) {
        (Some(words), _) => words.clone(),
        (None, Some(about)) if deal.us_only => format!("about {about}"),
        _ => deal.now().to_string(),
    }
}

impl App {
    /// Updates the games on screen. The game in focus stays in focus unless `anew`.
    pub fn sort_market(&mut self, anew: bool) {
        let focus = self.sale().get(self.deal).map(|deal| (deal.title.clone(), deal.store.clone()));
        let now = now();
        let country = meta::price_country(&self.config);
        self.market.context.now = now;
        // A filter that is not visible should not hide anything.
        if self.market.stores().len() < 2 {
            self.market.filter.stores.clear();
        }
        self.market.context.mine = Mine::games(self.games.iter());
        let empty = vec![];
        let feed = self.deals.as_ref().and_then(|deals| deals.as_ref().ok()).unwrap_or(&empty);
        let rows = deals::rows(feed, &self.market.context);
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

        // The names of the rows, the most useful ones first.
        let named = |name: &str, count, kind| Word { name: name.into(), count, kind, topic: None };
        let of_row = |row: &deals::Row| Word {
            name: row.title.clone(),
            // The number is only known for lists that end here.
            count: if row.topic == Topic::NewLow { row.deals.len() } else { 0 },
            kind: match row.topic {
                Topic::Store(Shelf::All | Shelf::New | Shelf::Coming) => Kind::Store,
                _ => Kind::Deals,
            },
            topic: Some(row.topic),
        };
        const FOR_YOU: Topic = Topic::Store(Shelf::Sale);
        let mut words: Vec<Word> = rows.iter().filter(|row| row.topic == FOR_YOU).map(of_row).collect();
        let fresh = free.labels.iter().filter(|label| !label.done).count();
        if !free.deals.is_empty() {
            words.push(named("Free now", fresh, Kind::Free));
        }
        let first = |row: &deals::Row| matches!(row.topic, Topic::Store(Shelf::All | Shelf::Ending) | Topic::NewLow);
        words.extend(rows.iter().filter(|row| first(row)).map(of_row));
        words.push(named("Wishlist", wishes.map_or(0, |wishes| wishes.list.len()), Kind::Wishes));
        words.extend(rows.iter().filter(|row| !first(row) && row.topic != FOR_YOU).map(of_row));
        let open = self.market.words.get(self.market.row).map(|word| (word.kind, word.topic));
        self.market.row = words.iter().position(|word| Some((word.kind, word.topic)) == open).unwrap_or(0);
        self.market.words = words;
        self.market.open_list(&country);
        let word = &self.market.words[self.market.row];

        let filter = &self.market.filter;
        let mine = &self.market.context.mine;
        let sieve = |all: Vec<(Deal, Label)>| {
            let (deals, labels): (Vec<Deal>, Vec<Label>) = all.into_iter().unzip();
            Shown::new(
                arrange(&deals, filter, mine).into_iter().map(|at| (deals[at].clone(), labels[at].clone())).collect(),
            )
        };
        let list = self.market.list();
        let more = list.is_some_and(|list| !list.games.is_empty());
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
            (None, Kind::Deals) if feed.is_empty() && !more => None,
            (None, Kind::Deals | Kind::Store) => {
                let row = rows.into_iter().find(|row| Some(row.topic) == word.topic);
                let mut places = row.map(|row| row.deals).unwrap_or_default();
                // A search shows everything, and few deals are better than an empty row.
                if word.topic == Some(FOR_YOU)
                    && (self.market.panel.is_some() || !self.market.plain() || places.is_empty())
                {
                    let rest: Vec<usize> = (0..feed.len()).filter(|at| !places.contains(at)).collect();
                    places.extend(rest);
                }
                let label = |deal: &Deal| match word.topic {
                    Some(Topic::Store(Shelf::Ending)) => ending(deal, now),
                    Some(Topic::NewLow) => {
                        Label { tag: Some("Lowest price onlauncher has seen".into()), ..Label::default() }
                    }
                    _ => Label::default(),
                };
                let mut known = Shown::new(places.into_iter().map(|at| (feed[at].clone(), label(&feed[at]))).collect());
                if !more && !self.market.plain() {
                    self.market.known().iter().cloned().for_each(|(deal, label)| known.add(deal, label));
                }
                let mut shown = sieve(known.deals.into_iter().zip(known.labels).collect());
                if let Some(list) = list.filter(|_| more) {
                    // With filters the order of the store counts, and known games are only shown until it answers.
                    if !self.market.plain() {
                        shown = Shown::default();
                    }
                    list.games.iter().cloned().for_each(|(deal, label)| shown.add(deal, label));
                }
                Some(shown)
            }
        };
        self.market.shown = shown;
        self.market.reattach_pictures();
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
}
