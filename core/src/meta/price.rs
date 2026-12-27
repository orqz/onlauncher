//! Prices in the user's own country and currency.
//!
//! - Steam answers for the country in its `cc` parameter, in the currency it
//!   charges there. The store API has no official documentation; the currencies
//!   are at <https://partner.steamgames.com/doc/store/pricing/currencies>.
//! - CheapShark compares many stores, but its "pricing data is always in USD"
//!   (<https://apidocs.cheapshark.com>) and is what shoppers in the United
//!   States pay. Elsewhere those deals are marked [`Deal::us_only`].
//!
//! Prices are never converted: stores set them per country, so an exchange
//! rate would give a price nobody can pay.
use super::*;

const HOME: &str = "US";
/// How many of the top deals may come from Steam, leaving room for other stores.
const STEAM_DEALS: usize = 16;

/// Two-letter code of the country to show prices for: the one in the settings,
/// else the system's. The network is never asked.
pub fn price_country(config: &Config) -> String {
    let chosen = config.country.as_deref().and_then(country_code);
    chosen.or_else(system_country).unwrap_or_else(|| HOME.into())
}

/// Best current deals for a [`price_country`]: local prices first, then those
/// known only for the United States. Blocking.
pub fn top_deals_in(country: &str) -> Result<Vec<Deal>, String> {
    if country == HOME {
        return top_deals();
    }
    let steam = steam_deals(country);
    let others = top_deals_raw().and_then(|raw| {
        let mut stores = stores()?;
        stores.retain(|_, name| name != "Steam");
        Ok(parse_top_deals(&raw, &stores))
    });
    if steam.is_empty() {
        others.as_ref().map_err(String::clone)?;
    }
    Ok(with_images(merge(steam, others.unwrap_or_default())))
}

/// Current offers for one game in a [`price_country`]: the local price first,
/// then those known only for the United States, cheapest first. Blocking.
pub fn offers_in(game: &Game, country: &str) -> Result<Vec<Deal>, String> {
    if country == HOME {
        return deals_for(game.original_title());
    }
    let steam = sure_appid(game).and_then(|id| steam_offer(id, game.original_title(), country));
    let mut offers = merge_offers(steam, deals_for(game.original_title()))?;
    if let Some(first) = offers.first_mut().filter(|o| o.image.is_none())
        && let Some(id) = game.steam_appid
    {
        first.image = image(&cache_dir(), &format!("{STEAM_ART}/{id}/header.jpg"));
    }
    Ok(offers)
}

/// An amount as people write it, e.g. "€9.75", "8.09 zł" or "¥1,400".
/// The interface is in English, so digits are grouped the English way.
pub fn money(amount: f32, currency: &str) -> String {
    if amount < 0.005 {
        return "Free".into();
    }
    let (before, after, whole) = match currency {
        "USD" => ("$", "", false),
        "EUR" => ("€", "", false),
        "GBP" => ("£", "", false),
        "AUD" => ("A$", "", false),
        "BRL" => ("R$", "", false),
        "CAD" => ("CA$", "", false),
        "HKD" => ("HK$", "", false),
        "ILS" => ("₪", "", false),
        "MXN" => ("MX$", "", false),
        "NOK" => ("", " kr", false),
        "NZD" => ("NZ$", "", false),
        "PHP" => ("₱", "", false),
        "PLN" => ("", " zł", false),
        "RUB" => ("", " ₽", false),
        "SGD" => ("S$", "", false),
        "THB" => ("฿", "", false),
        "CNY" => ("CN¥", "", false),
        // Steam charges these in whole units only.
        "CLP" => ("CLP$", "", true),
        "COP" => ("COL$", "", true),
        "CRC" => ("₡", "", true),
        "IDR" => ("Rp ", "", true),
        "INR" => ("₹", "", true),
        "JPY" => ("¥", "", true),
        "KRW" => ("₩", "", true),
        "KZT" => ("", " ₸", true),
        "TWD" => ("NT$", "", true),
        "UAH" => ("", " ₴", true),
        "UYU" => ("$U ", "", true),
        "VND" => ("", " ₫", true),
        _ => return format!("{currency} {}", grouped(amount, false)),
    };
    format!("{before}{}{after}", grouped(amount, whole))
}

fn grouped(amount: f32, whole: bool) -> String {
    let digits = format!("{amount:.2}");
    let (units, cents) = digits.split_once('.').unwrap_or((&digits, "00"));
    let mut out = String::new();
    for (index, digit) in units.chars().enumerate() {
        if index > 0 && (units.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    // Better an unusual price than a wrong one.
    if !whole || cents != "00" {
        out.push('.');
        out.push_str(cents);
    }
    out
}

// ---- Country ----

fn country_code(value: &str) -> Option<String> {
    let value = value.trim();
    let valid = value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic());
    valid.then(|| value.to_ascii_uppercase())
}

/// The region chosen in the Windows settings.
#[cfg(windows)]
fn system_country() -> Option<String> {
    let read = |path: &str, name: &str| {
        let key = windows_registry::CURRENT_USER.open(path).ok()?;
        key.get_string(name).ok()
    };
    read(r"Control Panel\International\Geo", "Name")
        .and_then(|name| country_code(&name))
        .or_else(|| read(r"Control Panel\International", "LocaleName").and_then(|l| locale_country(&l)))
}

/// The time zone comes first: many people outside the United States run their
/// system in American English, but a clock is set to where one lives.
#[cfg(not(windows))]
fn system_country() -> Option<String> {
    let table = fs::read_to_string("/usr/share/zoneinfo/zone.tab").unwrap_or_default();
    let link = fs::read_link("/etc/localtime").ok();
    let zones = [
        std::env::var("TZ").ok(),
        link.map(|path| path.to_string_lossy().into_owned()),
        fs::read_to_string("/etc/timezone").ok(),
    ];
    let mut zones = zones.into_iter().flatten();
    zones.find_map(|zone| zone_country(&zone, &table)).or_else(|| {
        let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        // The first one set is the one in force.
        let locale = ["LC_ALL", "LC_MONETARY", "LANG"].into_iter().find_map(set)?;
        locale_country(&locale)
    })
}

/// Looks up a zone such as "Europe/Lisbon", or a path ending in one, in the
/// system's `zone.tab`.
#[cfg_attr(windows, allow(dead_code))]
fn zone_country(zone: &str, table: &str) -> Option<String> {
    let zone = zone.trim().trim_start_matches(':');
    let zone = zone.split_once("zoneinfo/").map_or(zone, |(_, name)| name);
    table.lines().filter(|line| !line.starts_with('#')).find_map(|line| {
        let mut columns = line.split('\t');
        let country = columns.next()?;
        (columns.nth(1)? == zone).then(|| country_code(country))?
    })
}

/// Reads "pt_BR.UTF-8" as well as "zh-Hans-CN".
fn locale_country(locale: &str) -> Option<String> {
    let name = locale.split(['.', '@']).next()?;
    name.split(['_', '-']).skip(1).find_map(country_code)
}

// ---- Steam ----

/// Discounted games on Steam: the store's own picks, then well rated deals
/// that CheapShark knows of, each at its local price.
fn steam_deals(country: &str) -> Vec<(Deal, Vec<String>)> {
    let url = format!("{STEAM}/api/featuredcategories?cc={country}&l=en");
    let name = format!("deals-steam-{country}.json");
    let featured = cached_json(&name, HOUR, &url, |v| v["specials"]["items"].is_array());
    let mut deals = featured.map(|raw| parse_featured(&raw)).unwrap_or_default();

    let url = format!("{CHEAPSHARK}/api/1.0/deals?storeID=1&sortBy=DealRating&onSale=1&pageSize=30");
    if let Ok(picks) = cached_json("deals-steam-picks.json", HOUR, &url, Value::is_array) {
        let ids: Vec<String> = list(&picks).iter().filter_map(steam_id).map(|id| id.to_string()).collect();
        // Several games per request are allowed only when asking for prices alone.
        let url = prices_url(&ids.join(","), country);
        let name = format!("deals-steam-prices-{country}.json");
        if !ids.is_empty()
            && let Ok(prices) = cached_json(&name, HOUR, &url, Value::is_object)
        {
            deals.extend(parse_picks(&picks, &prices));
        }
    }
    deals
}

/// `None` when the game is free or not sold in that country.
fn steam_offer(appid: u32, title: &str, country: &str) -> Result<Option<Deal>, String> {
    let key = appid.to_string();
    let name = format!("price-{appid}-{country}.json");
    let raw = cached_json(&name, HOUR, &prices_url(&key, country), |v| v[&key]["success"].is_boolean())?;
    Ok(parse_price(appid, title, &raw[&key]))
}

fn prices_url(ids: &str, country: &str) -> String {
    format!("{STEAM}/api/appdetails?appids={ids}&cc={country}&filters=price_overview")
}

pub(super) fn steam_id(item: &Value) -> Option<u32> {
    number(&item["steamAppID"]).map(|id| id as u32).filter(|id| *id > 0)
}

fn parse_featured(raw: &Value) -> Vec<(Deal, Vec<String>)> {
    let sections = ["specials", "top_sellers"].iter();
    sections
        .flat_map(|section| list(&raw[*section]["items"]))
        // Other types are bundles, whose ids are not game ids.
        .filter(|item| number(&item["type"]) == Some(0.0))
        .filter_map(|item| {
            let id = number(&item["id"])? as u32;
            let deal = steam_deal(
                id,
                text(&item["name"]),
                [&item["final_price"], &item["original_price"], &item["discount_percent"], &item["currency"]],
            )?;
            let art = vec![format!("{STEAM_ART}/{id}/header.jpg"), text(&item["header_image"])];
            (deal.savings_percent > 0).then_some((deal, art))
        })
        .collect()
}

fn parse_picks(picks: &Value, prices: &Value) -> Vec<(Deal, Vec<String>)> {
    list(picks)
        .iter()
        .filter_map(|item| {
            let id = steam_id(item)?;
            let mut deal = parse_price(id, &text(&item["title"]), &prices[id.to_string()])?;
            deal.url = deals::link(item).unwrap_or(deal.url);
            deal.metacritic = score(&item["metacriticScore"]);
            deal.steam_positive = score(&item["steamRatingPercent"]);
            // A sale in the United States is not always one elsewhere.
            (deal.savings_percent > 0).then(|| (deal, deal_art(item)))
        })
        .collect()
}

fn parse_price(appid: u32, title: &str, entry: &Value) -> Option<Deal> {
    let price = &entry["data"]["price_overview"];
    let parts = [&price["final"], &price["initial"], &price["discount_percent"], &price["currency"]];
    steam_deal(appid, title.to_owned(), parts)
}

/// `parts` are the price, normal price, discount and currency. Steam counts in
/// hundredths for every currency, even the yen.
fn steam_deal(appid: u32, title: String, parts: [&Value; 4]) -> Option<Deal> {
    let [price, normal_price, discount, currency] = parts;
    let currency = text(currency);
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let price = number(price)? / 100.0;
    Some(Deal {
        title,
        store: "Steam".into(),
        price: price as f32,
        normal_price: number(normal_price).map_or(price, |n| n / 100.0) as f32,
        currency,
        savings_percent: number(discount).unwrap_or(0.0) as u32,
        steam_appid: Some(appid),
        url: format!("{STEAM}/app/{appid}/"),
        ..Deal::default()
    })
}

// ---- Putting them together ----

/// Local deals first, one per game, then deals from the United States.
fn merge(local: Vec<(Deal, Vec<String>)>, abroad: Vec<(Deal, Vec<String>)>) -> Vec<(Deal, Vec<String>)> {
    let mut merged: Vec<(Deal, Vec<String>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in local {
        if merged.len() < STEAM_DEALS && seen.insert(match_key(&item.0.title)) {
            merged.push(item);
        }
    }
    for (mut deal, art) in abroad {
        if merged.len() < TOP_DEALS && seen.insert(match_key(&deal.title)) {
            deal.us_only = true;
            merged.push((deal, art));
        }
    }
    merged
}

/// Amounts in different currencies cannot be compared, so the local price is
/// first even when a dollar figure looks smaller.
fn merge_offers(steam: Result<Option<Deal>, String>, abroad: Result<Vec<Deal>, String>) -> Result<Vec<Deal>, String> {
    // Without an answer from Steam, its American price is better than none.
    let answered = steam.is_ok();
    let local = steam.ok().flatten();
    let abroad = match abroad {
        Ok(deals) => deals,
        Err(_) if local.is_some() => Vec::new(),
        Err(error) => return Err(error),
    };
    let picture = abroad.first().and_then(|deal| deal.image.clone());
    // CheapShark asks that people reach the stores it compares through its own links.
    let link = abroad.iter().find(|deal| deal.store == "Steam").map(|deal| deal.url.clone());
    let local = local.map(|deal| Deal { image: picture, url: link.unwrap_or(deal.url), ..deal });
    let abroad = abroad
        .into_iter()
        .filter(|deal| !(answered && deal.store == "Steam"))
        .map(|deal| Deal { us_only: true, ..deal });
    Ok(local.into_iter().chain(abroad).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn deal(title: &str, store: &str, price: f32) -> Deal {
        Deal { title: title.into(), store: store.into(), price, currency: "USD".into(), ..Deal::default() }
    }

    #[test]
    fn writes_money_the_way_each_currency_does() {
        for (amount, currency, expected) in [
            (0.0, "EUR", "Free"),
            (9.75, "EUR", "€9.75"),
            (10.0, "EUR", "€10.00"),
            (1234.5, "USD", "$1,234.50"),
            (8.09, "PLN", "8.09 zł"),
            (1400.0, "JPY", "¥1,400"),
            (500_000.0, "VND", "500,000 ₫"),
            (1_250_000.0, "IDR", "Rp 1,250,000"),
            (99.5, "INR", "₹99.50"),
            (19.9, "CHF", "CHF 19.90"),
        ] {
            assert_eq!(money(amount, currency), expected);
        }
    }

    #[test]
    fn finds_the_country_of_a_time_zone() {
        let table = "# comment\tx\tEurope/Lisbon\nPT\t+3843-00908\tEurope/Lisbon\tPortugal (mainland)\n\
            JP\t+353916+1394441\tAsia/Tokyo\nbroken";
        for zone in ["Europe/Lisbon", ":Europe/Lisbon", "/usr/share/zoneinfo/Europe/Lisbon", "Europe/Lisbon\n"] {
            assert_eq!(zone_country(zone, table).as_deref(), Some("PT"));
        }
        assert_eq!(zone_country("Asia/Tokyo", table).as_deref(), Some("JP"));
        assert_eq!(zone_country("UTC", table), None);
        assert_eq!(zone_country("", table), None);
        assert_eq!(zone_country("Europe/Lisbon", ""), None);
    }

    #[test]
    fn finds_the_country_of_a_locale() {
        assert_eq!(locale_country("pt_BR.UTF-8").as_deref(), Some("BR"));
        assert_eq!(locale_country("de_AT@euro").as_deref(), Some("AT"));
        assert_eq!(locale_country("zh-Hans-CN").as_deref(), Some("CN"));
        assert_eq!(locale_country("C.UTF-8"), None);
        assert_eq!(locale_country("en"), None);
    }

    #[test]
    fn the_setting_wins_when_it_makes_sense() {
        let mut config = Config { country: Some(" no ".into()), ..Config::default() };
        assert_eq!(price_country(&config), "NO");
        config.country = Some("n&".into());
        assert!(country_code(&price_country(&config)).is_some());
    }

    #[test]
    fn reads_steam_prices() {
        let entry = json!({"success": true, "data": {"price_overview":
            {"currency": "JPY", "initial": 140000, "final": 28000, "discount_percent": 80}}});
        let deal = parse_price(7, "Lamp Quest", &entry).unwrap();
        assert_eq!((deal.price, deal.normal_price), (280.0, 1400.0));
        assert_eq!((deal.currency.as_str(), deal.savings_percent), ("JPY", 80));
        assert_eq!(deal.url, "https://store.steampowered.com/app/7/");
        assert!(!deal.us_only);
        // Free, not sold there, or nonsense.
        for entry in [json!({"success": true, "data": []}), json!({"success": false}), json!(null)] {
            assert!(parse_price(7, "Lamp Quest", &entry).is_none());
        }
    }

    #[test]
    fn reads_featured_deals() {
        let item = |id: u32, kind: u32, discount: u32| {
            json!({"id": id, "type": kind, "name": "Game", "discount_percent": discount,
                "original_price": 2000, "final_price": 1000, "currency": "EUR"})
        };
        let raw = json!({"specials": {"items": [item(1, 0, 50), item(2, 1, 50)]},
            "top_sellers": {"items": [item(3, 0, 0), item(4, 0, 50), null]}});
        let urls: Vec<_> = parse_featured(&raw).into_iter().map(|(d, _)| d.url).collect();
        assert_eq!(urls, ["https://store.steampowered.com/app/1/", "https://store.steampowered.com/app/4/"]);
        assert!(parse_featured(&json!([])).is_empty());
    }

    #[test]
    fn picks_use_local_prices_only() {
        let picks = json!([
            {"title": "On sale", "steamAppID": "1", "metacriticScore": "81", "steamRatingPercent": "93"},
            {"title": "Full price here", "steamAppID": "2"},
            {"title": "Not sold here", "steamAppID": "3"},
            {"title": "No id", "steamAppID": null},
        ]);
        let price = |discount: u32| {
            json!({"success": true, "data": {"price_overview":
            {"currency": "EUR", "initial": 1000, "final": 500, "discount_percent": discount}}})
        };
        let prices = json!({"1": price(50), "2": price(0), "3": {"success": false}});
        let deals = parse_picks(&picks, &prices);
        assert_eq!(deals.len(), 1);
        assert_eq!(deals[0].0.title, "On sale");
        assert_eq!(deals[0].0.metacritic, Some(81));
        assert_eq!((deals[0].0.steam_positive, deals[0].0.steam_appid), (Some(93), Some(1)));
    }

    #[test]
    fn deals_from_abroad_are_marked_and_come_last() {
        let local = |title: &str| (deal(title, "Steam", 5.0), Vec::new());
        let abroad = |title: &str| (deal(title, "GOG", 1.0), Vec::new());
        let merged =
            merge(vec![local("Lamp Quest"), local("Lamp Quest")], vec![abroad("LAMP QUEST™"), abroad("Boat Trip")]);
        let seen: Vec<_> = merged.iter().map(|(d, _)| (d.title.as_str(), d.us_only)).collect();
        assert_eq!(seen, [("Lamp Quest", false), ("Boat Trip", true)]);

        let many = |kind: &str| (0..40).map(|n| local(&format!("{kind} {n}"))).collect();
        let merged = merge(many("a"), many("b"));
        assert_eq!(merged.len(), TOP_DEALS);
        assert_eq!(merged.iter().filter(|(d, _)| !d.us_only).count(), STEAM_DEALS);
    }

    #[test]
    fn offers_put_the_local_price_first() {
        let abroad = || Ok(vec![deal("G", "GOG", 1.0), deal("G", "Steam", 2.0)]);
        let summary = |offers: Result<Vec<Deal>, String>| -> Vec<(String, bool)> {
            let offers = offers.unwrap().into_iter();
            offers.map(|o| (o.store, o.us_only)).collect()
        };
        let steam = || Some(deal("G", "Steam", 9.0));
        assert_eq!(summary(merge_offers(Ok(steam()), abroad())), [("Steam".into(), false), ("GOG".into(), true)]);
        assert_eq!(summary(merge_offers(Ok(None), abroad())), [("GOG".into(), true)]);
        assert_eq!(summary(merge_offers(Err("offline".into()), abroad())).len(), 2);
        assert_eq!(summary(merge_offers(Ok(steam()), Err("offline".into()))).len(), 1);
        assert!(merge_offers(Ok(None), Err("offline".into())).is_err());
    }

    #[test]
    #[ignore = "uses the network and the real cache"]
    fn live() {
        println!("system country: {:?}", system_country());
        for country in ["PT", "JP"] {
            for deal in top_deals_in(country).unwrap() {
                println!(
                    "{country} {} {} {}{}",
                    deal.title,
                    deal.store,
                    money(deal.price, &deal.currency),
                    if deal.us_only { " (US)" } else { "" }
                );
            }
            let portal = super::super::tests::game("Portal 2", Source::Steam, "PC", Some(620));
            println!("{:#?}", offers_in(&portal, country).unwrap());
        }
    }
}
