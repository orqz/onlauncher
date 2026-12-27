//! IsThereAnyDeal: the prices of many stores in the user's own currency, the lowest ever, and the
//! bundles a game is in.
//!
//! Only with the user's own free key (<https://isthereanydeal.com/apps/my/>), sent in a header so
//! that it is never part of an address. Nothing is asked without one.
use super::*;

const API: &str = "https://api.isthereanydeal.com";
const SOURCE: &str = "IsThereAnyDeal";
const BAD_KEY: &str = "IsThereAnyDeal did not accept the key. Check it in the settings.";

#[derive(Debug, Default)]
pub(super) struct Local {
    pub offers: Vec<Deal>,
    pub lowest: Option<Lowest>,
    pub bundles: Vec<Bundle>,
}

/// A bundle of a shop such as Humble Bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub title: String,
    pub shop: String,
    pub url: String,
    /// Unix seconds.
    pub ends: Option<u64>,
    /// Cheapest first. Each also brings what the ones before it bring.
    pub tiers: Vec<Tier>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tier {
    pub price: Money,
    pub games: Vec<String>,
}

impl Bundle {
    /// For every tier, how many games in it are new to the user and what each of those costs then.
    pub fn new_games(&self, mine: &Mine) -> Vec<(usize, Option<Money>)> {
        let mut new = 0;
        let mut count = |tier: &Tier| {
            new += tier.games.iter().filter(|title| !mine.has(None, title)).count();
            (new, (new > 0).then(|| tier.price.same(tier.price.cents.div_ceil(new as u64))))
        };
        self.tiers.iter().map(&mut count).collect()
    }
}

pub fn ready(config: &Config) -> bool {
    key(config).is_some()
}

/// Asks IsThereAnyDeal whether it knows the key. Blocking.
pub fn check(config: &Config) -> Check {
    let Some(key) = key(config) else { return Check::Refused(BAD_KEY.into()) };
    let answer = agent().get(format!("{API}/games/lookup/v1?appid=220")).header("ITAD-API-Key", key).call();
    match answer.map_err(refused).and_then(|answer| receive(Ok(answer), JSON_LIMIT)) {
        Ok(_) => Check::Works,
        Err(error) if error == BAD_KEY => Check::Refused(error),
        Err(error) => Check::Unsure(error),
    }
}

fn key(config: &Config) -> Option<&str> {
    config.itad_key.as_ref().map(|key| key.reveal().trim()).filter(|key| !key.is_empty())
}

/// None without a key, or when the service does not know the game. Blocking.
pub(super) fn local(appid: u32, title: &str, country: &str, config: &Config) -> Result<Option<Local>, String> {
    let Some(key) = key(config) else { return Ok(None) };
    let get = |path: &str| {
        let answer = agent().get(format!("{API}/{path}")).header("ITAD-API-Key", key).call();
        receive(Ok(answer.map_err(refused)?), JSON_LIMIT)
    };
    let lookup = format!("games/lookup/v1?appid={appid}");
    let found = cached(&format!("itad-{appid}.json"), WEEK, || get(&lookup), |v| v["found"].is_boolean())?;
    let Some(id) = game_id(&found) else { return Ok(None) };

    let name = format!("itad-{appid}-{country}.json");
    let prices = || {
        let request = agent().post(format!("{API}/games/prices/v3?country={country}")).header("ITAD-API-Key", key);
        receive(Ok(request.send_json([id]).map_err(refused)?), JSON_LIMIT)
    };
    let raw = cached(&name, HOUR, prices, Value::is_array)?;
    let mut local = parse(&raw, title, appid, saved_at(&name));

    let path = format!("games/bundles/v2?id={id}&country={country}");
    // Prices are worth having without the bundles.
    if let Ok(raw) = cached(&format!("itad-bundles-{appid}-{country}.json"), HOUR, || get(&path), Value::is_array) {
        let time = now();
        local.bundles = list(&raw).iter().filter_map(parse_bundle).collect();
        local.bundles.retain(|bundle| bundle.ends.is_none_or(|ends| ends > time));
    }
    Ok(Some(local))
}

/// The error itself is left out, as it could repeat what was sent.
fn refused(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(401 | 403) => BAD_KEY.into(),
        ureq::Error::StatusCode(429) => "IsThereAnyDeal is getting too many requests.".into(),
        ureq::Error::StatusCode(_) => "IsThereAnyDeal has trouble right now.".into(),
        _ => "Could not reach IsThereAnyDeal. Check your internet connection.".into(),
    }
}

fn game_id(found: &Value) -> Option<&str> {
    let id = found["game"]["id"].as_str()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then_some(id)
}

fn parse(raw: &Value, title: &str, appid: u32, seen: Option<u64>) -> Local {
    let game = &raw[0];
    let offers = list(&game["deals"]).iter().filter_map(|deal| parse_offer(deal, title, appid, seen)).collect();
    let lowest = parse_money(&game["historyLow"]["all"]).map(|price| Lowest {
        price,
        when: None,
        known: Known::Ever(SOURCE),
        us_only: false,
    });
    Local { offers, lowest, bundles: Vec::new() }
}

fn parse_offer(deal: &Value, title: &str, appid: u32, seen: Option<u64>) -> Option<Deal> {
    let store = text(&deal["shop"]["name"]);
    if !Seller::is_official(&store) {
        return None;
    }
    let now = parse_money(&deal["price"])?;
    let normal = parse_money(&deal["regular"]).filter(|normal| *normal >= now).unwrap_or_else(|| now.clone());
    Some(Deal {
        title: title.into(),
        store,
        price: now.units(),
        normal_price: normal.units(),
        currency: now.currency,
        savings_percent: number(&deal["cut"]).unwrap_or(0.0).clamp(0.0, 100.0) as u32,
        steam_appid: Some(appid),
        url: safe_link(deal["url"].as_str()?)?,
        seen,
        ..Deal::default()
    })
}

/// None for a bundle without a single price, or from a shop that is not an official one.
fn parse_bundle(raw: &Value) -> Option<Bundle> {
    let shop = text(&raw["page"]["name"]);
    if !Seller::is_official(&shop) {
        return None;
    }
    let mut tiers: Vec<Tier> = list(&raw["tiers"])
        .iter()
        .filter_map(|tier| {
            let games = list(&tier["games"]).iter().map(|game| text(&game["title"])).filter(|title| !title.is_empty());
            Some(Tier { price: parse_money(&tier["price"])?, games: games.collect() })
        })
        .collect();
    tiers.sort_by_key(|tier| tier.price.cents);
    let one_currency = tiers.windows(2).all(|pair| pair[0].price.currency == pair[1].price.currency);
    (one_currency && !tiers.is_empty()).then_some(())?;
    Some(Bundle {
        title: text(&raw["title"]),
        shop,
        url: safe_link(raw["url"].as_str()?)?,
        ends: raw["expiry"].as_str().and_then(rates::read_time),
        tiers,
    })
}

fn parse_money(value: &Value) -> Option<Money> {
    Money::from_units(number(&value["amount"])?, value["currency"].as_str()?)
}

/// Their links lead on to the shop, so nothing else is opened.
fn safe_link(url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    let known = ["itad.link", "isthereanydeal.com"];
    let known = known.iter().any(|name| host == *name || host.ends_with(&format!(".{name}")));
    (known && url.bytes().all(|b| b.is_ascii_graphic())).then(|| url.to_owned())
}

// The answers here are written from memory of the published description. No key was at hand to
// compare them to real ones.
#[cfg(test)]
mod tests {
    use super::super::tests::eur;
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_local_prices() {
        let offer = |shop: &str, amount: f64, url: &str| {
            json!({"shop": {"id": 1, "name": shop}, "price": {"amount": amount, "currency": "EUR"},
                "regular": {"amount": 19.99, "currency": "EUR"}, "cut": 50, "url": url})
        };
        let raw = json!([{"id": "a", "historyLow": {"all": {"amount": 4.99, "currency": "EUR"}}, "deals": [
            offer("Steam", 9.99, "https://itad.link/a/"),
            offer("Fanatical", 8.5, "https://itad.link/b/"),
            offer("Kinguin", 1.0, "https://itad.link/c/"),
            offer("GOG", 1.0, "https://itad.link.example.com/"),
            offer("GOG", 1.0, "http://itad.link/"),
        ]}]);
        let local = parse(&raw, "Cake", 7, Some(5));
        let found: Vec<_> = local.offers.iter().map(|deal| (deal.store.as_str(), deal.now(), deal.us_only)).collect();
        assert_eq!(found, [("Steam", eur(999), false), ("Fanatical", eur(850), false)]);
        assert_eq!(local.lowest.unwrap().price, eur(499));
        let empty = parse(&json!([]), "Cake", 7, None);
        assert!(empty.offers.is_empty() && empty.lowest.is_none());
    }

    #[test]
    fn a_bundle_says_what_a_new_game_costs() {
        let tier = |amount: f64, games: &[&str]| {
            let games: Vec<Value> = games.iter().map(|title| json!({ "title": title })).collect();
            json!({"price": {"amount": amount, "currency": "EUR"}, "games": games})
        };
        let raw = json!({"title": "Tea Time", "page": {"name": "Humble Bundle"}, "url": "https://itad.link/x/",
            "expiry": "2026-12-27T16:00:00+01:00", "tiers": [tier(10.0, &["Tea", "Milk"]), tier(1.0, &["Cake"])]});
        let bundle = parse_bundle(&raw).unwrap();
        let mine = Mine::of([("Cake™", None)]);
        assert_eq!(bundle.new_games(&mine), [(0, None), (2, Some(eur(500)))]);
        assert!(bundle.ends.is_some());
        assert_eq!(parse_bundle(&json!({"page": {"name": "Humble Bundle"}, "tiers": []})), None);
    }

    #[test]
    fn nothing_is_asked_without_a_key() {
        assert!(matches!(local(7, "Cake", "PT", &Config::default()), Ok(None)));
        assert_eq!(game_id(&json!({"game": {"id": "018d937f-07fc"}})), Some("018d937f-07fc"));
        assert_eq!(game_id(&json!({"game": {"id": "a&b"}})), None);
    }
}
