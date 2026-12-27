//! Games that cost nothing for a while: to keep, or only to play for a weekend.
use super::*;

const EPIC: &str = "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions";
const GAMER_POWER: &str = "https://www.gamerpower.com/api/giveaways?platform=pc&type=game";
const HOURS: Duration = Duration::from_secs(3 * 60 * 60);

/// A game to keep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gift {
    pub title: String,
    pub store: String,
    /// Set when it is not free yet. Unix seconds, like the end.
    pub starts: Option<u64>,
    pub ends: Option<u64>,
    /// The hour of the end is known, not only the day.
    pub exact: bool,
    /// What it costs otherwise.
    pub worth: Option<Money>,
    pub url: String,
    /// Has to be shown when it is GamerPower.
    pub source: &'static str,
    pub image: Option<PathBuf>,
}

impl Gift {
    /// The same for one game in one store, whoever told about it.
    pub fn id(&self) -> String {
        format!("{}:{}", match_key(&self.store), match_key(&self.title))
    }

    /// The day it ends, such as "4 January".
    pub fn until(&self) -> Option<String> {
        let ends = self.ends?;
        // Without a time zone the date is taken as it was written, instead of moving it into ours.
        let written = || date_words(Date::from_number((ends / (24 * 60 * 60)) as i64));
        Some(if self.exact { day(ends) } else { written() })
    }

    pub fn is_free(&self, now: u64) -> bool {
        self.starts.is_none_or(|starts| starts <= now) && self.ends.is_none_or(|ends| ends > now)
    }
}

/// Free games of today and those announced, the ones that end first in front, and one sentence if
/// a source is missing. Blocking.
pub fn gifts(country: &str) -> Result<(Vec<Gift>, Option<String>), String> {
    let time = now();
    let url = format!("{EPIC}?locale=en-US&country={country}&allowCountries={country}");
    let name = format!("free-epic-{country}.json");
    let listed = |raw: &Value| raw["data"]["Catalog"]["searchStore"]["elements"].is_array();
    let epic = cached_json(&name, HOURS, &url, listed).map(|raw| parse_epic(&raw, time));
    let others = cached_json("free-others.json", HOURS, GAMER_POWER, Value::is_array).map(|raw| parse_others(&raw));
    if let (Err(error), Err(_)) = (&epic, &others) {
        return Err(error.clone());
    }
    let problem = epic.as_ref().err().or(others.as_ref().err()).cloned();
    let found = join(epic.unwrap_or_default(), others.unwrap_or_default(), time);
    let (mut gifts, art): (Vec<Gift>, Vec<_>) = found.into_iter().unzip();
    for (gift, image) in gifts.iter_mut().zip(download_all(&art)) {
        gift.image = image;
    }
    Ok((gifts, problem))
}

/// Steam games that can be played for free until a moment in Unix seconds, among those that were
/// asked about. Steam has no open list of all of them.
pub fn weekends(items: &HashMap<u32, Item>, now: u64) -> Vec<(u32, u64)> {
    let free = |item: &Item| {
        let (starts, ends) = item.weekend?;
        (starts..ends).contains(&now).then_some((item.id, ends))
    };
    let mut found: Vec<_> = items.values().filter_map(free).collect();
    found.sort_by_key(|&(id, ends)| (ends, id));
    found
}

type Pictured = (Gift, Vec<String>);

/// The store itself knows best, so its own entries win.
fn join(epic: Vec<Pictured>, others: Vec<Pictured>, time: u64) -> Vec<Pictured> {
    let mut seen = HashSet::new();
    let mut found: Vec<Pictured> = epic
        .into_iter()
        .chain(others)
        .filter(|(gift, _)| gift.ends.is_none_or(|ends| ends > time) && seen.insert(gift.id()))
        .collect();
    found.sort_by_key(|(gift, _)| (gift.starts.is_some(), gift.starts, gift.ends.unwrap_or(u64::MAX)));
    found
}

fn parse_epic(raw: &Value, time: u64) -> Vec<Pictured> {
    list(&raw["data"]["Catalog"]["searchStore"]["elements"])
        .iter()
        .filter_map(|game| parse_epic_game(game, time))
        .collect()
}

fn parse_epic_game(game: &Value, time: u64) -> Option<Pictured> {
    let offers = |key: &str| {
        let groups = list(&game["promotions"][key]).iter();
        groups.flat_map(|group| list(&group["promotionalOffers"])).collect::<Vec<_>>()
    };
    let mut times: Vec<(u64, u64)> = [offers("promotionalOffers"), offers("upcomingPromotionalOffers")]
        .concat()
        .into_iter()
        // The share of the price that is left. Others are ordinary sales.
        .filter(|offer| offer["discountSetting"]["discountPercentage"].as_u64() == Some(0))
        .filter_map(|offer| {
            Some((rates::read_time(offer["startDate"].as_str()?)?, rates::read_time(offer["endDate"].as_str()?)?))
        })
        .filter(|&(starts, ends)| starts < ends && ends > time)
        .collect();
    times.sort_unstable();
    let &(starts, ends) = times.first()?;
    let title = Some(text(&game["title"])).filter(|title| !title.is_empty())?;
    let price = &game["price"]["totalPrice"];
    let worth = price["originalPrice"].as_u64().zip(price["currencyCode"].as_str());
    // Epic counts in the smallest unit, which not every currency has hundredths of.
    let worth = worth.filter(|_| price["currencyInfo"]["decimals"].as_u64() == Some(2));
    let gift = Gift {
        title,
        store: "Epic Games Store".into(),
        starts: (starts > time).then_some(starts),
        ends: Some(ends),
        exact: true,
        worth: worth
            .filter(|(cents, code)| *cents > 0 && is_currency(code))
            .map(|(cents, code)| Money::new(cents, code)),
        url: epic_page(game),
        source: "Epic",
        image: None,
    };
    let pictures = list(&game["keyImages"]);
    let art = ["OfferImageWide", "DieselStoreFrontWide", "Thumbnail"].iter();
    let art = art.flat_map(|kind| pictures.iter().filter(move |picture| picture["type"] == **kind));
    Some((gift, art.map(|picture| text(&picture["url"])).collect()))
}

/// The page of the game, or that of all free games when Epic does not say where it is.
fn epic_page(game: &Value) -> String {
    let mapped = |key: &str| game[key][0]["pageSlug"].as_str();
    let whole = game["productSlug"].as_str().map(|slug| slug.trim_end_matches("/home"));
    let name =
        mapped("offerMappings").into_iter().chain(game["catalogNs"]["mappings"][0]["pageSlug"].as_str()).chain(whole);
    let safe = |slug: &&str| !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    match name.into_iter().find(safe) {
        Some(slug) => format!("https://store.epicgames.com/en-US/p/{slug}"),
        None => "https://store.epicgames.com/en-US/free-games".into(),
    }
}

fn parse_others(raw: &Value) -> Vec<Pictured> {
    list(raw).iter().filter_map(parse_other).collect()
}

/// "Memoria (GOG) Giveaway". Only from stores that give the game itself: a "Key Giveaway" is run by
/// someone else, who may want an account or a newsletter for it.
fn parse_other(raw: &Value) -> Option<Pictured> {
    let (title, place) =
        text(&raw["title"]).strip_suffix(" Giveaway")?.rsplit_once(" (").map(|(a, b)| (a.to_owned(), b.to_owned()))?;
    let store = match place.strip_suffix(')')? {
        "Steam" => "Steam",
        "GOG" => "GOG",
        "Epic Games" => "Epic Games Store",
        "Itch.io" | "itch.io" | "itchio" | "Itchio" => "itch.io",
        "IndieGala" => "IndieGala",
        "Ubisoft" => "Ubisoft Store",
        _ => return None,
    };
    let url = text(&raw["open_giveaway_url"]);
    if raw["status"] != "Active" || title.trim().is_empty() || !url.starts_with("https://www.gamerpower.com/") {
        return None;
    }
    let worth = raw["worth"].as_str().and_then(|worth| worth.strip_prefix('$')?.parse().ok());
    let gift = Gift {
        title: title.trim().into(),
        store: store.into(),
        starts: None,
        ends: raw["end_date"].as_str().and_then(rates::read_time),
        // They do not say in which time zone.
        exact: false,
        worth: worth.and_then(|worth| Money::from_units(worth, "USD")),
        url,
        source: "GamerPower",
        image: None,
    };
    Some((gift, vec![text(&raw["image"]), text(&raw["thumbnail"])]))
}

#[cfg(test)]
mod tests {
    use super::super::steam::tests::item;
    use super::*;
    use serde_json::json;

    const NOON: u64 = 1_798_372_800;

    fn epic(title: &str, slug: &str, now: Value, next: Value) -> Value {
        json!({"title": title, "productSlug": slug, "offerMappings": [], "catalogNs": {"mappings": []},
            "keyImages": [{"type": "OfferImageWide", "url": "https://cdn1.epicgames.com/a.jpg"}],
            "price": {"totalPrice": {"originalPrice": 2499, "currencyCode": "EUR", "currencyInfo": {"decimals": 2}}},
            "promotions": {"promotionalOffers": now, "upcomingPromotionalOffers": next}})
    }

    fn offer(start: &str, end: &str, left: u32) -> Value {
        json!([{"promotionalOffers": [{"startDate": start, "endDate": end, "discountSetting": {"discountPercentage": left}}]}])
    }

    #[test]
    fn tells_today_from_next_week() {
        let today = offer("2026-12-26T16:00:00.000Z", "2026-12-27T16:00:00.000Z", 0);
        let next = offer("2026-12-27T16:00:00.000Z", "2026-12-28T16:00:00.000Z", 0);
        let sale = offer("2026-12-26T16:00:00.000Z", "2026-12-29T16:00:00.000Z", 40);
        let raw = json!({"data": {"Catalog": {"searchStore": {"elements": [
            epic("Later", "[]", json!([]), next),
            epic("Now", "now-e0ea49/home", today, json!([])),
            epic("Only cheaper", "x", sale, json!([])),
            {"title": "No promotions", "promotions": null}, null]}}}});
        let found = parse_epic(&raw, NOON);
        let about: Vec<_> =
            found.iter().map(|(gift, _)| (gift.title.as_str(), gift.is_free(NOON), gift.url.as_str())).collect();
        assert_eq!(
            about,
            [
                ("Later", false, "https://store.epicgames.com/en-US/free-games"),
                ("Now", true, "https://store.epicgames.com/en-US/p/now-e0ea49"),
            ]
        );
        assert_eq!(found[1].0.worth, Some(Money::new(2499, "EUR")));

        let other = |title: &str, end: &str| {
            json!({"title": title, "status": "Active", "worth": "$19.99", "end_date": end,
                "open_giveaway_url": "https://www.gamerpower.com/open/x", "image": "https://www.gamerpower.com/x.jpg"})
        };
        let others = parse_others(&json!([
            other("Now (Epic Games) Giveaway", "2026-12-27 23:59:00"),
            other("Memoria (GOG) Giveaway", "2026-12-28 23:59:00"),
            other("Old (GOG) Giveaway", "2026-12-20 23:59:00"),
            other("Pi (Remix) (Itch.io) Giveaway", "N/A"),
            other("Realms (Steam) Key Giveaway", "N/A"),
            other("Bash (Stove) Giveaway", "N/A"),
        ]));
        let all = join(found, others, NOON);
        assert_eq!(all[1].0.until().as_deref(), Some("28 December"));
        let order: Vec<_> = all.iter().map(|(gift, _)| (gift.title.as_str(), gift.source)).collect();
        assert_eq!(
            order,
            [("Now", "Epic"), ("Memoria", "GamerPower"), ("Pi (Remix)", "GamerPower"), ("Later", "Epic")]
        );
    }

    #[test]
    fn claimed_games_stay_claimed() {
        let gift = Gift { title: "Memoria".into(), store: "GOG".into(), ..Gift::default() };
        let mut wishes = Wishes::default();
        wishes.claim(&gift);
        let again = Gift { title: "MEMORIA™".into(), ends: Some(5), ..gift };
        assert!(wishes.has_claimed(&again));
        wishes.unclaim(&again);
        assert!(!wishes.has_claimed(&again));
    }

    #[test]
    fn a_weekend_is_not_a_gift() {
        let with = |id, weekend| (id, Item { weekend, ..item(id, "x", None) });
        let items = [with(1, Some((10, 20))), with(2, Some((30, 40))), with(3, None)].into();
        assert_eq!(weekends(&items, 15), [(1, 20)]);
    }
}
