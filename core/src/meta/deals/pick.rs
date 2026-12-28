//! Filters, orders and rows for the deals.
use super::*;
use crate::files::hash;

const DAY: u64 = 24 * 60 * 60;
/// A row with fewer games is left out.
const FEWEST: usize = 3;

/// Popular tags on Steam, with Steam's numbers for them.
pub const GENRES: &[(&str, u32)] = &[
    ("Action", 19),
    ("Adventure", 21),
    ("RPG", 122),
    ("Strategy", 9),
    ("Simulation", 599),
    ("Shooter", 1774),
    ("Platformer", 1625),
    ("Puzzle", 1664),
    ("Roguelike", 1716),
    ("Metroidvania", 1628),
    ("Souls-like", 29482),
    ("Horror", 1667),
    ("Survival", 1662),
    ("Open world", 1695),
    ("Story", 1742),
    ("City builder", 4328),
    ("Deck building", 32322),
    ("Racing", 699),
    ("Sports", 701),
    ("Fighting", 1743),
    ("Casual", 597),
    ("Indie", 492),
];

/// The games the user has, from any store.
#[derive(Clone, Debug, Default)]
pub struct Mine {
    ids: BTreeSet<u32>,
    titles: HashSet<String>,
}

impl Mine {
    pub fn of<'a>(games: impl IntoIterator<Item = (&'a str, Option<u32>)>) -> Self {
        let mut mine = Self::default();
        for (title, id) in games {
            mine.ids.extend(id);
            mine.titles.insert(match_key(title));
        }
        mine.titles.remove("");
        mine
    }

    /// `games` are those installed and those only owned.
    pub fn games<'a>(games: impl IntoIterator<Item = &'a Game>) -> Self {
        // A console game is not the one sold for the PC.
        let games = games.into_iter().filter(|game| game.source != Source::Emulated);
        Self::of(games.map(|game| (game.original_title(), game.steam_appid)))
    }

    pub fn has(&self, steam: Option<u32>, title: &str) -> bool {
        steam.is_some_and(|id| self.ids.contains(&id)) || self.titles.contains(&match_key(title))
    }

    pub fn steam_ids(&self) -> &BTreeSet<u32> {
        &self.ids
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// In the order of the row.
    #[default]
    Best,
    Price,
    Saving,
    Rating,
    Newest,
    EndingSoon,
}

/// The default lets everything through. A deal without the needed facts does not pass a filter for them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    /// Names of stores. Empty for all.
    pub stores: BTreeSet<String>,
    /// In hundredths of the user's own currency.
    pub most: Option<u64>,
    pub least_saving: Option<u32>,
    pub least_rating: Option<u32>,
    pub hide_owned: bool,
    pub hide_dlc: bool,
    pub controller: bool,
    /// Has a Linux version, or runs on the Steam Deck by Valve's own test.
    pub linux: bool,
    /// For several people on one screen.
    pub couch: bool,
    /// One of [`GENRES`].
    pub genre: Option<u32>,
    pub order: Order,
}

impl Filter {
    /// Filters that are on. The order does not count.
    pub fn count(&self) -> usize {
        let switches = [self.hide_owned, self.hide_dlc, self.controller, self.linux, self.couch];
        let values = [!self.stores.is_empty(), self.most.is_some(), self.least_saving.is_some()];
        let more = [self.least_rating.is_some(), self.genre.is_some()];
        switches.iter().chain(&values).chain(&more).filter(|on| **on).count()
    }

    pub fn fits(&self, deal: &Deal, mine: &Mine) -> bool {
        let fact = |wanted: bool, is: fn(&StoreFacts) -> bool| !wanted || deal.facts.as_ref().is_some_and(is);
        // A foreign price counts for about what it is worth here.
        let price = || if deal.us_only { Some(deal.about.as_ref()?.cents) } else { Some(deal.now().cents) };
        (self.stores.is_empty() || self.stores.contains(&deal.store))
            && self.most.is_none_or(|most| price().is_some_and(|price| price <= most))
            && self.least_saving.is_none_or(|least| deal.savings_percent >= least)
            && self.least_rating.is_none_or(|least| deal.rating().is_some_and(|rating| rating >= least))
            && !(self.hide_owned && mine.has(deal.steam_appid, &deal.title))
            && !(self.hide_dlc && find::is_extra(&deal.title, deal.facts.as_ref()))
            && fact(self.controller, |facts| facts.controller)
            && fact(self.linux, runs_on_linux)
            && fact(self.couch, |facts| facts.couch)
            && self.genre.is_none_or(|tag| deal.facts.as_ref().is_some_and(|facts| facts.tags.contains(&tag)))
    }
}

fn runs_on_linux(facts: &StoreFacts) -> bool {
    facts.linux || matches!(facts.deck, Deck::Playable | Deck::Verified)
}

/// Places in `deals` of those that fit, in the order that was asked for.
pub fn arrange(deals: &[Deal], filter: &Filter, mine: &Mine) -> Vec<usize> {
    let mut places: Vec<usize> = (0..deals.len()).filter(|&at| filter.fits(&deals[at], mine)).collect();
    let released = |deal: &Deal| deal.facts.as_ref().and_then(|facts| facts.released).unwrap_or(0);
    // Sorting is stable, so the best stay in front.
    match filter.order {
        Order::Best => {}
        Order::Price => places.sort_by_key(|&at| match &deals[at] {
            deal if !deal.us_only => (0, deal.now().cents),
            deal => deal.about.as_ref().map_or((2, deal.now().cents), |about| (1, about.cents)),
        }),
        Order::Saving => places.sort_by_key(|&at| std::cmp::Reverse(deals[at].savings_percent)),
        Order::Rating => places.sort_by_key(|&at| std::cmp::Reverse(deals[at].rating())),
        Order::Newest => places.sort_by_key(|&at| std::cmp::Reverse(released(&deals[at]))),
        Order::EndingSoon => places.sort_by_key(|&at| deals[at].ends.unwrap_or(u64::MAX)),
    }
    places
}

/// How much the user plays games with each of Steam's tags, from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taste(HashMap<u32, f32>);

/// From the Steam games played most. Blocking; asks once a week.
pub fn taste(games: &[Game], country: &str) -> Taste {
    let mut played: Vec<(u32, u32)> = games
        .iter()
        .filter_map(|game| Some((game.steam_appid?, game.playtime.filter(|minutes| *minutes > 30)?)))
        .collect();
    played.sort_by_key(|&(_, minutes)| std::cmp::Reverse(minutes));
    played.truncate(15);
    let ids: Vec<u32> = played.iter().map(|&(id, _)| id).collect();
    let answer = ask(&ids, country, WEEK);
    Taste::of(played.iter().filter_map(|(id, minutes)| Some((&answer.items.get(id)?.facts, *minutes))))
}

impl Taste {
    fn of<'a>(played: impl Iterator<Item = (&'a StoreFacts, u32)>) -> Self {
        let mut weights: HashMap<u32, f32> = HashMap::new();
        for (facts, minutes) in played {
            // A thousand hours in one game should not outweigh all the others.
            let weight = (minutes as f32).sqrt();
            for (place, tag) in facts.tags.iter().enumerate() {
                *weights.entry(*tag).or_default() += weight / (1.0 + place as f32 * 0.2);
            }
        }
        let most = weights.values().copied().fold(0.0, f32::max);
        weights.values_mut().for_each(|weight| *weight /= most.max(1.0));
        Self(weights)
    }

    fn fit(&self, facts: &StoreFacts) -> f32 {
        let fits = facts.tags.iter().filter_map(|tag| self.0.get(tag)).sum::<f32>();
        fits / facts.tags.len().max(4) as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Topic {
    /// Continues as this shelf of the store. The sale is sorted by the user's taste.
    Store(Shelf),
    /// Cheaper than onlauncher has ever seen them.
    NewLow,
    Friends,
    /// Add-ons for the user's games.
    Extras,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub topic: Topic,
    pub title: String,
    pub deals: Vec<usize>,
}

/// Input for the rows, besides the deals.
#[derive(Default)]
pub struct Context {
    pub now: u64,
    pub mine: Mine,
    pub taste: Taste,
    /// Steam ids of games that friends play.
    pub friends: BTreeSet<u32>,
    /// See [`histories`].
    pub histories: HashMap<u32, History>,
    /// Places in the deals of what [`more_for`] found.
    pub extras: Vec<usize>,
}

/// Leaves out rows with fewer than `FEWEST` games that can't continue in the store.
pub fn rows(deals: &[Deal], with: &Context) -> Vec<Row> {
    let new = |deal: &&Deal| {
        let game = deal.facts.as_ref().is_none_or(|facts| facts.kind == Kind::Game);
        game && !with.mine.has(deal.steam_appid, &deal.title)
    };
    // The best games for which `is` holds, sorted by `points`.
    let row = |topic: Topic, title: &str, is: &dyn Fn(&Deal) -> bool, points: &dyn Fn(&Deal) -> f32| {
        let mut found: Vec<(f32, usize)> = deals
            .iter()
            .enumerate()
            .filter(|(_, deal)| new(deal) && is(deal))
            .map(|(at, deal)| (points(deal), at))
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        Row { topic, title: title.into(), deals: found.into_iter().map(|(_, at)| at).collect() }
    };
    let store = |shelf: Shelf, title: &str| Row { topic: Topic::Store(shelf), title: title.into(), deals: Vec::new() };
    let rating = |deal: &Deal| deal.rating().unwrap_or(0) as f32;
    let reviews = |deal: &Deal| deal.facts.as_ref().map_or(0, |facts| facts.reviews);
    let good = |deal: &Deal| rating(deal) + deal.savings_percent as f32 * 0.5;
    let left = |deal: &Deal| deal.ends.and_then(|ends| ends.checked_sub(with.now)).filter(|left| *left > 0);
    let below = |units: u64| move |deal: &Deal| !deal.us_only && deal.now().cents < units * 100 && rating(deal) >= 75.0;

    let for_you = row(Topic::Store(Shelf::Sale), "For you", &|_| true, &|deal| {
        let fit = deal.facts.as_ref().map_or(0.0, |facts| with.taste.fit(facts));
        good(deal) * (0.4 + fit)
    });
    let mut rows = vec![for_you, store(Shelf::All, "All games")];
    let soon = |deal: &Deal| left(deal).is_some_and(|left| left < 2 * DAY);
    rows.push(row(Topic::Store(Shelf::Ending), "Ending soon", &soon, &|deal| -(left(deal).unwrap_or(0) as f32)));
    rows.push(row(Topic::NewLow, "New lowest", &|deal| is_new_low(deal, with), &good));
    rows.push(store(Shelf::New, "New games"));
    // Five units of another currency can be next to nothing, or a lot.
    if let Some(sign) = deals.iter().find(|deal| !deal.us_only).and_then(|deal| match deal.currency.as_str() {
        "EUR" => Some("€"),
        "USD" => Some("$"),
        "GBP" => Some("£"),
        _ => None,
    }) {
        for units in [5, 10] {
            let title = format!("Under {sign}{units}");
            rows.push(row(Topic::Store(Shelf::Under(units)), &title, &below(units), &rating));
        }
    }
    // A few reviews say little.
    let best = |deal: &Deal| reviews(deal) >= 500 && rating(deal) >= 90.0;
    rows.push(row(Topic::Store(Shelf::Rated), "Best rated", &best, &rating));
    let friends = |deal: &Deal| deal.steam_appid.is_some_and(|id| with.friends.contains(&id));
    rows.push(row(Topic::Friends, "Friends play these", &friends, &good));
    let couch = |deal: &Deal| deal.facts.as_ref().is_some_and(|facts| facts.couch) && rating(deal) >= 70.0;
    rows.push(row(Topic::Store(Shelf::Couch), "On one screen", &couch, &good));
    let gem = |deal: &Deal| (50..3000).contains(&reviews(deal)) && rating(deal) >= 92.0;
    rows.push(row(Topic::Store(Shelf::Gems), "Hidden gems", &gem, &rating));
    let extras = with.extras.iter().copied().filter(|&at| at < deals.len()).collect();
    rows.push(Row { topic: Topic::Extras, title: "More for your games".into(), deals: extras });
    rows.push(store(Shelf::Coming, "Coming soon"));
    // One game is enough for friends and extras.
    rows.retain(|row| match row.topic {
        Topic::Store(_) => true,
        Topic::NewLow => row.deals.len() >= FEWEST,
        Topic::Friends | Topic::Extras => !row.deals.is_empty(),
    });
    rows
}

/// Below every price seen in at least a month.
fn is_new_low(deal: &Deal, with: &Context) -> bool {
    let known = deal.steam_appid.and_then(|id| with.histories.get(&id));
    known.is_some_and(|history| {
        let watched = history.since().is_some_and(|since| with.now.saturating_sub(since) >= 30 * DAY);
        watched && history.lowest_before().is_some_and(|before| deal.now() < before)
    })
}

/// A good game on a good sale that the user does not have. Every `seed` gives another one.
pub fn surprise(deals: &[Deal], mine: &Mine, seed: u64) -> Option<usize> {
    let filter = Filter {
        least_rating: Some(85),
        least_saving: Some(50),
        hide_owned: true,
        hide_dlc: true,
        ..Filter::default()
    };
    let places = arrange(deals, &filter, mine);
    let at = hash(seed.to_string()) as usize % places.len().max(1);
    places.get(at).copied()
}

/// Add-ons on sale for the games played most recently that the user does not have yet. Blocking.
pub fn more_for(games: &[Game], mine: &Mine, country: &str) -> Vec<Deal> {
    const GAMES: usize = 8;
    const EACH: usize = 12;
    let mut played: Vec<(u64, u32)> =
        games.iter().filter_map(|game| Some((game.last_played?, game.steam_appid?))).collect();
    played.sort_unstable_by(|a, b| b.cmp(a));
    let mut ids: Vec<u32> = Vec::new();
    for (_, appid) in played.into_iter().take(GAMES) {
        let app = steam_app(appid).unwrap_or_default();
        let extras = list(&app["dlc"]).iter().filter_map(|id| u32::try_from(id.as_u64()?).ok());
        ids.extend(extras.take(EACH));
    }
    let answer = ask(&ids, country, HOUR);
    let mut deals: Vec<Deal> = ids
        .iter()
        .filter_map(|id| answer.items.get(id))
        .filter(|item| item.facts.kind == Kind::Dlc && !mine.has(Some(item.id), &item.title))
        .filter_map(Item::deal)
        .filter(|deal| deal.savings_percent > 0)
        .collect();
    deals.sort_by_key(|deal| std::cmp::Reverse(deal.savings_percent));
    deals
}

#[cfg(test)]
mod tests {
    use super::super::seen::tests::history;
    use super::super::tests::eur;
    use super::*;

    fn deal(id: u32, cents: u64, saving: u32, rating: u32) -> Deal {
        Deal {
            title: format!("Game {id}"),
            store: "Steam".into(),
            price: cents as f32 / 100.0,
            currency: "EUR".into(),
            savings_percent: saving,
            steam_positive: Some(rating),
            steam_appid: Some(id),
            facts: Some(StoreFacts { reviews: 1000, ..StoreFacts::default() }),
            ..Deal::default()
        }
    }

    #[test]
    fn filters_leave_out_what_is_not_known() {
        let mut abroad = deal(3, 100, 90, 99);
        (abroad.us_only, abroad.currency, abroad.facts, abroad.store) = (true, "USD".into(), None, "GOG".into());
        let mut verified = deal(2, 900, 40, 70);
        verified.facts =
            Some(StoreFacts { deck: Deck::Verified, controller: true, tags: vec![19], ..StoreFacts::default() });
        let mut deals = vec![deal(1, 400, 80, 95), verified, abroad];
        let mine = Mine::of([("GAME 1", None)]);
        let of = |deals: &[Deal], filter: Filter| arrange(deals, &filter, &mine);
        let all = Filter::default();
        assert_eq!((of(&deals, all.clone()), all.count()), (vec![0, 1, 2], 0));
        assert_eq!(of(&deals, Filter { most: Some(500), ..all.clone() }), [0]);
        assert_eq!(of(&deals, Filter { linux: true, controller: true, genre: Some(19), ..all.clone() }), [1]);
        assert_eq!(of(&deals, Filter { hide_owned: true, least_rating: Some(80), ..all.clone() }), [2]);
        assert_eq!(of(&deals, Filter { stores: ["GOG".to_owned()].into(), ..all.clone() }), [2]);
        assert_eq!(of(&deals, Filter { order: Order::Price, ..all.clone() }), [0, 1, 2]);
        deals[2].about = Some(eur(94));
        assert_eq!(of(&deals, Filter { order: Order::Price, ..all.clone() }), [0, 1, 2]);
        assert_eq!(of(&deals, Filter { order: Order::Saving, most: Some(500), ..all }), [2, 0]);
    }

    #[test]
    fn rows_appear_when_they_have_something() {
        let mut deals: Vec<Deal> = (1..=6).map(|id| deal(id, 300 + u64::from(id) * 100, 50, 80 + id)).collect();
        deals[0].ends = Some(1_000 + DAY);
        let mut with =
            Context { now: 1_000, mine: Mine::of([("Game 6", None)]), friends: [4].into(), ..Context::default() };
        // Rows that continue in the store may have one game or none.
        let ends = |rows: &[Row]| -> Vec<Topic> {
            rows.iter().map(|row| row.topic).filter(|topic| !matches!(topic, Topic::Store(_))).collect()
        };
        let found = rows(&deals, &with);
        assert_eq!(ends(&found), [Topic::Friends]);
        assert!(found.iter().any(|row| row.title == "Under €5" && row.deals.len() == 1));
        assert_eq!(found[0].deals, [4, 3, 2, 1, 0]);

        deals[1].facts = Some(StoreFacts { tags: vec![122], ..StoreFacts::default() });
        with.taste = Taste::of([(&StoreFacts { tags: vec![122], ..StoreFacts::default() }, 600)].into_iter());
        assert_eq!(rows(&deals, &with)[0].deals[0], 1);
        assert!(ends(&rows(&[], &Context::default())).is_empty());
    }

    #[test]
    fn a_new_low_needs_a_past() {
        let mut with = Context { now: 100 * DAY, ..Context::default() };
        let cheap = deal(1, 400, 80, 95);
        assert!(!is_new_low(&cheap, &with));
        with.histories = [(1, history(&[(10, 2000, 2000), (50, 500, 2000), (100, 400, 2000)]))].into();
        assert!(is_new_low(&cheap, &with));
        with.histories = [(1, history(&[(98, 2000, 2000), (100, 400, 2000)]))].into();
        assert!(!is_new_low(&cheap, &with));
    }

    #[test]
    fn a_surprise_is_a_good_deal() {
        let deals = [deal(1, 100, 90, 60), deal(2, 100, 60, 90), deal(3, 100, 20, 95), deal(4, 100, 60, 95)];
        let found: BTreeSet<_> = (0..40).filter_map(|seed| surprise(&deals, &Mine::default(), seed)).collect();
        assert_eq!(found, [1, 3].into());
        assert_eq!(surprise(&[], &Mine::default(), 3), None);
    }
}
