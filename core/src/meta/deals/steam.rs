//! What Steam sells and for how much, asked for up to fifty games at a time.
//!
//! One file per country holds every answer, so a game that turns up in the deals, on the wishlist
//! and in a search is asked about once.
use super::*;

const BROWSE: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
const AT_ONCE: usize = 50;
const TAGS: usize = 12;
/// Games in the file, and how long one stays there unused.
const KEPT: usize = 4000;
const KEPT_FOR: u64 = 60 * 24 * 60 * 60;
/// Games that always have a price, to learn which currency a country pays in.
const PRICED: &str = "620,1145360,413150";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub now: Money,
    pub normal: Money,
    pub percent: u32,
    /// When the sale is over, in Unix seconds.
    pub ends: Option<u64>,
}

/// One of the ways to buy a game: the plain one, a larger edition, or a bundle with other games.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub title: String,
    /// Steam's number for a bundle. None for a package.
    pub bundle: Option<u32>,
    pub games: u32,
    pub price: Price,
}

/// A game, or something for one, in the store of one country.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: u32,
    /// When the store was asked, in Unix seconds.
    pub seen: u64,
    /// Empty when the store does not show it in this country.
    pub title: String,
    /// Not out yet.
    pub coming: bool,
    /// Costs nothing at any time.
    pub free: bool,
    /// Start and end of a free weekend, in Unix seconds.
    pub weekend: Option<(u64, u64)>,
    pub price: Option<Price>,
    pub choices: Vec<Choice>,
    /// Percentage of good reviews.
    pub positive: Option<u32>,
    pub facts: Facts,
}

impl Item {
    /// None when there is no price.
    pub fn deal(&self) -> Option<Deal> {
        let price = self.price.as_ref()?;
        Some(Deal {
            title: self.title.clone(),
            store: "Steam".into(),
            price: price.now.units(),
            normal_price: price.normal.units(),
            currency: price.now.currency.clone(),
            savings_percent: price.percent,
            steam_positive: self.positive,
            steam_appid: Some(self.id),
            url: format!("{STEAM}/app/{}/", self.id),
            ends: price.ends,
            seen: Some(self.seen),
            facts: Some(self.facts.clone()),
            ..Deal::default()
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// By Steam id. Those that could not be asked about now are as old as their `seen` says.
    pub items: HashMap<u32, Item>,
    /// One sentence when Steam could not be asked.
    pub problem: Option<String>,
}

/// Prices and facts, not older than `max_age` if Steam answers. Blocking.
pub fn ask(ids: &[u32], country: &str, max_age: Duration) -> Answer {
    // Also keeps two threads from asking the same.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());

    let path = cache_dir().join(format!("items-{country}.json"));
    let bytes = fs::read(&path).unwrap_or_default();
    let mut known: HashMap<u32, Item> = serde_json::from_slice(&bytes).unwrap_or_default();
    let time = now();
    let due = due(ids, &known, time, max_age.as_secs());

    let mut problem = None;
    let mut fresh = Vec::new();
    if !due.is_empty() {
        match currency(country) {
            Ok(currency) => {
                for ids in due.chunks(AT_ONCE) {
                    let answer = polite::fetch(&address(ids, country), JSON_LIMIT);
                    match answer.and_then(|bytes| read(&bytes, &currency, time)) {
                        Ok(items) => fresh.extend(items),
                        Err(error) => {
                            problem = Some(error);
                            break;
                        }
                    }
                }
            }
            Err(error) => problem = Some(error),
        }
    }
    if !fresh.is_empty() {
        seen::note(&fresh);
        known.extend(fresh.into_iter().map(|item| (item.id, item)));
        tidy(&mut known, time);
        // Without the file the next question is only slower.
        let _ = serde_json::to_vec(&known).map(|bytes| write_atomic(&path, &bytes));
    }
    let items = ids.iter().filter_map(|id| Some((*id, known.remove(id)?))).collect();
    Answer { items, problem }
}

/// The ids to ask about, each once.
fn due(ids: &[u32], known: &HashMap<u32, Item>, time: u64, max_age: u64) -> Vec<u32> {
    let mut asked = HashSet::new();
    // An answer from the future comes from a clock that was wrong.
    let fresh = |item: &Item| item.seen <= time && time - item.seen < max_age;
    let due = ids.iter().filter(|id| **id > 0 && !known.get(id).is_some_and(fresh));
    due.copied().filter(|id| asked.insert(*id)).collect()
}

fn tidy(known: &mut HashMap<u32, Item>, time: u64) {
    known.retain(|_, item| time.saturating_sub(item.seen) < KEPT_FOR);
    if known.len() > KEPT {
        let mut times: Vec<u64> = known.values().map(|item| item.seen).collect();
        times.sort_unstable();
        let oldest = times[times.len() - KEPT];
        known.retain(|_, item| item.seen >= oldest);
    }
}

fn address(ids: &[u32], country: &str) -> String {
    let ids: Vec<Value> = ids.iter().map(|id| serde_json::json!({ "appid": id })).collect();
    question(ids, country, false)
}

fn question(ids: Vec<Value>, country: &str, contents: bool) -> String {
    let input = serde_json::json!({
        "ids": ids,
        "context": { "language": "english", "country_code": country },
        "data_request": {
            "include_release": true,
            "include_platforms": true,
            "include_all_purchase_options": true,
            "include_tag_count": TAGS,
            "include_reviews": true,
            "include_basic_info": true,
            "include_included_items": contents,
        },
    });
    format!("{BROWSE}?input_json={}", encode(&input.to_string()))
}

/// A bundle and what is in it. Blocking.
pub(super) fn bundle(id: u32, country: &str) -> Result<(Price, Vec<Item>), String> {
    let currency = currency(country)?;
    let url = question(vec![serde_json::json!({ "bundleid": id })], country, true);
    let name = format!("bundle-{id}-{country}.json");
    let raw = cached_json(&name, HOUR, &url, |v| v["response"]["store_items"].is_array())?;
    let time = saved_at(&name).unwrap_or_else(now);
    parse_bundle(&raw, &currency, time).ok_or_else(|| "Steam does not say what is in this bundle.".into())
}

fn parse_bundle(raw: &Value, currency: &str, time: u64) -> Option<(Price, Vec<Item>)> {
    let item = list(&raw["response"]["store_items"]).first()?;
    let price = parse_price(&item["best_purchase_option"], currency)?;
    let inside = list(&item["included_items"]["included_apps"]).iter();
    let inside: Vec<Item> = inside.filter_map(|item| parse(item, currency, time)).collect();
    // A game left out here would make the bundle look worse than it is.
    let whole = inside.len() == list(&item["included_appids"]).len();
    (whole && !inside.is_empty()).then_some((price, inside))
}

/// What the prices of a country are in. The store answer above does not say it outright.
pub(crate) fn currency(country: &str) -> Result<String, String> {
    let name = format!("currency-{country}.json");
    let url = format!("{STEAM}/api/appdetails?appids={PRICED}&cc={country}&filters=price_overview");
    let raw = cached_json(&name, WEEK, &url, |v| parse_currency(v).is_some())?;
    parse_currency(&raw).ok_or_else(|| "Steam does not say which currency its prices are in.".into())
}

fn parse_currency(raw: &Value) -> Option<String> {
    let mut entries = raw.as_object()?.values();
    entries.find_map(|entry| {
        let code = entry["data"]["price_overview"]["currency"].as_str()?;
        is_currency(code).then(|| code.to_owned())
    })
}

fn read(bytes: &[u8], currency: &str, time: u64) -> Result<Vec<Item>, String> {
    let raw: Value = serde_json::from_slice(bytes).unwrap_or_default();
    let items = raw["response"]["store_items"].as_array().ok_or("Steam's answer could not be read.")?;
    Ok(items.iter().filter_map(|item| parse(item, currency, time)).collect())
}

/// None when it is not about a game Steam has a number for.
fn parse(raw: &Value, currency: &str, time: u64) -> Option<Item> {
    let id = raw["id"].as_u64().and_then(|id| u32::try_from(id).ok()).filter(|id| *id > 0)?;
    if raw["item_type"].as_u64() != Some(0) {
        return None;
    }
    if raw["success"].as_u64() != Some(1) || raw["visible"] == false {
        // Kept, so that it is not asked about again and again.
        return Some(Item { id, seen: time, ..Item::default() });
    }
    let choices: Vec<Choice> = list(&raw["purchase_options"])
        .iter()
        .take(12)
        .filter_map(|option| {
            Some(Choice {
                title: text(&option["purchase_option_name"]),
                bundle: option["bundleid"].as_u64().and_then(|id| id.try_into().ok()),
                games: option["included_game_count"].as_u64().unwrap_or(0).min(999) as u32,
                price: parse_price(option, currency)?,
            })
        })
        .collect();
    let free = raw["is_free"] == true;
    let reviews = &raw["reviews"]["summary_filtered"];
    let count = reviews["review_count"].as_u64().unwrap_or(0).min(u32::MAX.into()) as u32;
    let weekend = &raw["free_weekend"];
    Some(Item {
        id,
        seen: time,
        title: text(&raw["name"]),
        coming: raw["is_coming_soon"] == true || raw["release"]["is_coming_soon"] == true,
        free,
        weekend: moment(&weekend["start_time"]).zip(moment(&weekend["end_time"])),
        // What a free game sells is not the game.
        price: parse_price(&raw["best_purchase_option"], currency).filter(|_| !free),
        choices,
        positive: (count > 0).then(|| score(&reviews["percent_positive"])).flatten(),
        facts: parse_facts(raw, count),
    })
}

fn parse_facts(raw: &Value, reviews: u32) -> Facts {
    let has = |group: &str, wanted: &[u64]| {
        let ids = list(&raw["categories"][group]).iter().filter_map(Value::as_u64);
        ids.into_iter().any(|id| wanted.contains(&id))
    };
    let release = &raw["release"];
    let platforms = &raw["platforms"];
    Facts {
        kind: match raw["type"].as_u64() {
            Some(0) => Kind::Game,
            Some(4) => Kind::Dlc,
            _ => Kind::Other,
        },
        reviews,
        // Categories as on <https://partner.steamgames.com/doc/store/categories>.
        controller: has("controller_categoryids", &[28]),
        linux: platforms["steamos_linux"] == true,
        deck: match platforms["steam_deck_compat_category"].as_u64() {
            Some(1) => Deck::Unsupported,
            Some(2) => Deck::Playable,
            Some(3) => Deck::Verified,
            _ => Deck::Unknown,
        },
        // "Adult only sexual content" and "frequent nudity or sexual content".
        adult: list(&raw["content_descriptorids"]).iter().any(|id| matches!(id.as_u64(), Some(3 | 4))),
        couch: has("supported_player_categoryids", &[24, 37, 39]),
        released: moment(&release["steam_release_date"]),
        tags: list(&raw["tagids"]).iter().filter_map(|id| id.as_u64()?.try_into().ok()).take(TAGS).collect(),
        series: list(&raw["basic_info"]["franchises"]).first().map(|series| text(&series["name"])),
    }
}

fn moment(value: &Value) -> Option<u64> {
    value.as_u64().filter(|time| (1..1 << 40).contains(time))
}

/// None without a price, or with one in another currency than expected.
pub(crate) fn parse_price(option: &Value, currency: &str) -> Option<Price> {
    // Countries do join the euro, and the currency was looked up days ago.
    let written = option["formatted_final_price"].as_str().unwrap_or_default();
    if written.contains('€') != (currency == "EUR") {
        return None;
    }
    let cents = |key: &str| number(&option[key]).filter(|cents| (0.0..1e14).contains(cents)).map(|cents| cents as u64);
    let now = cents("final_price_in_cents")?;
    let normal = cents("original_price_in_cents").unwrap_or(now).max(now);
    let ends = list(&option["active_discounts"]).iter().filter_map(|sale| moment(&sale["discount_end_date"])).min();
    Some(Price {
        now: Money::new(now, currency),
        normal: Money::new(normal, currency),
        percent: number(&option["discount_pct"]).unwrap_or(0.0).clamp(0.0, 100.0) as u32,
        ends,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn price(now: u64, normal: u64) -> Price {
        let percent = (100 - now * 100 / normal.max(1)) as u32;
        Price { now: Money::new(now, "EUR"), normal: Money::new(normal, "EUR"), percent, ends: None }
    }

    pub fn item(id: u32, title: &str, price: Option<Price>) -> Item {
        Item { id, title: title.into(), price, seen: 1_000, ..Item::default() }
    }

    fn option(cents: &str, name: &str) -> Value {
        json!({"packageid": 1, "purchase_option_name": name, "final_price_in_cents": cents,
            "original_price_in_cents": "2450", "formatted_final_price": "6,12€", "discount_pct": 75,
            "active_discounts": [{"discount_end_date": 1799085600}, {"discount_end_date": 1899085600}],
            "included_game_count": 1})
    }

    #[test]
    fn reads_an_item() {
        let raw = json!({"item_type": 0, "id": 7, "success": 1, "visible": true, "name": "Lamp &amp; Quest", "type": 0,
            "tagids": [19, 122], "categories": {"supported_player_categoryids": [2, 39], "controller_categoryids": [28]},
            "reviews": {"summary_filtered": {"review_count": 289570, "percent_positive": 97}},
            "basic_info": {"franchises": [{"name": "Lamps"}]},
            "release": {"steam_release_date": 1600353507},
            "platforms": {"steamos_linux": true, "steam_deck_compat_category": 3},
            "best_purchase_option": option("612", "Lamp Quest"),
            "purchase_options": [option("612", "Lamp Quest"), {"bundleid": 9, "formatted_final_price": "€"}, null]});
        let item = parse(&raw, "EUR", 50).unwrap();
        assert_eq!((item.title.as_str(), item.positive, item.choices.len()), ("Lamp & Quest", Some(97), 1));
        let deal = item.deal().unwrap();
        assert_eq!((deal.now(), deal.savings_percent, deal.ends), (Money::new(612, "EUR"), 75, Some(1799085600)));
        assert_eq!((deal.seen, deal.url.as_str()), (Some(50), "https://store.steampowered.com/app/7/"));
        let facts = deal.facts.unwrap();
        assert!(facts.controller && facts.linux && facts.couch);
        assert_eq!((facts.deck, facts.kind, facts.series.as_deref()), (Deck::Verified, Kind::Game, Some("Lamps")));

        // The country joined the euro since the currency was looked up.
        assert_eq!(parse(&raw, "BGN", 50).unwrap().price, None);
    }

    #[test]
    fn odd_items_do_no_harm() {
        let gone = json!({"item_type": 0, "id": 9, "success": 15, "visible": false, "name": ""});
        assert_eq!(parse(&gone, "EUR", 5), Some(Item { id: 9, seen: 5, ..Item::default() }));
        let free =
            json!({"item_type": 0, "id": 9, "success": 1, "is_free": true, "best_purchase_option": option("1", "x")});
        assert!(parse(&free, "EUR", 5).unwrap().price.is_none());
        let coming = json!({"item_type": 0, "id": 9, "success": 1, "release": {"is_coming_soon": true},
            "reviews": {"summary_filtered": {"review_count": 0, "percent_positive": 0}}, "type": 11});
        let coming = parse(&coming, "EUR", 5).unwrap();
        assert!(coming.coming && coming.positive.is_none() && coming.deal().is_none());
        assert_eq!(coming.facts.kind, Kind::Other);
        for nonsense in [json!(null), json!([]), json!({"id": -1}), json!({"item_type": 2, "id": 4, "success": 1})] {
            assert_eq!(parse(&nonsense, "EUR", 5), None);
        }
        assert!(read(b"<html>", "EUR", 5).is_err());
        assert!(read(br#"{"response":{"store_items":[]}}"#, "EUR", 5).unwrap().is_empty());
    }

    #[test]
    fn asks_only_about_what_is_old() {
        let known = [(1, item(1, "a", None)), (2, Item { seen: 100, ..item(2, "b", None) })].into();
        assert_eq!(due(&[1, 2, 3, 3, 0], &known, 1_050, 60), [2, 3]);
        // The clock went back.
        assert_eq!(due(&[1], &known, 900, 60), [1]);
        assert!(address(&[1, 2], "PT").starts_with(BROWSE));
    }

    #[test]
    fn the_file_stays_small() {
        let mut known: HashMap<u32, Item> = (0..KEPT as u32 + 50)
            .map(|id| (id, Item { id, seen: 10_000_000 + u64::from(id), ..Item::default() }))
            .collect();
        known.insert(99_999, Item::default());
        tidy(&mut known, 10_000_000);
        assert_eq!(known.len(), KEPT);
        assert!(!known.contains_key(&0) && !known.contains_key(&99_999));
    }

    #[test]
    fn a_bundle_must_be_complete() {
        let app = |id: u32| json!({"item_type": 0, "id": id, "success": 1, "best_purchase_option": option("612", "x")});
        let mut raw = json!({"response": {"store_items": [{"item_type": 2, "id": 3, "included_appids": [1, 2],
            "best_purchase_option": option("900", "Both"), "included_items": {"included_apps": [app(1), app(2)]}}]}});
        let (price, inside) = parse_bundle(&raw, "EUR", 5).unwrap();
        assert_eq!((price.now.cents, inside.len()), (900, 2));
        raw["response"]["store_items"][0]["included_appids"] = json!([1, 2, 3]);
        assert!(parse_bundle(&raw, "EUR", 5).is_none());
        assert!(parse_bundle(&json!({}), "EUR", 5).is_none());
    }

    #[test]
    fn finds_the_currency() {
        let raw =
            json!({"1": {"success": false}, "2": {"data": []}, "3": {"data": {"price_overview": {"currency": "EUR"}}}});
        assert_eq!(parse_currency(&raw).as_deref(), Some("EUR"));
        assert_eq!(parse_currency(&json!({"3": {"data": {"price_overview": {"currency": "€"}}}})), None);
    }
}
