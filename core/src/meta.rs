//! Ratings, art and deals from public web services, cached on disk.
//!
//! Only game titles, Steam app ids, the country prices are for (sent to Steam,
//! Epic and IsThereAnyDeal), the user's Steam id (sent to Steam alone) and the
//! user's own keys (each sent only to the service it is for) ever leave the machine.
use crate::model::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use std::{fs, thread};

mod about;
mod beat;
pub mod deals;
mod links;
mod listing;
mod news;
mod polite;
mod price;
mod sharp;
mod store;
pub mod trailer;
pub use about::{About, Extra, Language, Need, Runs, Similar, about, extras, players_online, similar};
pub use beat::{BEAT_SETUP, BeatTimes, beat_link, beat_ready, beat_times, check_beat};
pub use links::{Link, links};
pub(crate) use listing::{Listing, listing};
pub use news::{Line, News, news, news_pictures};
pub use price::{money, offers_in, price_country, top_deals_in};
pub use sharp::{SharpArt, Sharpener, app_key, steam_art};
pub(crate) use store::{offline, requests, store_facts};

const STEAM: &str = "https://store.steampowered.com";
const STEAM_ART: &str = "https://shared.steamstatic.com/store_item_assets/steam/apps";
const CHEAPSHARK: &str = "https://www.cheapshark.com";

const JSON_LIMIT: u64 = 8 << 20;
const IMAGE_LIMIT: u64 = 12 << 20;
const HOUR: Duration = Duration::from_secs(60 * 60);
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

const TOP_DEALS: usize = 24;
const SCREENSHOTS: usize = 7;
const DOWNLOAD_THREADS: usize = 6;

/// Blocking; call from a background thread.
pub fn details(game: &Game) -> Result<Details, String> {
    let appid = sure_appid(game)?;
    let app = steam_app(appid)?;

    let mut details = parse_details(appid, &app);
    if let Some((percent, total)) = steam_reviews(appid) {
        details.steam_positive = Some(percent);
        details.steam_reviews = Some(total);
    }

    // Each entry lists candidates for one picture, best first.
    let art = |keys: &[&str]| keys.iter().map(|k| text(&app[*k])).collect::<Vec<_>>();
    let addresses = sharp::addresses(&[appid]).remove(&appid).unwrap_or_default();
    // The normal size does until the [`Sharpener`] brings the sharp one.
    let mut cover: Vec<_> = addresses.cover.into_iter().rev().collect();
    cover.extend(art(&["header_image"]));
    let mut hero: Vec<_> = addresses.hero.into_iter().rev().collect();
    hero.extend(art(&["background_raw", "background", "header_image"]));
    if on_disk(&game.cover) {
        cover.clear();
    }
    if on_disk(&game.hero) {
        hero.clear();
    }
    let mut wanted = vec![cover, hero];
    wanted.extend(screenshot_urls(&app).into_iter().map(|url| vec![url]));

    let mut images = download_all(&wanted).into_iter();
    details.cover = images.next().flatten();
    details.hero = images.next().flatten();
    details.screenshots = images.flatten().collect();
    Ok(details)
}

/// The Metacritic score of any Steam game and its share of positive reviews. Blocking.
pub fn scores(appid: u32) -> (Option<u32>, Option<u32>) {
    let app = steam_app(appid).unwrap_or_default();
    let positive = steam_reviews(appid).map(|(percent, _)| percent);
    (score(&app["metacritic"]["score"]), positive)
}

/// Best current deals in the United States, biggest first; see
/// [`top_deals_in`] for other countries. Blocking.
pub fn top_deals() -> Result<Vec<Deal>, String> {
    let raw = top_deals_raw()?;
    Ok(with_images(parse_top_deals(&raw, &stores()?)))
}

fn top_deals_raw() -> Result<Value, String> {
    let url = format!("{CHEAPSHARK}/api/1.0/deals?sortBy=DealRating&onSale=1&pageSize=60");
    cached_json("deals-top.json", HOUR, &url, Value::is_array)
}

fn with_images(found: Vec<(Deal, Vec<String>)>) -> Vec<Deal> {
    let (mut deals, mut art): (Vec<Deal>, Vec<_>) = found.into_iter().unzip();
    let ids: Vec<u32> = deals.iter().filter_map(|deal| deal.steam_appid).collect();
    let mut known = sharp::addresses(&ids);
    for (deal, urls) in deals.iter().zip(&mut art) {
        if let Some(found) = deal.steam_appid.and_then(|id| known.remove(&id)) {
            urls.splice(0..0, found.capsule);
        }
    }
    for (deal, image) in deals.iter_mut().zip(download_all(&art)) {
        deal.image = image;
    }
    deals
}

/// Current offers for one game in the United States, cheapest first; see
/// [`offers_in`] for other countries. Blocking.
pub fn deals_for(title: &str) -> Result<Vec<Deal>, String> {
    let Some(offers) = compared(title, None)? else { return Ok(Vec::new()) };
    let mut deals = parse_offers(&offers, &stores()?);
    let image = download_all(&[deal_art(&offers["info"])]).pop().flatten();
    for deal in &mut deals {
        deal.image = image.clone();
    }
    Ok(deals)
}

/// What CheapShark knows about the prices of one game. None if it does not know the game for sure.
fn compared(title: &str, appid: Option<u32>) -> Result<Option<Value>, String> {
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

/// CheapShark's own number for a Steam game. Stores rename games, so this is surer than the title.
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

// ---- Steam ----

fn steam_app(appid: u32) -> Result<Value, String> {
    let key = appid.to_string();
    let url = format!("{STEAM}/api/appdetails?appids={appid}&cc=us&l=en");
    let mut raw = cached_json(&format!("details-{appid}.json"), WEEK, &url, |v| v[&key]["data"].is_object())?;
    Ok(raw[&key]["data"].take())
}

/// Percentage of positive reviews and their total; None if Steam won't say.
fn steam_reviews(appid: u32) -> Option<(u32, u32)> {
    let summary = format!("{STEAM}/appreviews/{appid}?json=1&language=all&purchase_type=all&num_per_page=0");
    let histogram = format!("{STEAM}/appreviewhistogram/{appid}?l=en");
    let name = format!("reviews-{appid}.json");
    let usable = |v: &Value| parse_reviews(v).is_some();
    // The summary is not always served, but the store's review graph adds up to the same.
    cached_json(&name, WEEK, &summary, usable)
        .or_else(|_| cached_json(&name, WEEK, &histogram, usable))
        .ok()
        .and_then(|v| parse_reviews(&v))
}

fn parse_reviews(raw: &Value) -> Option<(u32, u32)> {
    let summary = &raw["query_summary"];
    let (positive, total) = if summary.is_object() {
        (number(&summary["total_positive"])?, number(&summary["total_reviews"])?)
    } else {
        let sum = |key: &str| -> f64 { list(&raw["results"]["rollups"]).iter().filter_map(|r| number(&r[key])).sum() };
        let up = sum("recommendations_up");
        (up, up + sum("recommendations_down"))
    };
    (total > 0.0).then(|| ((positive / total * 100.0).round() as u32, total as u32))
}

fn parse_details(appid: u32, app: &Value) -> Details {
    let release = &app["release_date"];
    Details {
        description: text(&app["short_description"]),
        developer: list(&app["developers"]).iter().map(text).collect::<Vec<_>>().join(", "),
        release_date: match text(&release["date"]) {
            date if date.is_empty() && release["coming_soon"] == true => "Coming soon".into(),
            date => date,
        },
        genres: list(&app["genres"]).iter().map(|g| text(&g["description"])).filter(|g| !g.is_empty()).collect(),
        controller: match text(&app["controller_support"]).as_str() {
            "full" => Some("Full controller support".into()),
            "partial" => Some("Partial controller support".into()),
            _ => None,
        },
        metacritic: score(&app["metacritic"]["score"]),
        trailer_url: (!list(&app["movies"]).is_empty()).then(|| format!("{STEAM}/app/{appid}/")),
        trailer: trailer::address(app),
        ..Details::default()
    }
}

fn screenshot_urls(app: &Value) -> Vec<String> {
    let shots = list(&app["screenshots"]).iter();
    shots.map(|s| text(&s["path_full"])).take(SCREENSHOTS).collect()
}

/// The game's own Steam id, or that of a match found by title and checked.
fn sure_appid(game: &Game) -> Result<u32, String> {
    if let Some(id) = game.steam_appid {
        return Ok(id);
    }
    // These are places to play in, with titles of the user's own.
    if matches!(game.source, Source::Minecraft | Source::Roblox) {
        return Err(no_match(game.original_title()));
    }
    let id = find_appid(game)?;
    if is_plausible(game, &steam_app(id)?) { Ok(id) } else { Err(no_match(game.original_title())) }
}

/// Looks a title up in the Steam store, accepting only one unmistakable match.
fn find_appid(game: &Game) -> Result<u32, String> {
    let emulated = game.source == Source::Emulated;
    // ROM names carry region tags such as "(USA)".
    let title = if emulated { without_tags(game.original_title()) } else { game.original_title().to_owned() };
    if match_key(&title).is_empty() {
        return Err(no_match(game.original_title()));
    }
    let url = format!("{STEAM}/api/storesearch/?term={}&cc=us&l=en", encode(&title));
    let name = format!("search-{:016x}.json", hash(&title));
    let found = cached_json(&name, WEEK, &url, |v| v["items"].is_array())?;
    let titles: Vec<String> = list(&found["items"]).iter().map(|i| text(&i["name"])).collect();
    match matching(&title, &titles, emulated)[..] {
        [index] => number(&found["items"][index]["id"]).map(|id| id as u32),
        _ => None,
    }
    .ok_or_else(|| no_match(game.original_title()))
}

fn no_match(title: &str) -> String {
    format!("No sure match for \"{title}\" on Steam, so there are no extra details.")
}

/// Second check on a match found by title alone.
fn is_plausible(game: &Game, app: &Value) -> bool {
    if text(&app["type"]) != "game" {
        return false;
    }
    if game.source != Source::Emulated {
        return true;
    }
    // Remakes often reuse a title: "God of War" on PS2 is not the 2018 game.
    let year = year_in(&text(&app["release_date"]["date"]));
    matches!((year, last_year(&game.platform)), (Some(year), Some(last)) if year <= last)
}

/// Roughly when a console stopped getting games. None for unknown systems.
fn last_year(platform: &str) -> Option<u32> {
    // Longer names come before the names they contain.
    const YEARS: &[(&str, u32)] = &[
        ("playstation5", 2100),
        ("playstation4", 2100),
        ("playstation3", 2017),
        ("playstation2", 2013),
        ("playstationvita", 2020),
        ("playstationportable", 2014),
        ("playstation", 2004),
        ("psp", 2014),
        ("switch", 2100),
        ("wiiu", 2017),
        ("wii", 2013),
        ("gamecube", 2007),
        ("3ds", 2020),
        ("nintendods", 2013),
        ("xbox360", 2016),
        ("xbox", 2008),
        ("dreamcast", 2002),
        ("arcade", 2010),
    ];
    let key = match_key(platform);
    // Older systems predate Steam itself, so any match there is a re-release.
    YEARS.iter().find(|(name, _)| key.contains(name)).map(|&(_, year)| year)
}

fn year_in(date: &str) -> Option<u32> {
    date.split(|c: char| !c.is_ascii_digit()).find(|part| part.len() == 4)?.parse().ok()
}

// ---- CheapShark ----

/// Names of the active stores by id.
fn stores() -> Result<HashMap<String, String>, String> {
    let url = format!("{CHEAPSHARK}/api/1.0/stores");
    cached_json("stores.json", WEEK, &url, Value::is_array).map(|raw| parse_stores(&raw))
}

fn parse_stores(raw: &Value) -> HashMap<String, String> {
    list(raw)
        .iter()
        .filter(|s| number(&s["isActive"]) == Some(1.0))
        .map(|s| (text(&s["storeID"]), text(&s["storeName"])))
        .filter(|(_, name)| deals::Seller::is_official(name))
        .collect()
}

/// One deal per game, best rated first, each with its picture candidates.
fn parse_top_deals(raw: &Value, stores: &HashMap<String, String>) -> Vec<(Deal, Vec<String>)> {
    let mut order: Vec<String> = Vec::new();
    let mut best: HashMap<String, (Deal, Vec<String>)> = HashMap::new();
    for item in list(raw) {
        let Some(deal) = parse_deal(item, &text(&item["title"]), "salePrice", "normalPrice", stores) else {
            continue;
        };
        let game = text(&item["gameID"]);
        match best.get(&game) {
            Some((known, _)) if known.price <= deal.price => continue,
            Some(_) => {}
            None => order.push(game.clone()),
        }
        best.insert(game, (deal, deal_art(item)));
    }
    order.iter().filter_map(|game| best.remove(game)).take(TOP_DEALS).collect()
}

fn parse_offers(raw: &Value, stores: &HashMap<String, String>) -> Vec<Deal> {
    let title = text(&raw["info"]["title"]);
    let mut deals: Vec<Deal> = list(&raw["deals"])
        .iter()
        .filter_map(|item| parse_deal(item, &title, "price", "retailPrice", stores))
        .map(|deal| Deal { seen: raw["seen"].as_u64(), ..deal })
        .collect();
    deals.sort_by(|a, b| a.price.total_cmp(&b.price));
    deals
}

fn parse_deal(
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
        steam_appid: price::steam_id(item),
        url: deals::link(item)?,
        ..Deal::default()
    })
}

/// CheapShark's thumbnails are tiny, so prefer Steam's own header.
fn deal_art(item: &Value) -> Vec<String> {
    let steam = number(&item["steamAppID"]).filter(|id| *id > 0.0);
    let header = steam.map(|id| format!("{STEAM_ART}/{}/header.jpg", id as u64));
    header.into_iter().chain([text(&item["thumb"])]).collect()
}

// ---- Title matching ----

/// Indexes of the candidates that are the same game: exact titles if there are
/// any, otherwise (unless `strict`) those differing only in their edition.
fn matching(title: &str, candidates: &[String], strict: bool) -> Vec<usize> {
    let same = |key: fn(&str) -> String| -> Vec<usize> {
        let wanted = key(title);
        let hits = candidates.iter().enumerate().filter(|(_, c)| key(c) == wanted);
        hits.map(|(index, _)| index).collect()
    };
    if match_key(title).is_empty() {
        return Vec::new();
    }
    let exact = same(match_key);
    if exact.is_empty() && !strict { same(edition_key) } else { exact }
}

/// Lowercase letters and digits only, with common accents folded.
pub(crate) fn match_key(title: &str) -> String {
    let mut key = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        match c {
            '&' => key.push_str("and"),
            'à'..='å' => key.push('a'),
            'è'..='ë' => key.push('e'),
            'ì'..='ï' => key.push('i'),
            'ò'..='ö' | 'ō' => key.push('o'),
            'ù'..='ü' | 'ū' => key.push('u'),
            'ç' => key.push('c'),
            'ñ' => key.push('n'),
            c if c.is_alphanumeric() => key.push(c),
            _ => {}
        }
    }
    key
}

/// [`match_key`] without a trailing "Deluxe Edition" and the like.
fn edition_key(title: &str) -> String {
    const EDITIONS: &[&str] = &[
        "gameoftheyear",
        "goty",
        "digitaldeluxe",
        "deluxe",
        "ultimate",
        "complete",
        "gold",
        "standard",
        "premium",
        "definitive",
        "special",
    ];
    let key = match_key(title);
    let base = match key.strip_suffix("edition") {
        Some(rest) => EDITIONS.iter().find_map(|e| rest.strip_suffix(e)),
        None => key.strip_suffix("goty"),
    };
    base.filter(|b| !b.is_empty()).unwrap_or(&key).to_owned()
}

/// Drops "(…)" and "[…]" groups.
fn without_tags(title: &str) -> String {
    let mut depth = 0u32;
    let mut out = String::new();
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

// ---- JSON and text helpers ----

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> String {
    decode_entities(value.as_str().unwrap_or_default()).trim().to_owned()
}

/// Reads a number that may be sent as a string.
fn number(value: &Value) -> Option<f64> {
    let n = value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())?;
    n.is_finite().then_some(n)
}

/// A review score, where zero means there is none.
fn score(value: &Value) -> Option<u32> {
    number(value).filter(|n| (1.0..=100.0).contains(n)).map(|n| n as u32)
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let entity = rest.find(';').and_then(|end| Some((entity(&rest[1..end])?, end + 1)));
        let (c, length) = entity.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[length..];
    }
    out + rest
}

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let code = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => code.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "trade" => '™',
        "reg" => '®',
        "copy" => '©',
        _ => return None,
    })
}

/// Percent-encodes a query value.
pub(crate) fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// FNV-1a: stable between versions, so cached names stay valid.
pub(crate) fn hash(value: impl AsRef<[u8]>) -> u64 {
    value.as_ref().iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

// ---- Anti-cheat ----

/// The games known to use anti-cheat, as kept by the AreWeAntiCheatYet community.
pub(crate) fn anticheat_list() -> Result<Value, String> {
    const URL: &str = "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/master/games.json";
    // An answer that is far too short must not pass for "no anti-cheat anywhere".
    let whole = |list: &Value| list.as_array().is_some_and(|games| games.len() > 500);
    cached_json("anticheat.json", WEEK, URL, whole)
}

// ---- Network ----

pub(crate) fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .https_only(true)
            .user_agent("onlauncher/0.1")
            .timeout_global(Some(Duration::from_secs(12)))
            // None of these addresses should move; a redirect is a refusal.
            .max_redirects(0)
            .build()
            .into()
    })
}

fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    store::may_ask()?;
    receive(agent().get(url).call(), limit)
}

fn receive(answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>, limit: u64) -> Result<Vec<u8>, String> {
    let mut response = answer.map_err(|error| match error {
        ureq::Error::StatusCode(429) => "Too many requests. Try again in a few minutes.".into(),
        ureq::Error::StatusCode(code) => format!("The service answered with error {code}."),
        _ => "Could not connect. Check your internet connection.".to_owned(),
    })?;
    if !response.status().is_success() {
        return Err("The service has nothing at this address.".into());
    }
    let body = response.body_mut().with_config().limit(limit).read_to_vec();
    body.map_err(|_| "The download was interrupted or too large.".into())
}

// ---- Cache ----

pub(crate) fn cache_dir() -> PathBuf {
    data_dir().join("cache")
}

/// Marks a file as used, so [`prune`] keeps it longer.
pub(crate) fn touch(path: &Path) {
    let file = fs::File::options().append(true).open(path);
    // Only the order of removal depends on this.
    let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
}

/// Deletes the files unused for longest until at most `limit` bytes are left.
pub(crate) fn prune(dir: &Path, limit: u64) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|entry| {
            let about = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// [`cached`] for a plain web address.
fn cached_json(name: &str, max_age: Duration, url: &str, usable: impl Fn(&Value) -> bool) -> Result<Value, String> {
    cached(name, max_age, || polite::fetch(url, JSON_LIMIT), usable)
}

/// Serves `name` from the cache while fresh, else refreshes it with `load`.
/// A stale copy is better than an error. Only `usable` answers are stored.
fn cached(
    name: &str,
    max_age: Duration,
    load: impl FnOnce() -> Result<Vec<u8>, String>,
    usable: impl Fn(&Value) -> bool,
) -> Result<Value, String> {
    let path = cache_dir().join(name);
    let read = || {
        let value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        usable(&value).then_some(value)
    };
    if is_fresh(&path, max_age)
        && let Some(value) = read()
    {
        return Ok(value);
    }
    let refreshed = load().and_then(|bytes| {
        let value = serde_json::from_slice(&bytes).ok().filter(|v| usable(v));
        let value = value.ok_or("The service has no information on this.")?;
        // A full disk should not hide a good answer.
        let _ = write_atomic(&path, &bytes);
        Ok(value)
    });
    refreshed.or_else(|error| read().ok_or(error))
}

/// When a cached answer came in, in Unix seconds.
fn saved_at(name: &str) -> Option<u64> {
    let time = fs::metadata(cache_dir().join(name)).and_then(|about| about.modified()).ok()?;
    Some(time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs())
}

/// [`cached_json`] for a large text, which takes longer than other answers.
pub(crate) fn cached_text(
    name: &str,
    max_age: Duration,
    url: &str,
    limit: u64,
    usable: impl Fn(&str) -> bool,
) -> Result<String, String> {
    const PATIENCE: Duration = Duration::from_secs(90);
    let path = cache_dir().join(name);
    let read = || fs::read_to_string(&path).ok().filter(|text| usable(text));
    if is_fresh(&path, max_age)
        && let Some(text) = read()
    {
        return Ok(text);
    }
    let answer = agent().get(url).config().timeout_global(Some(PATIENCE)).build().call();
    let refreshed = receive(answer, limit).and_then(|bytes| {
        let text = String::from_utf8(bytes).ok().filter(|text| usable(text));
        let text = text.ok_or("The service has no information on this.")?;
        let _ = write_atomic(&path, text.as_bytes());
        Ok(text)
    });
    refreshed.or_else(|error| read().ok_or(error))
}

fn is_fresh(path: &Path, max_age: Duration) -> bool {
    let modified = fs::metadata(path).and_then(|m| m.modified());
    modified.is_ok_and(|time| time.elapsed().is_ok_and(|age| age < max_age))
}

/// Readers see the old file or the new one, never half of it.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{unique}.tmp", std::process::id()));
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

// ---- Images ----

fn on_disk(path: &Option<PathBuf>) -> bool {
    path.as_ref().is_some_and(|p| p.is_file())
}

/// File extension for the formats the interface can show, by magic bytes.
pub(crate) fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Some("png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// Where a picture is kept, without its extension.
fn image_base(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("image-{:016x}", hash(url)))
}

pub(crate) fn saved_image(dir: &Path, url: &str) -> Option<PathBuf> {
    let base = image_base(dir, url);
    let saved = ["jpg", "png", "webp"].map(|ext| base.with_extension(ext));
    saved.into_iter().find(|p| p.is_file())
}

/// Removes a downloaded picture that cannot be shown, so that it is fetched again. Returns whether it is gone; other
/// files than those that onlauncher downloaded are never touched.
pub fn forget_image(path: &Path) -> bool {
    use std::path::Component;
    let inside = path
        .strip_prefix(cache_dir())
        .is_ok_and(|rest| rest.components().all(|part| matches!(part, Component::Normal(_))));
    let hash = path.file_stem().and_then(|name| name.to_str()?.strip_prefix("image-"));
    let ours = hash.is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    inside && ours && fs::remove_file(path).is_ok()
}

fn image(dir: &Path, url: &str) -> Option<PathBuf> {
    if !url.starts_with("https://") {
        return None;
    }
    if let Some(path) = saved_image(dir, url) {
        return Some(path);
    }
    let bytes = fetch(url, IMAGE_LIMIT).ok()?;
    let path = image_base(dir, url).with_extension(image_extension(&bytes)?);
    // Another thread may have just saved the same picture.
    (write_atomic(&path, &bytes).is_ok() || path.is_file()).then_some(path)
}

/// Fetches one picture per entry, trying its candidates in order.
fn download_all(wanted: &[Vec<String>]) -> Vec<Option<PathBuf>> {
    download_to(&cache_dir(), wanted)
}

pub(crate) fn download_to(dir: &Path, wanted: &[Vec<String>]) -> Vec<Option<PathBuf>> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![None; wanted.len()]);
    thread::scope(|scope| {
        for _ in 0..DOWNLOAD_THREADS.min(wanted.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(urls) = wanted.get(i) else { break };
                    let found = urls.iter().find_map(|url| image(dir, url));
                    if let Ok(mut results) = results.lock() {
                        results[i] = found;
                    }
                }
            });
        }
    });
    results.into_inner().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(super) fn game(title: &str, source: Source, platform: &str, steam_appid: Option<u32>) -> Game {
        Game {
            id: "test".into(),
            title: title.into(),
            source,
            platform: platform.into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    fn matches(title: &str, candidates: &[&str], strict: bool) -> Vec<usize> {
        let candidates: Vec<String> = candidates.iter().map(|c| c.to_string()).collect();
        matching(title, &candidates, strict)
    }

    #[test]
    fn only_downloaded_pictures_are_thrown_away() {
        let dir = cache_dir().join("sharp");
        fs::create_dir_all(&dir).unwrap();
        let picture = image_base(&dir, "https://example.com/broken").with_extension("jpg");
        let outside = data_dir().join("image-0123456789abcdef.jpg");
        let other = dir.join("cover.jpg");
        for path in [&picture, &outside, &other] {
            fs::write(path, "x").unwrap();
        }
        let around = dir.join("../../image-0123456789abcdef.jpg");
        assert!(!forget_image(&outside) && !forget_image(&other) && !forget_image(&around));
        assert!(forget_image(&picture) && !picture.exists() && outside.exists() && other.exists());
        fs::remove_file(outside).unwrap();
    }

    #[test]
    fn matches_titles_despite_punctuation() {
        assert_eq!(matches("REPO", &["R.E.P.O."], true), [0]);
        assert_eq!(matches("Pokémon & Friends™", &["Pokemon and Friends"], true), [0]);
        assert_eq!(matches("Portal", &["Portal 2", "Portal", "Portal Knights"], false), [1]);
        assert!(matches("Portal", &["Portal 2"], false).is_empty());
        assert!(matches("™", &["®"], false).is_empty());
    }

    #[test]
    fn ignores_editions_only_when_allowed() {
        let sold = ["Control Ultimate Edition"];
        assert_eq!(matches("Control", &sold, false), [0]);
        assert!(matches("Control", &sold, true).is_empty());
        // An exact title wins over another edition.
        assert_eq!(matches("Control", &["Control Gold Edition", "Control"], false), [1]);
        assert_eq!(edition_key("Special Edition"), "specialedition");
    }

    #[test]
    fn emulated_matches_must_fit_the_console() {
        let app = |year| json!({"type": "game", "release_date": {"date": format!("Jan 14, {year}")}});
        let ps2 = game("God of War", Source::Emulated, "PlayStation 2", None);
        assert!(!is_plausible(&ps2, &app(2022)));
        assert!(is_plausible(&ps2, &app(2005)));
        let snes = game("Chrono Trigger", Source::Emulated, "Super Nintendo", None);
        assert!(!is_plausible(&snes, &app(2018)));
        let local = game("God of War", Source::Local, "PC", None);
        assert!(is_plausible(&local, &app(2022)));
        assert!(!is_plausible(&local, &json!({"type": "dlc"})));
        assert_eq!(without_tags("Okami (USA) [v1.1]"), "Okami");
    }

    #[test]
    fn decodes_entities_once() {
        assert_eq!(decode_entities("Tom &amp; Jerry&#39;s &#x201C;R&amp;D&#x201D;"), "Tom & Jerry's “R&D”");
        assert_eq!(decode_entities("&amp;lt; a & b; &unknown; é&"), "&lt; a & b; &unknown; é&");
    }

    #[test]
    fn sniffs_images() {
        assert_eq!(image_extension(b"\xFF\xD8\xFF\xE0rest"), Some("jpg"));
        assert_eq!(image_extension(b"\x89PNG\r\n\x1A\nrest"), Some("png"));
        assert_eq!(image_extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_extension(b"\0\0\0\x20ftypavif"), None);
        assert_eq!(image_extension(b"<html>"), None);
        assert_eq!(image_extension(b""), None);
    }

    #[test]
    fn parses_details() {
        let app = json!({
            "short_description": "Fast &amp; fun",
            "developers": ["A", "B"],
            "release_date": {"coming_soon": false, "date": "Dec 1, 2015"},
            "genres": [{"id": "1", "description": "Action"}, {"id": 2}],
            "controller_support": "full",
            "metacritic": {"score": 73},
            "movies": [{"id": 1}],
            "screenshots": [{"path_full": "https://example.com/1.jpg"}],
        });
        let details = parse_details(10, &app);
        assert_eq!(details.description, "Fast & fun");
        assert_eq!(details.developer, "A, B");
        assert_eq!(details.release_date, "Dec 1, 2015");
        assert_eq!(details.genres, ["Action"]);
        assert_eq!(details.metacritic, Some(73));
        assert_eq!(details.trailer_url.as_deref(), Some("https://store.steampowered.com/app/10/"));
        assert_eq!(screenshot_urls(&app), ["https://example.com/1.jpg"]);
        // Nonsense must not panic.
        let empty = parse_details(10, &json!({"genres": 5, "metacritic": [], "movies": null}));
        assert!(empty.genres.is_empty() && empty.trailer_url.is_none());
    }

    #[test]
    fn parses_both_review_formats() {
        let summary = json!({"query_summary": {"total_positive": 85, "total_reviews": 100}});
        assert_eq!(parse_reviews(&summary), Some((85, 100)));
        let graph = json!({"results": {"rollups": [
            {"recommendations_up": 3, "recommendations_down": 1},
            {"recommendations_up": 6, "recommendations_down": 0},
        ]}});
        assert_eq!(parse_reviews(&graph), Some((90, 10)));
        assert_eq!(parse_reviews(&json!({"results": []})), None);
    }

    #[test]
    fn parses_deals() {
        let stores = parse_stores(&json!([
            {"storeID": "1", "storeName": "Steam", "isActive": 1},
            {"storeID": "2", "storeName": "Closed", "isActive": 0},
        ]));
        let deal = |game: &str, store: &str, price: &str, id: &str| {
            json!({"title": "Game", "gameID": game, "storeID": store, "salePrice": price,
                "normalPrice": "20.00", "savings": "79.6", "metacriticScore": "0",
                "dealID": id, "steamAppID": "400", "thumb": "https://example.com/t.jpg"})
        };
        let raw = json!([
            deal("7", "1", "5.00", "a%2Fb%3D"),
            deal("8", "1", "1.00", "c"),
            deal("7", "1", "4.00", "d"),
            deal("9", "2", "1.00", "e"),
            deal("9", "1", "1.00", "f&evil=1"),
        ]);
        let deals = parse_top_deals(&raw, &stores);
        assert_eq!(deals.len(), 2);
        assert_eq!((deals[0].0.price, deals[1].0.price), (4.0, 1.0));
        assert_eq!(deals[0].0.savings_percent, 80);
        assert_eq!(deals[0].0.steam_appid, Some(400));
        assert_eq!(deals[0].0.metacritic, None);
        assert_eq!(deals[0].0.url, "https://www.cheapshark.com/redirect?dealID=d");
        assert!(deals[0].1[0].ends_with("/400/header.jpg"));

        let offers = json!({"info": {"title": "Portal"}, "deals": [
            {"storeID": "1", "dealID": "x", "price": "9.99", "retailPrice": "9.99", "savings": "0"},
            {"storeID": "1", "dealID": "a%2Fb", "price": "1.99", "retailPrice": "9.99", "savings": "80.08"},
        ]});
        let offers = parse_offers(&offers, &stores);
        assert_eq!(offers[0].price, 1.99);
        assert_eq!(offers[0].url, "https://www.cheapshark.com/redirect?dealID=a%2Fb");
    }

    #[test]
    fn pruning_removes_the_oldest_first() {
        let dir = std::env::temp_dir().join(format!("onlauncher-prune-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let paths = ["new", "old", "used"].map(|name| dir.join(name));
        for (path, age) in paths.iter().zip([10, 30, 60]) {
            fs::write(path, [0; 100]).unwrap();
            let file = fs::File::options().append(true).open(path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        }
        touch(&paths[2]);
        prune(&dir, 200);
        let left = paths.map(|path| path.exists());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, [true, false, true]);
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("Ratchet & Clank: é"), "Ratchet%20%26%20Clank%3A%20%C3%A9");
    }

    #[test]
    #[ignore = "uses the network and the real cache"]
    fn live() {
        for (title, id) in [("Rainbow Six Siege", Some(359550)), ("R.E.P.O.", Some(3241660)), ("Portal 2", None)] {
            println!("{:#?}", details(&game(title, Source::Local, "PC", id)).unwrap());
        }
        println!("{:?}", details(&game("Zzqx Unlikely Game", Source::Local, "PC", None)));
        println!("{:?}", details(&game("God of War", Source::Emulated, "PlayStation 2", None)));
        let top = top_deals().unwrap();
        println!("{} deals, {} pictures", top.len(), top.iter().filter(|d| d.image.is_some()).count());
        println!("{:#?}\n{:#?}", &top[..3], deals_for("Portal 2").unwrap());
        assert!(!top.is_empty());
    }
}
