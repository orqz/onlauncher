//! The prices onlauncher has come across, kept on this PC. It only knows what it saw itself, so
//! whatever is shown from here says since when.
use super::*;

/// The same price is taken to have stayed when it is seen again within this time.
const GAP: u64 = 14 * 24 * 60 * 60;
const GAMES: usize = 3000;
const POINTS: usize = 200;

/// A price, and from when until when it was seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub from: u64,
    pub until: u64,
    pub now: u64,
    pub normal: u64,
}

/// What one game has cost on Steam in one currency, oldest first. Amounts are in hundredths.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub currency: String,
    pub points: Vec<Point>,
}

impl History {
    pub fn load(appid: u32, currency: &str) -> Self {
        saved::load::<Seen>(&file(), None).remove(&key(appid, currency)).unwrap_or_default()
    }

    /// When the first price was seen.
    pub fn since(&self) -> Option<u64> {
        self.points.first().map(|point| point.from)
    }

    /// The lowest price seen, and when it was last there.
    pub fn lowest(&self) -> Option<(Money, u64)> {
        let point = self.points.iter().min_by_key(|point| (point.now, std::cmp::Reverse(point.until)))?;
        Some((Money::new(point.now, &self.currency), point.until))
    }

    /// The lowest price seen before the one it has now.
    pub fn lowest_before(&self) -> Option<Money> {
        let (_, before) = self.points.split_last()?;
        before.iter().map(|point| point.now).min().map(|cents| Money::new(cents, &self.currency))
    }

    /// What it costs in a usual sale: the middle one of the best prices of each sale seen. One sale
    /// is not enough to call anything usual.
    pub fn usual_sale(&self) -> Option<Money> {
        let mut sales: Vec<u64> = Vec::new();
        let mut last: Option<&Point> = None;
        for point in &self.points {
            if point.now < point.normal {
                let goes_on = last.is_some_and(|last| last.now < last.normal && point.from - last.until <= GAP);
                match sales.last_mut().filter(|_| goes_on) {
                    Some(best) => *best = point.now.min(*best),
                    None => sales.push(point.now),
                }
            }
            last = Some(point);
        }
        sales.sort_unstable();
        (sales.len() > 1).then(|| Money::new(sales[sales.len() / 2], &self.currency))
    }

    fn add(&mut self, price: &Price, time: u64) {
        let (now, normal) = (price.now.cents, price.normal.cents);
        match self.points.last_mut() {
            // The clock was wrong once.
            Some(last) if time < last.until => return,
            Some(last) if (last.now, last.normal) == (now, normal) && time - last.until <= GAP => last.until = time,
            _ => self.points.push(Point { from: time, until: time, now, normal }),
        }
        if self.points.len() > POINTS {
            self.points.remove(0);
        }
    }
}

/// Everything seen in one currency, by Steam id.
pub fn histories(currency: &str) -> HashMap<u32, History> {
    let of = |(key, history): (String, History)| {
        let (id, code) = key.strip_prefix("steam:")?.split_once(':')?;
        (code == currency).then_some((id.parse().ok()?, history))
    };
    saved::load::<Seen>(&file(), None).into_iter().filter_map(of).collect()
}

type Seen = BTreeMap<String, History>;

/// Not in the cache folder, as it cannot be fetched again.
fn file() -> PathBuf {
    data_dir().join("prices.json")
}

fn key(appid: u32, currency: &str) -> String {
    format!("steam:{appid}:{currency}")
}

/// Remembers the prices of an answer that just came in.
pub(super) fn note(items: &[Item]) {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    let mut seen: Seen = saved::load(&file(), None);
    add_all(&mut seen, items);
    // A full disk should not hide a good answer.
    let _ = write_own(&file(), &seen);
}

fn add_all(seen: &mut Seen, items: &[Item]) {
    for item in items {
        let Some(price) = &item.price else { continue };
        let history = seen.entry(key(item.id, &price.now.currency)).or_default();
        history.currency = price.now.currency.clone();
        history.add(price, item.seen);
    }
    if seen.len() > GAMES {
        let last = |history: &History| history.points.last().map_or(0, |point| point.until);
        let mut times: Vec<u64> = seen.values().map(last).collect();
        times.sort_unstable();
        let oldest = times[times.len() - GAMES];
        seen.retain(|_, history| last(history) >= oldest);
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::steam::tests::{item, price};
    use super::*;

    const DAY: u64 = 24 * 60 * 60;

    /// Prices by day.
    pub fn history(prices: &[(u64, u64, u64)]) -> History {
        let mut history = History { currency: "EUR".into(), ..History::default() };
        for &(day, now, normal) in prices {
            history.add(&price(now, normal), day * DAY);
        }
        history
    }

    #[test]
    fn a_price_that_stays_is_one_point() {
        let seen = history(&[
            (1, 2000, 2000),
            (3, 2000, 2000),
            (9, 1000, 2000),
            (10, 1000, 2000),
            (8, 1, 2000),
            (90, 1000, 2000),
        ]);
        let spans: Vec<_> = seen.points.iter().map(|p| (p.from / DAY, p.until / DAY, p.now)).collect();
        // Nobody looked between day 10 and 90, so nothing is claimed about that time.
        assert_eq!(spans, [(1, 3, 2000), (9, 10, 1000), (90, 90, 1000)]);
        assert_eq!(seen.lowest(), Some((Money::new(1000, "EUR"), 90 * DAY)));
        assert_eq!(seen.since(), Some(DAY));
        assert_eq!(History::default().lowest(), None);
    }

    #[test]
    fn usual_needs_more_than_one_sale() {
        let one = [(1, 2000, 2000), (5, 1000, 2000), (6, 800, 2000)];
        assert_eq!(history(&one).usual_sale(), None);
        let mut three = one.to_vec();
        three.extend([(20, 2000, 2000), (30, 1500, 2000), (40, 2000, 2000), (50, 1000, 2000)]);
        assert_eq!(history(&three).usual_sale(), Some(Money::new(1000, "EUR")));
        assert_eq!(history(&three).lowest_before(), Some(Money::new(800, "EUR")));
    }

    #[test]
    fn games_and_points_are_limited() {
        let mut seen = Seen::new();
        let items: Vec<Item> = (1..=GAMES as u32 + 20)
            .map(|id| Item { seen: 1000 + u64::from(id), ..item(id, "a", Some(price(1, 2))) })
            .collect();
        add_all(&mut seen, &items);
        assert_eq!(seen.len(), GAMES);
        assert!(!seen.contains_key("steam:1:EUR"));
        let many: Vec<_> = (0..POINTS as u64 + 50).map(|day| (day, 100 + day, 1000)).collect();
        assert_eq!(history(&many).points.len(), POINTS);
        add_all(&mut seen, &[item(9_999, "free", None)]);
        assert!(!seen.contains_key("steam:9999:EUR"));
    }
}
