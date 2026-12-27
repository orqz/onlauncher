//! The wishlist inside onlauncher, with a price to wait for per game.
use super::*;
use crate::friends::{Profile, parse_profile};

const API: &str = "https://api.steampowered.com";
/// Nobody looks through more than this.
const MOST: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    pub title: String,
    pub steam_appid: Option<u32>,
    /// Tell the user once it costs this or less.
    pub target: Option<Money>,
    /// Unix seconds.
    pub added: u64,
    /// It was not out yet when it was last looked at.
    pub waiting: bool,
    /// It went under the wished price, at this price and time, and the user has not looked yet.
    pub news: Option<(Money, u64)>,
}

impl Wish {
    pub fn is(&self, title: &str, appid: Option<u32>) -> bool {
        match (self.steam_appid, appid) {
            (Some(mine), Some(theirs)) => mine == theirs,
            _ => match_key(&self.title) == match_key(title),
        }
    }
}

/// How a wish stands today, best first.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// At or under the wished price.
    Under,
    /// This much above it.
    ToGo(Money),
    /// No wished price: just on sale, with the percent saved, or not on sale with 0.
    Saving(u32),
    /// Not out yet, with the day it comes if the store gives one.
    Coming(Option<u64>),
    /// Not sold here, or its price is not known.
    Unknown,
}

impl Standing {
    pub fn of(wish: &Wish, item: Option<&Item>) -> Self {
        let Some(item) = item else { return Standing::Unknown };
        if item.coming {
            return Standing::Coming(item.facts.released);
        }
        let Some(price) = &item.price else { return Standing::Unknown };
        // The wished price may be from before a move to another country.
        match wish.target.as_ref().filter(|target| target.currency == price.now.currency) {
            Some(target) if price.now <= *target => Standing::Under,
            Some(target) => Standing::ToGo(price.now.same(price.now.cents - target.cents)),
            None => Standing::Saving(price.percent),
        }
    }

    fn rank(&self) -> (u8, u64) {
        match self {
            Standing::Under => (0, 0),
            Standing::ToGo(more) => (1, more.cents),
            Standing::Saving(percent) => (2, 100 - u64::from(*percent).min(100)),
            Standing::Coming(day) => (3, day.unwrap_or(u64::MAX)),
            Standing::Unknown => (4, 0),
        }
    }
}

/// What the whole list costs.
#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    pub now: Money,
    /// With every game at the lowest price onlauncher has seen for it.
    pub lowest: Money,
    /// Games without a price, which are not in the sums.
    pub without: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Bought {
    title: String,
    paid: Money,
    normal: Money,
}

/// Saved as `wishes.json`, apart from the settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wishes {
    pub list: Vec<Wish>,
    bought: Vec<Bought>,
    /// Free games the user has got, see [`Gift::id`].
    claimed: BTreeSet<String>,
}

const WORDS: saved::Words = saved::Words {
    older: "Your wishlist was damaged. It is back as it was before the last change.",
    missing: "Your wishlist was missing. It is back as it was before the last change.",
    lost: "Some of your wishlist was damaged and is gone. The damaged file is kept.",
    closed: "Your wishlist can't be read right now. Nothing you change in it is saved.",
};

impl Wishes {
    fn file() -> PathBuf {
        data_dir().join("wishes.json")
    }

    pub fn load() -> Self {
        saved::load(&Self::file(), Some(&WORDS))
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::file();
        if saved::is_closed(&path) { Err(WORDS.closed.into()) } else { write_own(&path, self) }
    }

    pub fn find(&self, title: &str, appid: Option<u32>) -> Option<&Wish> {
        self.list.iter().find(|wish| wish.is(title, appid))
    }

    /// False when it was there already.
    pub fn add(&mut self, title: &str, appid: Option<u32>) -> bool {
        let title = title.trim();
        if match_key(title).is_empty() || self.find(title, appid).is_some() || self.list.len() >= MOST {
            return false;
        }
        self.list.push(Wish { title: title.into(), steam_appid: appid, added: now(), ..Wish::default() });
        true
    }

    /// Gives the wish and its place back, for [`Self::put_back`].
    pub fn remove(&mut self, title: &str, appid: Option<u32>) -> Option<(usize, Wish)> {
        let at = self.list.iter().position(|wish| wish.is(title, appid))?;
        Some((at, self.list.remove(at)))
    }

    pub fn put_back(&mut self, (at, wish): (usize, Wish)) {
        if self.find(&wish.title, wish.steam_appid).is_none() {
            self.list.insert(at.min(self.list.len()), wish);
        }
    }

    /// Puts the game on the list if it is not there yet. None takes the price away.
    pub fn wait_for(&mut self, title: &str, appid: Option<u32>, target: Option<Money>) {
        self.add(title, appid);
        if let Some(wish) = self.list.iter_mut().find(|wish| wish.is(title, appid)) {
            wish.target = target;
        }
    }

    pub fn steam_ids(&self) -> Vec<u32> {
        self.list.iter().filter_map(|wish| wish.steam_appid).collect()
    }

    /// Places in the list, best first.
    pub fn sorted(&self, items: &HashMap<u32, Item>) -> Vec<(usize, Standing)> {
        let standing = |wish: &Wish| Standing::of(wish, wish.steam_appid.and_then(|id| items.get(&id)));
        let mut places: Vec<_> = self.list.iter().map(standing).enumerate().collect();
        places.sort_by_key(|(_, standing)| standing.rank());
        places
    }

    /// None when nothing on the list has a price.
    pub fn totals(&self, items: &HashMap<u32, Item>, histories: &HashMap<u32, History>) -> Option<Totals> {
        let mut totals: Option<Totals> = None;
        let mut without = 0;
        for wish in &self.list {
            let item = wish.steam_appid.and_then(|id| items.get(&id));
            let Some((id, price)) = item.and_then(|item| Some((item.id, &item.price.as_ref()?.now))) else {
                without += 1;
                continue;
            };
            let sum = totals.get_or_insert_with(|| Totals { now: price.same(0), lowest: price.same(0), without: 0 });
            if sum.now.currency != price.currency {
                without += 1;
                continue;
            }
            let seen = histories.get(&id).and_then(|history| history.lowest()).map(|(lowest, _)| lowest);
            let lowest = seen.filter(|lowest| lowest < price).unwrap_or_else(|| price.clone());
            sum.now.cents += price.cents;
            sum.lowest.cents += lowest.cents;
        }
        totals.map(|totals| Totals { without, ..totals })
    }

    // ---- Money saved ----

    /// The user says to have bought it at this price. Only then is it known what was saved. Gives the wish back that
    /// is no longer needed.
    pub fn buy(&mut self, deal: &Deal) -> Option<(usize, Wish)> {
        let wish = self.remove(&deal.title, deal.steam_appid);
        let paid = deal.now();
        let normal = paid.same((deal.normal_price.max(0.0) * 100.0).round() as u64);
        self.bought.push(Bought { title: deal.title.clone(), normal: normal.max_of(&paid), paid });
        wish
    }

    /// It was not bought after all.
    pub fn unbuy(&mut self, deal: &Deal) {
        if let Some(at) = self.bought.iter().rposition(|bought| bought.title == deal.title) {
            self.bought.remove(at);
        }
    }

    /// How much less than the normal prices was paid, per currency.
    pub fn saved(&self) -> Vec<Money> {
        let mut sums: BTreeMap<&str, u64> = BTreeMap::new();
        for bought in &self.bought {
            *sums.entry(&bought.paid.currency).or_default() += bought.normal.cents.saturating_sub(bought.paid.cents);
        }
        sums.into_iter().filter(|(_, cents)| *cents > 0).map(|(code, cents)| Money::new(cents, code)).collect()
    }

    // ---- Free games ----

    pub fn claim(&mut self, gift: &Gift) {
        self.claimed.insert(gift.id());
    }

    pub fn unclaim(&mut self, gift: &Gift) {
        self.claimed.remove(&gift.id());
    }

    pub fn has_claimed(&self, gift: &Gift) -> bool {
        self.claimed.contains(&gift.id())
    }
}

// ---- From Steam ----

/// The public Steam wishlist of a profile: an id, an address or a custom name. A custom name
/// needs the user's own Steam key. Blocking.
pub fn from_steam(profile: &str, config: &Config) -> Result<Vec<Wish>, String> {
    let id = match parse_profile(profile).ok_or("This is not a Steam profile.")? {
        Profile::Id(id) => id,
        Profile::Name(name) => resolve(&name, config)?,
    };
    let bytes = polite::fetch(&format!("{API}/IWishlistService/GetWishlist/v1/?steamid={id}"), JSON_LIMIT)?;
    let raw = serde_json::from_slice(&bytes).unwrap_or_default();
    let mut wishes = parse(&raw);
    if wishes.is_empty() {
        return Err("Steam shows no games on this wishlist. It is empty, or private: set \"Game details\" to public \
                    in Steam's privacy settings."
            .into());
    }
    let ids: Vec<u32> = wishes.iter().filter_map(|wish| wish.steam_appid).collect();
    let answer = ask(&ids, &price_country(config), HOUR);
    for wish in &mut wishes {
        if let Some(item) = wish.steam_appid.and_then(|id| answer.items.get(&id)) {
            (wish.title, wish.waiting) = (item.title.clone(), item.coming);
        }
    }
    // Without a name it cannot be shown.
    wishes.retain(|wish| !wish.title.is_empty());
    match answer.problem {
        Some(problem) if wishes.is_empty() => Err(problem),
        _ => Ok(wishes),
    }
}

fn resolve(name: &str, config: &Config) -> Result<u64, String> {
    let key = config.steam_api_key.as_ref().map(|key| key.reveal().trim()).filter(|key| !key.is_empty());
    let key = key.ok_or("Steam only finds custom names with a key. Use the address with the long number instead.")?;
    let url = format!("{API}/ISteamUser/ResolveVanityURL/v1/?vanityurl={}", encode(name));
    let answer = agent().get(url).header("x-webapi-key", key).call();
    let bytes = receive(answer, JSON_LIMIT)?;
    let raw: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let id = raw["response"]["steamid"].as_str().and_then(|id| id.parse().ok());
    id.ok_or_else(|| "Steam does not know this profile.".into())
}

/// In the user's own order.
fn parse(raw: &Value) -> Vec<Wish> {
    let mut found: Vec<(u64, Wish)> = list(&raw["response"]["items"])
        .iter()
        .take(MOST)
        .filter_map(|item| {
            let id = item["appid"].as_u64().and_then(|id| u32::try_from(id).ok()).filter(|id| *id > 0)?;
            // 0 is for games that were never put in an order.
            let place = item["priority"].as_u64().filter(|place| *place > 0).unwrap_or(u64::MAX);
            let added = item["date_added"].as_u64().unwrap_or(0);
            Some((place, Wish { steam_appid: Some(id), added, ..Wish::default() }))
        })
        .collect();
    found.sort_by_key(|(place, _)| *place);
    found.into_iter().map(|(_, wish)| wish).collect()
}

#[cfg(test)]
mod tests {
    use super::super::seen::tests::history;
    use super::super::steam::tests::{item, price};
    use super::super::tests::eur;
    use super::*;
    use serde_json::json;

    fn wishes(titles: &[&str]) -> Wishes {
        let mut wishes = Wishes::default();
        for (id, title) in (1..).zip(titles) {
            assert!(wishes.add(title, Some(id)));
        }
        wishes
    }

    #[test]
    fn the_same_game_is_there_once() {
        let mut list = wishes(&["Cake", "Tea"]);
        assert!(!list.add("CAKE™", None) && !list.add("Other name", Some(1)) && !list.add(" ™ ", None));
        assert!(list.add("Cake", Some(9)));
        let gone = list.remove("Cake", Some(1)).unwrap();
        assert_eq!((gone.0, list.list.len()), (0, 2));
        list.put_back(gone.clone());
        list.put_back(gone);
        assert_eq!((list.list.len(), list.list[0].title.as_str()), (3, "Cake"));
        list.wait_for("Milk", None, Some(eur(500)));
        assert_eq!(list.find("milk", None).unwrap().target, Some(eur(500)));
    }

    #[test]
    fn the_best_comes_first() {
        let mut list = wishes(&["Unknown", "Coming", "Half off", "Almost", "Cheap", "Dollars"]);
        list.wait_for("Almost", Some(4), Some(eur(900)));
        list.wait_for("Cheap", Some(5), Some(eur(1000)));
        list.wait_for("Dollars", Some(6), Some(Money::new(9999, "USD")));
        let mut items: HashMap<u32, Item> = [(3, 1000), (4, 1000), (5, 1000), (6, 2000)]
            .map(|(id, cents)| (id, item(id, "x", Some(price(cents, 2000)))))
            .into();
        items.insert(2, Item { coming: true, ..item(2, "x", None) });
        let order: Vec<_> =
            list.sorted(&items).into_iter().map(|(at, standing)| (list.list[at].title.as_str(), standing)).collect();
        assert_eq!(
            order,
            [
                ("Cheap", Standing::Under),
                ("Almost", Standing::ToGo(eur(100))),
                ("Half off", Standing::Saving(50)),
                ("Dollars", Standing::Saving(0)),
                ("Coming", Standing::Coming(None)),
                ("Unknown", Standing::Unknown),
            ]
        );
        let histories = [(3, history(&[(1, 700, 2000)])), (4, history(&[(1, 5000, 5000)]))].into();
        assert_eq!(list.totals(&items, &histories), Some(Totals { now: eur(5000), lowest: eur(4700), without: 2 }));
        assert_eq!(Wishes::default().totals(&items, &histories), None);
    }

    #[test]
    fn savings_are_what_was_really_paid() {
        let mut list = wishes(&["Cake"]);
        let deal = |currency: &str| Deal {
            title: "Cake".into(),
            steam_appid: Some(1),
            price: 5.0,
            normal_price: 20.0,
            currency: currency.into(),
            ..Deal::default()
        };
        list.buy(&deal("EUR"));
        list.buy(&deal("EUR"));
        list.buy(&deal("USD"));
        assert!(list.list.is_empty());
        assert_eq!(list.saved(), [eur(3000), Money::new(1500, "USD")]);
        let saved = serde_json::to_vec(&list).unwrap();
        assert_eq!(serde_json::from_slice::<Wishes>(&saved).unwrap(), list);
        assert_eq!(serde_json::from_str::<Wishes>("{}").unwrap(), Wishes::default());
    }

    #[test]
    fn reads_a_steam_wishlist() {
        let raw = json!({"response": {"items": [
            {"appid": 5, "priority": 0, "date_added": 100}, {"appid": 6, "priority": 2}, {"appid": 7, "priority": 1},
            {"appid": -1}, null]}});
        let ids: Vec<_> = parse(&raw).iter().filter_map(|wish| wish.steam_appid).collect();
        assert_eq!(ids, [7, 6, 5]);
        // What a private one looks like.
        assert!(parse(&json!({"response": {}})).is_empty());
        assert!(from_steam("https://example.com/x/y", &Config::default()).is_err());
        assert!(from_steam("somebody", &Config::default()).unwrap_err().contains("key"));
    }
}
