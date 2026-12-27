//! Looks at the wishlist and the free games now and then, and says what is new, once.
//!
//! Only Steam, Epic and GamerPower are asked here: CheapShark wants to be asked when the user is
//! looking for something. Whoever calls this shows the notices inside onlauncher only.
use super::*;

const HOURS: u64 = 60 * 60;
/// Between two looks, and after a failure. The latter doubles with every failure in a row.
const PAUSE: u64 = 6 * HOURS;
const RETRY: u64 = HOURS;
const LONGEST_RETRY: u64 = 24 * HOURS;
const SOON: u64 = 24 * HOURS;
/// How long to remember what was said.
const MEMORY: u64 = 120 * 24 * HOURS;

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// A game costs what the user wished for, or less.
    Under { title: String, steam_appid: u32, price: Money },
    /// The sale of a game on the wishlist ends within a day.
    Ending { title: String, steam_appid: u32, price: Money, ends: u64 },
    /// A game on the wishlist came out.
    Out { title: String, steam_appid: u32 },
    /// There is a new free game to keep.
    Free { title: String, store: String, ends: Option<u64>, url: String },
}

impl Notice {
    pub fn words(&self) -> String {
        match self {
            Notice::Under { title, price, .. } => format!("{title} is {price} now"),
            Notice::Ending { title, price, ends, .. } => format!("{title} is {price} until {}", day(*ends)),
            Notice::Out { title, .. } => format!("{title} is out now"),
            Notice::Free { title, store, .. } => format!("{title} is free to keep at {store}"),
        }
    }
}

/// Saved as `watch.json`.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Watch {
    /// Unix seconds.
    next: u64,
    failures: u32,
    /// What was said, and when.
    told: BTreeMap<String, u64>,
    /// The free games of the first time are not news.
    started: bool,
}

/// None when it is not time yet. Call it every few minutes from a background thread, but never
/// while a game runs or onlauncher has stepped aside. Blocking.
pub fn check(config: &Config) -> Option<Vec<Notice>> {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    let path = data_dir().join("watch.json");
    let mut watch: Watch = saved::load(&path, None);
    let time = now();
    if !watch.is_due(time) {
        return None;
    }
    // Saved first, so that nothing is asked again right away if something goes wrong below.
    watch.next = time + PAUSE;
    write_own(&path, &watch).ok()?;

    let country = price_country(config);
    let wishes = Wishes::load();
    let answer = ask(&wishes.steam_ids(), &country, HOUR);
    let gifts = gifts(&country);
    let failed = answer.problem.is_some() || !matches!(gifts, Ok((_, None)));
    let gifts = gifts.map(|(gifts, _)| gifts).ok();
    let notices = watch.look(&wishes, &answer.items, gifts.as_deref(), time);
    watch.plan(failed, time);
    let _ = write_own(&path, &watch);

    // The user may have changed the list in the meantime.
    let mut wishes = Wishes::load();
    if remember_waiting(&mut wishes, &answer.items) {
        let _ = wishes.save();
    }
    Some(notices)
}

impl Watch {
    fn is_due(&self, time: u64) -> bool {
        // A next time that is too far away comes from a clock that was wrong.
        time >= self.next || self.next - time > LONGEST_RETRY
    }

    fn plan(&mut self, failed: bool, time: u64) {
        self.failures = if failed { self.failures.saturating_add(1) } else { 0 };
        let pause = match self.failures {
            0 => PAUSE,
            failures => (RETRY << (failures - 1).min(8)).min(LONGEST_RETRY),
        };
        self.next = time + pause;
    }

    fn look(&mut self, wishes: &Wishes, items: &HashMap<u32, Item>, gifts: Option<&[Gift]>, time: u64) -> Vec<Notice> {
        self.told.retain(|_, told| time.saturating_sub(*told) < MEMORY);
        let mut notices = Vec::new();
        for wish in &wishes.list {
            let Some(item) = wish.steam_appid.and_then(|id| items.get(&id)) else { continue };
            // An old answer is no news.
            if time.saturating_sub(item.seen) > PAUSE {
                continue;
            }
            let (title, steam_appid) = (item.title.clone(), item.id);
            if wish.waiting && !item.coming && self.is_new(format!("out:{steam_appid}"), time) {
                notices.push(Notice::Out { title: title.clone(), steam_appid });
            }
            let Some(Price { now: price, ends, .. }) = item.price.clone() else { continue };
            if Standing::of(wish, Some(item)) == Standing::Under
                && self.is_new(format!("under:{steam_appid}:{}{}", price.cents, price.currency), time)
            {
                notices.push(Notice::Under { title: title.clone(), steam_appid, price: price.clone() });
            }
            if let Some(ends) = ends.filter(|ends| (time..time + SOON).contains(ends))
                && self.is_new(format!("ending:{steam_appid}:{ends}"), time)
            {
                notices.push(Notice::Ending { title, steam_appid, price, ends });
            }
        }
        for gift in gifts.unwrap_or_default().iter().filter(|gift| gift.is_free(time)) {
            // There are small free games every day, but few that people wait for.
            let large = matches!(gift.store.as_str(), "Steam" | "GOG" | "Epic Games Store");
            let new = self.is_new(format!("free:{}", gift.id()), time);
            if new && large && self.started && !wishes.has_claimed(gift) {
                notices.push(Notice::Free {
                    title: gift.title.clone(),
                    store: gift.store.clone(),
                    ends: gift.ends,
                    url: gift.url.clone(),
                });
            }
        }
        self.started |= gifts.is_some();
        notices
    }

    fn is_new(&mut self, what: String, time: u64) -> bool {
        self.told.insert(what, time).is_none()
    }
}

/// Keeps which wishes are not out yet. True when something changed.
fn remember_waiting(wishes: &mut Wishes, items: &HashMap<u32, Item>) -> bool {
    let mut changed = false;
    for wish in &mut wishes.list {
        let item = wish.steam_appid.and_then(|id| items.get(&id)).filter(|item| !item.title.is_empty());
        if let Some(item) = item.filter(|item| item.coming != wish.waiting) {
            wish.waiting = item.coming;
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::super::steam::tests::{item, price};
    use super::super::tests::eur;
    use super::*;

    const NOW: u64 = 1_000_000;

    fn words(notices: &[Notice]) -> Vec<String> {
        notices.iter().map(Notice::words).collect()
    }

    #[test]
    fn everything_is_said_once() {
        let mut wishes = Wishes::default();
        wishes.wait_for("Cake", Some(1), Some(eur(1000)));
        wishes.add("Tea", Some(2));
        wishes.list[1].waiting = true;
        let fresh = |item: Item| (item.id, Item { seen: NOW, ..item });
        let mut items: HashMap<u32, Item> =
            [fresh(item(1, "Cake", Some(price(900, 2000)))), fresh(item(2, "Tea", Some(price(2000, 2000))))].into();
        let mut watch = Watch::default();
        assert_eq!(words(&watch.look(&wishes, &items, None, NOW)), ["Cake is €9.00 now", "Tea is out now"]);
        assert!(watch.look(&wishes, &items, None, NOW).is_empty());

        // Another price is news again, but an answer from yesterday is not.
        items.get_mut(&1).unwrap().price = Some(price(800, 2000));
        assert!(watch.look(&wishes, &items, None, NOW + 2 * PAUSE).is_empty());
        assert_eq!(words(&watch.look(&wishes, &items, None, NOW)), ["Cake is €8.00 now"]);

        items.get_mut(&2).unwrap().price = Some(Price { ends: Some(NOW + HOURS), ..price(500, 2000) });
        assert!(matches!(watch.look(&wishes, &items, None, NOW)[..], [Notice::Ending { steam_appid: 2, .. }]));
        assert!(remember_waiting(&mut wishes, &items) && !wishes.list[1].waiting);
        assert!(!remember_waiting(&mut wishes, &items));
    }

    #[test]
    fn free_games_of_the_first_day_are_not_news() {
        let gift = |title: &str, store: &str| Gift { title: title.into(), store: store.into(), ..Gift::default() };
        let mut wishes = Wishes::default();
        let mut watch = Watch::default();
        let mut gifts = vec![gift("Old", "GOG")];
        assert!(watch.look(&wishes, &HashMap::new(), Some(&gifts), NOW).is_empty());
        gifts.extend([gift("New", "GOG"), gift("Tiny", "itch.io"), gift("Mine", "Steam")]);
        gifts.push(Gift { starts: Some(NOW + 5), ..gift("Next week", "GOG") });
        wishes.claim(&gifts[3]);
        assert_eq!(words(&watch.look(&wishes, &HashMap::new(), Some(&gifts), NOW)), ["New is free to keep at GOG"]);
        // It was only announced before.
        assert_eq!(watch.look(&wishes, &HashMap::new(), Some(&gifts), NOW + 6).len(), 1);
    }

    #[test]
    fn looks_rarely_and_backs_off() {
        let mut watch = Watch::default();
        assert!(watch.is_due(NOW));
        watch.plan(false, NOW);
        assert!(!watch.is_due(NOW + PAUSE - 1) && watch.is_due(NOW + PAUSE));
        let mut waits = Vec::new();
        for _ in 0..7 {
            watch.plan(true, NOW);
            waits.push((watch.next - NOW) / HOURS);
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 24, 24]);
        // The clock was in another year.
        assert!(watch.is_due(1));
    }
}
