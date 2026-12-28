//! CheapShark, which compares many stores. Its "pricing data is always in USD" (<https://apidocs.cheapshark.com>) and is
//! what shoppers in the United States pay. Elsewhere those deals are marked [`Deal::us_only`].
use super::*;
use crate::files::hash;

/// What CheapShark knows about the prices of one game. None if it does not know the game for sure.
pub(super) fn compared(title: &str, appid: Option<u32>) -> Result<Option<Value>, String> {
    let id = match appid.map(shark_id_of).transpose()?.flatten() {
        Some(id) => id,
        None => match shark_id(title)? {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    let url = format!("{CHEAPSHARK}/api/1.0/games?id={id}");
    let name = format!("deals-game-{id}.json");
    let mut offers = cached_json(&name, HOUR, &url, |v| v["deals"].is_array())?;
    offers["seen"] = saved_at(&name).into();
    Ok(Some(offers))
}

/// CheapShark's own number for a Steam game. Stores rename games, so this is more reliable than the title.
fn shark_id_of(appid: u32) -> Result<Option<u64>, String> {
    let url = format!("{CHEAPSHARK}/api/1.0/games?steamAppID={appid}");
    let games = cached_json(&format!("deals-app-{appid}.json"), WEEK, &url, Value::is_array)?;
    Ok(number(&games[0]["gameID"]).map(|id| id as u64))
}

fn shark_id(title: &str) -> Result<Option<u64>, String> {
    if match_key(title).is_empty() {
        return Ok(None);
    }
    let url = format!("{CHEAPSHARK}/api/1.0/games?title={}&limit=60", encode(title));
    let name = format!("deals-search-{:016x}.json", hash(title));
    let games = cached_json(&name, HOUR, &url, Value::is_array)?;
    let titles: Vec<String> = list(&games).iter().map(|g| text(&g["external"])).collect();
    let index = matching(title, &titles, false).first().copied();
    Ok(index.and_then(|index| number(&games[index]["gameID"])).map(|id| id as u64))
}

/// Names of the active stores by id.
pub(super) fn stores() -> Result<HashMap<String, String>, String> {
    let url = format!("{CHEAPSHARK}/api/1.0/stores");
    cached_json("stores.json", WEEK, &url, Value::is_array).map(|raw| parse_stores(&raw))
}

fn parse_stores(raw: &Value) -> HashMap<String, String> {
    list(raw)
        .iter()
        .filter(|s| number(&s["isActive"]) == Some(1.0))
        .map(|s| (text(&s["storeID"]), text(&s["storeName"])))
        .filter(|(_, name)| Seller::is_official(name))
        .collect()
}

pub(super) fn parse_offers(raw: &Value, stores: &HashMap<String, String>) -> Vec<Deal> {
    let title = text(&raw["info"]["title"]);
    let mut deals: Vec<Deal> = list(&raw["deals"])
        .iter()
        .filter_map(|item| parse_deal(item, &title, "price", "retailPrice", stores))
        .map(|deal| Deal { seen: raw["seen"].as_u64(), ..deal })
        .collect();
    deals.sort_by(|a, b| a.price.total_cmp(&b.price));
    deals
}

pub(super) fn parse_deal(
    item: &Value,
    title: &str,
    price: &str,
    normal_price: &str,
    stores: &HashMap<String, String>,
) -> Option<Deal> {
    Some(Deal {
        title: title.to_owned(),
        store: stores.get(&text(&item["storeID"]))?.clone(),
        price: number(&item[price])? as f32,
        normal_price: number(&item[normal_price])? as f32,
        currency: "USD".into(),
        savings_percent: number(&item["savings"]).unwrap_or(0.0).round() as u32,
        metacritic: score(&item["metacriticScore"]),
        steam_positive: score(&item["steamRatingPercent"]),
        steam_appid: steam_id(item),
        url: link(item)?,
        ..Deal::default()
    })
}

pub(super) fn steam_id(item: &Value) -> Option<u32> {
    number(&item["steamAppID"]).map(|id| id as u32).filter(|id| *id > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_offers() {
        let stores = parse_stores(&json!([
            {"storeID": "1", "storeName": "Steam", "isActive": 1},
            {"storeID": "2", "storeName": "Closed", "isActive": 0},
        ]));
        let offer = |store: &str, price: &str, id: &str| {
            json!({"storeID": store, "dealID": id, "price": price, "retailPrice": "9.99", "savings": "79.6",
                "metacriticScore": "0", "steamAppID": "400"})
        };
        let raw = json!({"info": {"title": "Portal"}, "deals": [
            offer("1", "9.99", "x"), offer("1", "1.99", "a%2Fb"), offer("2", "1.00", "e"), offer("1", "1.00", "f&evil=1"),
        ]});
        let offers = parse_offers(&raw, &stores);
        assert_eq!(offers.iter().map(|offer| offer.price).collect::<Vec<_>>(), [1.99, 9.99]);
        assert_eq!(offers[0].url, "https://www.cheapshark.com/redirect?dealID=a%2Fb");
        assert_eq!((offers[0].savings_percent, offers[0].metacritic), (80, None));
        assert_eq!((&*offers[0].title, offers[0].steam_appid), ("Portal", Some(400)));
    }
}
