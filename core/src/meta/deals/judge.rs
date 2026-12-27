//! Whether a price is a good one. Every answer says why, and nothing is called the lowest ever
//! unless the source it comes from follows prices all the time.
//!
//! Only official prices come in here, and none that were converted from another currency.
use super::*;

/// Percent above the lowest price that is as good as the lowest, and that is still good.
const SAME: u32 = 3;
const GOOD: u32 = 15;
/// In hundredths: so little more is good too, whatever the percentage. Nobody waits for that.
const CHANGE: u64 = 100;
/// Days a sale may be away to be worth waiting for.
const SOON: u32 = 45;
/// A lowest price seen here means something after this long.
const WATCHED: u64 = 30 * 24 * 60 * 60;
/// Bundles looked into for one game.
const BUNDLES: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Known {
    /// From a service that follows prices all the time.
    Ever(&'static str),
    /// The lowest onlauncher saw itself, since this moment in Unix seconds.
    Since(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lowest {
    pub price: Money,
    /// When it was that low, in Unix seconds.
    pub when: Option<u64>,
    pub known: Known,
    /// Only true for the United States, shown to someone elsewhere.
    pub us_only: bool,
}

impl Lowest {
    pub fn seen(history: &History) -> Option<Self> {
        let (price, when) = history.lowest()?;
        Some(Self { price, when: Some(when), known: Known::Since(history.since()?), us_only: false })
    }

    /// "Lowest ever in US stores $6.24, says CheapShark" or "Lowest seen here since 4 January €6.12".
    pub fn words(&self) -> String {
        match self.known {
            Known::Ever(source) => format!("Lowest ever{} {}, says {source}", self.place(), self.price),
            Known::Since(time) => format!("Lowest seen here since {} {}", day(time), self.price),
        }
    }

    fn place(&self) -> &'static str {
        if self.us_only { " in US stores" } else { "" }
    }

    /// " in March", if that is known.
    fn time(&self) -> String {
        self.when.map(|when| format!(" in {}", month(when))).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// It has never been cheaper.
    BestEver,
    /// It has not been cheaper for as long as onlauncher has watched.
    BestSeen,
    /// This many percent above the lowest price.
    Above(u32),
}

/// How a price compares to the lowest. None when the two cannot be compared, or when it has not
/// been watched for long enough to say.
pub fn mark(price: &Money, lowest: &Lowest, now: u64) -> Option<Mark> {
    let new = matches!(lowest.known, Known::Since(since) if now.saturating_sub(since) < WATCHED);
    if new || price.currency != lowest.price.currency {
        return None;
    }
    Some(match (above(price, &lowest.price)?, &lowest.known) {
        (0, Known::Ever(_)) => Mark::BestEver,
        (0, Known::Since(_)) => Mark::BestSeen,
        (percent, _) => Mark::Above(percent),
    })
}

/// Percent above `lowest`, rounded up, so that only the same price or a lower one gives 0.
fn above(price: &Money, lowest: &Money) -> Option<u32> {
    match (price.cents.saturating_sub(lowest.cents), lowest.cents) {
        (0, _) => Some(0),
        // It was free once, which says nothing about a price.
        (_, 0) => None,
        (more, _) => Some(more.saturating_mul(100).div_ceil(lowest.cents).min(99_999) as u32),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Buy,
    Good,
    CanWait,
    Wait,
}

impl Verdict {
    pub fn words(self) -> &'static str {
        match self {
            Verdict::Buy => "Buy it now.",
            Verdict::Good => "Good price.",
            Verdict::CanWait => "You can wait.",
            Verdict::Wait => "Better wait.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Advice {
    pub verdict: Verdict,
    /// One plain sentence.
    pub reason: String,
}

/// What is known about a game when somebody wants to buy it.
pub struct Case<'a> {
    pub price: &'a Price,
    /// The best sources first.
    pub lowest: &'a [Lowest],
    /// The best price in the United States right now, for someone elsewhere.
    pub abroad: Option<&'a Money>,
    pub now: u64,
    pub today: Date,
}

impl Case<'_> {
    /// None when too little is known. It never promises a price, only sales that are announced.
    pub fn advice(&self) -> Option<Advice> {
        let on_sale = self.price.now < self.price.normal;
        let known = self.lowest.iter().find_map(|lowest| {
            // An American price is compared to the American lowest.
            let price = if lowest.us_only { self.abroad? } else { &self.price.now };
            Some((mark(price, lowest, self.now)?, lowest, price))
        });
        let (verdict, reason) = match known {
            // At full price it only means that there was no sale yet.
            Some((Mark::BestEver | Mark::BestSeen, ..)) if !on_sale => return self.by_calendar(on_sale),
            Some((Mark::BestEver, lowest, _)) => (Verdict::Buy, format!("It was never cheaper{}.", lowest.place())),
            Some((Mark::BestSeen, lowest, _)) => (Verdict::Buy, format!("{}.", lowest.words())),
            Some((Mark::Above(percent), lowest, price)) => {
                let more = price.same(price.cents - lowest.price.cents);
                let change = on_sale && more.cents <= CHANGE && matches!(more.currency.as_str(), "EUR" | "USD" | "GBP");
                let close = format!("Only {more} above the lowest{}.", lowest.place());
                let was = format!("It was {}{}{}.", lowest.price, lowest.place(), lowest.time());
                match percent {
                    0..=SAME => (Verdict::Buy, close),
                    _ if percent <= GOOD || change => (Verdict::Good, close),
                    _ if on_sale => (Verdict::CanWait, was),
                    _ => (Verdict::Wait, was),
                }
            }
            None => return self.by_calendar(on_sale),
        };
        Some(Advice { verdict, reason })
    }

    fn by_calendar(&self, on_sale: bool) -> Option<Advice> {
        let sale = next_sale(self.today).filter(|sale| !on_sale && sale.days <= SOON)?;
        Some(Advice { verdict: Verdict::CanWait, reason: format!("The {}.", sale.words()) })
    }
}

/// Hours of play for one euro, dollar or whatever the price is in.
pub fn hours_per_unit(hours: f32, price: &Money) -> Option<f32> {
    (hours > 0.0 && price.cents > 0).then(|| hours / price.units())
}

// ---- Bundles on Steam ----

/// A bundle, against buying what is in it one by one.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub title: String,
    pub url: String,
    pub price: Money,
    /// What the games in it that the user does not own cost apart, without soundtracks and the like.
    pub games: Money,
    /// The same with everything else in the bundle.
    pub everything: Money,
    /// The games that are missing.
    pub missing: Vec<String>,
    /// Steam takes something off for these, which the price here does not show.
    pub owned: usize,
}

impl Set {
    /// Whether the bundle is the cheapest way to get all the games in it.
    pub fn is_cheapest(&self) -> bool {
        self.price < self.games
    }

    /// What is best to do, in a few words.
    pub fn words(&self) -> String {
        if self.missing.is_empty() {
            return "You have all the games in it.".into();
        }
        if self.is_cheapest() {
            return format!("{} less than the games one by one.", self.price.same(self.games.cents - self.price.cents));
        }
        let extras = if self.price < self.everything { ", unless you want the extras" } else { "" };
        format!("The games one by one are cheaper, {}{extras}.", self.games)
    }

    /// The same for next to its price, where there is little room.
    pub fn note(&self) -> String {
        let count = self.missing.len();
        match count {
            0 => "You have the games in it".into(),
            1 if self.is_cheapest() => {
                format!("{} less than the game", self.price.same(self.games.cents - self.price.cents))
            }
            _ if self.is_cheapest() => {
                format!("{count} games, {} less than apart", self.price.same(self.games.cents - self.price.cents))
            }
            // Steam takes something off for those, so apart need not be cheaper.
            _ if self.owned > 0 => format!("Costs you less, you have {} of it", self.owned),
            _ if self.price == self.games => "The same as apart".into(),
            _ => format!("{count} game{} apart: only {}", if count == 1 { "" } else { "s" }, self.games),
        }
    }
}

/// The Steam bundles with this game in it. Blocking.
pub fn sets_with(appid: u32, owned: &BTreeSet<u32>, config: &Config) -> Result<Vec<Set>, String> {
    let country = price_country(config);
    match ask(&[appid], &country, HOUR).items.get(&appid) {
        Some(item) => sets(item, owned, &country),
        None => Ok(Vec::new()),
    }
}

/// The bundles a game is in, best first. One question per bundle.
pub(super) fn sets(item: &Item, owned: &BTreeSet<u32>, country: &str) -> Result<Vec<Set>, String> {
    let bundles = item.choices.iter().filter_map(|choice| Some((choice, choice.bundle?))).take(BUNDLES);
    let mut sets = Vec::new();
    for (choice, id) in bundles {
        let (price, inside) = steam::bundle(id, country)?;
        sets.extend(compare(&choice.title, id, &price, &inside, owned));
    }
    sets.sort_by_key(|set| (!set.is_cheapest(), set.price.cents));
    Ok(sets)
}

/// None when something in it has no price of its own, as the comparison would be wrong then.
fn compare(title: &str, id: u32, price: &Price, inside: &[Item], owned: &BTreeSet<u32>) -> Option<Set> {
    let (mut games, mut everything, mut missing) = (0, 0, Vec::new());
    let mut mine = 0;
    for item in inside {
        if owned.contains(&item.id) {
            mine += 1;
            continue;
        }
        let cents = match &item.price {
            Some(price) => price.now.cents,
            None if item.free => 0,
            None => return None,
        };
        everything += cents;
        if item.facts.kind == Kind::Game {
            games += cents;
            missing.push(item.title.clone());
        }
    }
    let same = |cents| price.now.same(cents);
    Some(Set {
        title: title.into(),
        url: format!("{STEAM}/bundle/{id}/"),
        price: price.now.clone(),
        games: same(games),
        everything: same(everything),
        missing,
        owned: mine,
    })
}

#[cfg(test)]
mod tests {
    use super::super::seen::tests::history;
    use super::super::steam::tests::{item, price};
    use super::super::tests::eur;
    use super::*;

    const DAY: u64 = 24 * 60 * 60;

    fn usd(cents: u64) -> Money {
        Money::new(cents, "USD")
    }

    fn ever(price: Money, us_only: bool) -> Lowest {
        Lowest { price, when: None, known: Known::Ever("CheapShark"), us_only }
    }

    #[test]
    fn only_comparable_prices_get_a_mark() {
        let now = 100 * DAY;
        assert_eq!(mark(&usd(624), &ever(usd(624), true), now), Some(Mark::BestEver));
        assert_eq!(mark(&usd(625), &ever(usd(624), true), now), Some(Mark::Above(1)));
        assert_eq!(mark(&eur(100), &ever(usd(624), true), now), None);
        assert_eq!(mark(&usd(500), &ever(usd(0), true), now), None);
        // First seen last week, so of course it was never lower.
        let seen = |since| Lowest { known: Known::Since(since * DAY), ..ever(eur(500), false) };
        assert_eq!(mark(&eur(500), &seen(95), now), None);
        assert_eq!(mark(&eur(500), &seen(10), now), Some(Mark::BestSeen));
    }

    fn advice(
        price: &Price,
        lowest: &[Lowest],
        abroad: Option<Money>,
        today: (i32, u8, u8),
    ) -> Option<(Verdict, String)> {
        let today = Date { year: today.0, month: today.1, day: today.2 };
        let case = Case { price, lowest, abroad: abroad.as_ref(), now: 100 * DAY, today };
        case.advice().map(|advice| (advice.verdict, advice.reason))
    }

    #[test]
    fn advice_always_has_a_reason() {
        let quiet = (2030, 1, 1);
        let is = |verdict, reason: &str| Some((verdict, reason.to_owned()));
        let (half, full) = (price(1000, 2000), price(2000, 2000));

        let low = [ever(usd(1000), true)];
        for (dollars, verdict, reason) in [
            (1000, Verdict::Buy, "It was never cheaper in US stores."),
            (1030, Verdict::Buy, "Only $0.30 above the lowest in US stores."),
            (1150, Verdict::Good, "Only $1.50 above the lowest in US stores."),
            (1200, Verdict::CanWait, "It was $10.00 in US stores."),
        ] {
            assert_eq!(advice(&half, &low, Some(usd(dollars)), quiet), is(verdict, reason));
        }
        let little = [ever(usd(99), true)];
        assert_eq!(
            advice(&half, &little, Some(usd(199)), quiet),
            is(Verdict::Good, "Only $1.00 above the lowest in US stores.")
        );
        // Without an American price today there is nothing to compare its lowest to.
        assert_eq!(advice(&half, &low, None, quiet), None);
        assert_eq!(advice(&full, &[], None, quiet), None);
        assert_eq!(
            advice(&full, &[], None, (2027, 3, 1)),
            is(Verdict::CanWait, "The Steam Spring Sale starts on 18 March.")
        );
        assert_eq!(advice(&half, &[], None, (2027, 3, 1)), None);

        let march_2025 = Lowest { when: Some(1_741_900_000), ..ever(eur(800), false) };
        assert_eq!(advice(&full, &[march_2025], None, quiet), is(Verdict::Wait, "It was €8.00 in March 2025."));

        let seen = Lowest::seen(&history(&[(1, 2000, 2000), (90, 1000, 2000)])).unwrap();
        let (verdict, reason) = advice(&half, std::slice::from_ref(&seen), None, quiet).unwrap();
        assert!(verdict == Verdict::Buy && reason.starts_with("Lowest seen here since"), "{reason}");
        let never_on_sale = Lowest::seen(&history(&[(1, 2000, 2000)])).unwrap();
        assert_eq!(advice(&full, &[never_on_sale], None, quiet), None);
    }

    #[test]
    fn weighs_a_bundle_against_its_parts() {
        let game = |id, cents| item(id, "Game", Some(price(cents, 2000)));
        let mut music = item(3, "Music", Some(price(828, 2000)));
        music.facts.kind = Kind::Other;
        let inside = [game(1, 612), game(2, 1739), music];
        let of = |cents, inside: &[Item], owned: &[u32]| {
            compare("Both", 9, &price(cents, 9000), inside, &owned.iter().copied().collect())
        };
        let set = of(2861, &inside, &[]).unwrap();
        assert_eq!((set.games.cents, set.everything.cents, set.is_cheapest()), (2351, 3179, false));
        assert_eq!(set.words(), "The games one by one are cheaper, €23.51, unless you want the extras.");
        assert_eq!(of(2000, &inside, &[]).unwrap().words(), "€3.51 less than the games one by one.");
        let set = of(2000, &inside, &[2]).unwrap();
        assert_eq!((set.games.cents, set.owned, set.missing.len()), (612, 1, 1));
        assert_eq!(of(2000, &inside, &[1, 2]).unwrap().words(), "You have all the games in it.");
        assert_eq!(of(2000, &[item(5, "Not sold", None)], &[]), None);
    }

    #[test]
    fn hours_need_a_price() {
        assert_eq!(hours_per_unit(20.0, &eur(1000)), Some(2.0));
        assert_eq!(hours_per_unit(20.0, &eur(0)), None);
        assert_eq!(hours_per_unit(0.0, &eur(1000)), None);
    }
}
