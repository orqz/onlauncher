//! What a buyer or player of a game wants to know next to its scores: whether it runs here, who plays it, its
//! languages, its add-ons, and what else in the library is like it. All of it from Steam's public store.
use super::sharp::BROWSE;
use super::*;
use crate::Deck;
use std::collections::HashSet;

const PLAYERS_AGE: Duration = Duration::from_secs(5 * 60);
const PRICES_AGE: Duration = Duration::from_secs(6 * 60 * 60);
/// The store answers for this many games at once.
const BATCH: usize = 50;
const MOST_EXTRAS: usize = 40;
const EXTRA_PICTURES: usize = 12;
const SIMILAR: usize = 8;

/// How well a game runs on Linux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// There is a version made for Linux.
    Native,
    Well,
    WithHelp,
    Badly,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub deck: Deck,
    /// None when nobody tested it.
    pub linux: Option<Runs>,
    pub languages: Vec<Language>,
    /// Such as "Single-player" and "Online Co-op", in the store's words.
    pub players: Vec<String>,
    /// Such as "PEGI 16".
    pub age: Option<String>,
    pub needs: Vec<Need>,
    /// Steam numbers of the add-ons.
    pub extras: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Language {
    pub name: String,
    /// Spoken as well as written.
    pub audio: bool,
}

/// One line of the system requirements.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    /// Such as "Memory".
    pub what: String,
    pub wanted: String,
    /// Whether this computer has it. None when that cannot be told for sure.
    pub enough: Option<bool>,
}

/// An add-on of a game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub appid: u32,
    pub title: String,
    /// The way the store writes it, such as "5,99€". None when it is not for sale.
    pub price: Option<String>,
    pub savings_percent: u32,
    /// Installed with the game. False can also mean that it is owned but not installed.
    pub installed: bool,
    pub url: String,
    pub image: Option<PathBuf>,
}

/// A game in the library that goes with another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Similar {
    /// [`Game::id`].
    pub id: String,
    /// Part of the same series, which the store names.
    pub series: Option<String>,
}

/// Blocking.
pub fn about(game: &Game, config: &Config) -> Result<About, String> {
    let appid = sure_appid(game)?;
    let app = steam_app(appid)?;
    let facts = facts(&[appid]).remove(&appid).unwrap_or_default();
    Ok(parse_about(&app, &facts, &price_country(config), memory()))
}

/// How many people play it at this moment. Blocking.
pub fn players_online(game: &Game) -> Option<u32> {
    let appid = sure_appid(game).ok()?;
    let url = format!("https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={appid}");
    let count = |answer: &Value| number(&answer["response"]["player_count"]).map(|count| count as u32);
    let answer = cached_json(&format!("players-{appid}.json"), PLAYERS_AGE, &url, |answer| count(answer).is_some());
    // Yesterday's crowd says nothing about now.
    is_fresh(&cache_dir().join(format!("players-{appid}.json")), 2 * PLAYERS_AGE).then(|| count(&answer.ok()?))?
}

/// The add-ons of a game with their prices: first those on sale, then the others, then installed ones, and soundtracks last. Blocking.
pub fn extras(game: &Game, about: &About, config: &Config) -> Result<Vec<Extra>, String> {
    let (Some(first), appid) = (about.extras.first(), sure_appid(game)?) else { return Ok(Vec::new()) };
    let ids = &about.extras[..about.extras.len().min(MOST_EXTRAS)];
    let country = price_country(config);
    let url = items_url(ids, &country, serde_json::json!({ "include_assets": true }));
    let name = format!("extras-{appid}-{first}-{country}.json");
    let answer = cached_json(&name, PRICES_AGE, &url, |answer| answer["response"]["store_items"].is_array())?;
    let mut extras =
        parse_extras(&answer, &crate::library::installed_extras(appid), deals::currency(&country).ok().as_deref());
    let pictures: Vec<_> =
        extras.iter().take(EXTRA_PICTURES).map(|(_, picture)| picture.iter().cloned().collect::<Vec<_>>()).collect();
    for ((extra, _), image) in extras.iter_mut().zip(download_all(&pictures)) {
        extra.image = image;
    }
    Ok(extras.into_iter().map(|(extra, _)| extra).collect())
}

/// Games in the library from the same series, then those most like it. Blocking.
pub fn similar(game: &Game, library: &[Game]) -> Vec<Similar> {
    let Ok(appid) = sure_appid(game) else { return Vec::new() };
    let mut seen = HashSet::from([appid]);
    let others: Vec<(&str, u32)> = library
        .iter()
        .filter(|other| other.id != game.id)
        .filter_map(|other| Some((other.id.as_str(), other.steam_appid?)))
        .filter(|(_, appid)| seen.insert(*appid))
        .collect();
    let ids: Vec<u32> = std::iter::once(appid).chain(others.iter().map(|(_, appid)| *appid)).collect();
    compare(appid, &others, &facts(&ids))
}

// ---- Facts of many games at once ----

/// What the store knows about each game, without words and pictures.
fn facts(ids: &[u32]) -> HashMap<u32, Value> {
    let path = |id: u32| cache_dir().join(format!("facts-{id}.json"));
    let read = |id: u32| serde_json::from_slice::<Value>(&fs::read(path(id)).ok()?).ok();
    let mut found = HashMap::new();
    let mut old = Vec::new();
    for &id in ids {
        match read(id).filter(|_| is_fresh(&path(id), WEEK)) {
            Some(facts) => drop(found.insert(id, facts)),
            None => old.push(id),
        }
    }
    for batch in old.chunks(BATCH) {
        let wanted =
            serde_json::json!({ "include_platforms": true, "include_basic_info": true, "include_tag_count": 20 });
        let answer = fetch(&items_url(batch, "US", wanted), JSON_LIMIT)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let Some(answer) = answer else { break };
        for item in list(&answer["response"]["store_items"]) {
            let Some(id) = number(&item["id"]).map(|id| id as u32).filter(|id| batch.contains(id)) else { continue };
            let facts = serde_json::json!({
                "platforms": item["platforms"], "tags": item["tags"], "franchises": item["basic_info"]["franchises"],
            });
            let _ = write_atomic(&path(id), facts.to_string().as_bytes());
            found.insert(id, facts);
        }
    }
    for id in old {
        if !found.contains_key(&id)
            && let Some(facts) = read(id)
        {
            found.insert(id, facts);
        }
    }
    found
}

fn items_url(ids: &[u32], country: &str, wanted: Value) -> String {
    let ids: Vec<_> = ids.iter().map(|id| serde_json::json!({ "appid": id })).collect();
    let input = serde_json::json!({
        "ids": ids,
        "context": { "language": "english", "country_code": country },
        "data_request": wanted,
    });
    format!("{BROWSE}?input_json={}", encode(&input.to_string()))
}

fn compare(appid: u32, others: &[(&str, u32)], facts: &HashMap<u32, Value>) -> Vec<Similar> {
    let Some(own) = facts.get(&appid) else { return Vec::new() };
    let series = |facts: &Value| list(&facts["franchises"]).iter().map(|f| text(&f["name"])).collect::<Vec<_>>();
    let tags = |facts: &Value| -> HashMap<u32, f64> {
        let tags = list(&facts["tags"]).iter();
        tags.filter_map(|tag| Some((number(&tag["tagid"])? as u32, number(&tag["weight"])?.max(0.0)))).collect()
    };
    let all: Vec<_> = facts.values().map(&tags).collect();
    // "Singleplayer" and the like say little, because most games have them.
    let rarity = |tag: &u32| {
        let with = all.iter().filter(|tags| tags.contains_key(tag)).count().max(1);
        (1.0 + all.len() as f64 / with as f64).ln()
    };
    let weighed = |facts: &Value| -> HashMap<u32, f64> {
        tags(facts).into_iter().map(|(tag, weight)| (tag, weight * rarity(&tag))).collect()
    };
    let length = |tags: &HashMap<u32, f64>| tags.values().map(|weight| weight * weight).sum::<f64>().sqrt();
    let (own_series, own_tags) = (series(own), weighed(own));

    let mut found: Vec<(f64, Similar)> = others
        .iter()
        .filter_map(|(id, appid)| {
            let theirs = facts.get(appid)?;
            let tags = weighed(theirs);
            let shared: f64 = own_tags.iter().filter_map(|(tag, weight)| Some(weight * tags.get(tag)?)).sum();
            let near = shared / (length(&own_tags) * length(&tags)).max(f64::EPSILON);
            let series = series(theirs).into_iter().find(|name| !name.is_empty() && own_series.contains(name));
            let score = if series.is_some() { 1.0 + near } else { near };
            Some((score, Similar { id: (*id).to_owned(), series }))
        })
        .filter(|(score, _)| *score >= 0.4)
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    found.into_iter().take(SIMILAR).map(|(_, similar)| similar).collect()
}

// ---- Reading answers ----

fn parse_about(app: &Value, facts: &Value, country: &str, memory: Option<u64>) -> About {
    let platforms = &facts["platforms"];
    let deck = match number(&platforms["steam_deck_compat_category"]).unwrap_or(0.0) as u32 {
        1 => Deck::Unsupported,
        2 => Deck::Playable,
        3 => Deck::Verified,
        _ => Deck::Unknown,
    };
    let steam_os = number(&platforms["steam_os_compat_category"]).unwrap_or(0.0) as u32;
    let linux = match (app["platforms"]["linux"] == true, steam_os, deck) {
        (true, ..) => Some(Runs::Native),
        (_, 2, _) => Some(Runs::Well),
        (_, 1, _) => Some(Runs::Badly),
        (_, _, Deck::Verified) => Some(Runs::Well),
        (_, _, Deck::Playable) => Some(Runs::WithHelp),
        // This can be about the Deck's screen or buttons alone.
        _ => None,
    };
    let mut seen = HashSet::new();
    let extras = list(&app["dlc"]).iter().filter_map(number).map(|id| id as u32);
    About {
        deck,
        linux,
        languages: languages(&text(&app["supported_languages"])),
        players: players(&app["categories"]),
        age: age(app, country),
        needs: needs(app, memory),
        extras: extras.filter(|id| *id > 0 && seen.insert(*id)).collect(),
    }
}

fn languages(html: &str) -> Vec<Language> {
    // A footnote after a line break explains the star.
    let names = html.split("<br>").next().unwrap_or_default();
    let language =
        |name: &str| Language { name: without_html(name).replace('*', "").trim().into(), audio: name.contains('*') };
    names.split(',').map(language).filter(|language| !language.name.is_empty()).take(100).collect()
}

fn players(categories: &Value) -> Vec<String> {
    // Alone, together, shared screen, online, local network, massively multiplayer, cross-platform, remote play.
    const WANTED: [u32; 13] = [2, 1, 9, 38, 48, 39, 49, 36, 47, 37, 20, 27, 44];
    let named = |wanted: &u32| {
        let mut all = list(categories).iter();
        let found = all.find(|category| number(&category["id"]) == Some(f64::from(*wanted)))?;
        Some(text(&found["description"])).filter(|name| !name.is_empty())
    };
    let mut found: Vec<_> = WANTED.iter().filter_map(|id| Some((*id, named(id)?))).collect();
    // The exact kinds say it already.
    let has = |kinds: &[u32]| found.iter().any(|(id, _)| kinds.contains(id));
    let (exact_coop, exact_multi) = (has(&[38, 48, 39]), has(&[9, 38, 48, 39, 49, 36, 47, 37, 20]));
    found.retain(|(id, _)| !(*id == 9 && exact_coop || *id == 1 && exact_multi));
    found.into_iter().map(|(_, name)| name).collect()
}

/// The board of the user's own country first.
fn age(app: &Value, country: &str) -> Option<String> {
    let local = match country {
        "US" | "CA" | "MX" => "esrb",
        "DE" => "usk",
        "AU" => "oflc",
        "BR" => "dejus",
        "KR" => "kgrb",
        _ => "pegi",
    };
    let rating = |board: &str| {
        let rating = text(&app["ratings"][board]["rating"]).to_uppercase();
        let short =
            !rating.is_empty() && rating.len() <= 8 && rating.chars().all(|c| c.is_ascii_alphanumeric() || c == '+');
        short.then(|| match (board, rating.as_str()) {
            ("oflc", _) => format!("ACB {rating}"),
            ("dejus", _) => format!("ClassInd {rating}"),
            ("kgrb", _) => format!("GRAC {rating}"),
            _ => format!("{} {rating}", board.to_uppercase()),
        })
    };
    [local, "pegi", "esrb", "usk"].into_iter().find_map(rating).or_else(|| {
        number(&app["required_age"]).filter(|age| (1.0..100.0).contains(age)).map(|age| format!("From {age} years"))
    })
}

fn needs(app: &Value, memory: Option<u64>) -> Vec<Need> {
    let system = match () {
        _ if cfg!(target_os = "macos") => "mac_requirements",
        // Windows games run here too, and for those the store lists nothing under Linux.
        _ if cfg!(target_os = "linux") && app["platforms"]["linux"] == true => "linux_requirements",
        _ => "pc_requirements",
    };
    let html = app[system]["minimum"].as_str().unwrap_or_default();
    html.split("<li>")
        .skip(1)
        .filter_map(|line| {
            let line = without_html(line.split("</li>").next()?);
            let (what, wanted) = line.split_once(':')?;
            let (what, wanted) = (what.trim_matches([' ', '*']).to_owned(), wanted.trim().to_owned());
            let enough = memory.filter(|_| what == "Memory").and_then(|memory| {
                // A part of the memory is always taken before the system starts.
                Some(memory as f64 >= bytes(&wanted)? * 0.9)
            });
            (what.len() < 40 && !what.is_empty() && !wanted.is_empty()).then_some(Need { what, wanted, enough })
        })
        .take(12)
        .collect()
}

/// Reads "8 GB RAM".
fn bytes(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let amount: f64 = text[..end].parse().ok()?;
    let unit = text[end..].trim_start().get(..2)?.to_ascii_uppercase();
    let size = match unit.as_str() {
        "MB" => 1u64 << 20,
        "GB" => 1 << 30,
        _ => return None,
    };
    Some(amount * size as f64)
}

/// Memory of this computer in bytes.
fn memory() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
        Some(line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()? * 1024)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        Some(system.total_memory()).filter(|memory| *memory > 0)
    }
}

fn without_html(html: &str) -> String {
    let mut inside = false;
    let plain: String = html
        .chars()
        .filter(|c| match c {
            '<' => {
                inside = true;
                false
            }
            '>' if inside => {
                inside = false;
                false
            }
            _ => !inside,
        })
        .collect();
    decode_entities(&plain).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_music(item: &Value) -> bool {
    // The store's number for music.
    let title = text(&item["name"]).to_lowercase();
    item["type"] == 11
        || title.contains("soundtrack")
        || title.split(|c: char| !c.is_alphanumeric()).any(|word| word == "ost")
}

/// Each add-on with the address of its picture.
fn parse_extras(answer: &Value, installed: &[u32], currency: Option<&str>) -> Vec<(Extra, Option<String>)> {
    let mut extras: Vec<_> = list(&answer["response"]["store_items"])
        .iter()
        .filter_map(|item| {
            let appid = number(&item["appid"]).filter(|id| *id > 0.0)? as u32;
            let title = Some(text(&item["name"])).filter(|title| !title.is_empty() && item["visible"] != false)?;
            let offer = &item["best_purchase_option"];
            let price =
                currency.and_then(|currency| deals::parse_price(offer, currency)).map(|price| price.now.to_string());
            // Steam's own way to write it, which differs from everywhere else in the app.
            let price = price.unwrap_or_else(|| text(&offer["formatted_final_price"]));
            let price = if item["is_free"] == true { "Free".to_owned() } else { price };
            let format = text(&item["assets"]["asset_url_format"]);
            let picture = text(&item["assets"]["header"]);
            let safe = format.starts_with("steam/apps/") && !format.contains("..") && !picture.contains("..");
            let picture = (safe && !picture.is_empty()).then(|| {
                format!("https://shared.steamstatic.com/store_item_assets/{}", format.replace("${FILENAME}", &picture))
            });
            let extra = Extra {
                appid,
                title,
                price: Some(price).filter(|price| !price.is_empty()),
                savings_percent: number(&offer["discount_pct"]).unwrap_or(0.0).clamp(0.0, 100.0) as u32,
                installed: installed.contains(&appid),
                url: format!("{STEAM}/app/{appid}/"),
                image: None,
            };
            Some((is_music(item), extra, picture))
        })
        .collect();
    // Keeps the store's order, which has the newest first, among equals.
    extras
        .sort_by_key(|(music, extra, _)| (*music, extra.installed, extra.price.is_none(), extra.savings_percent == 0));
    extras.into_iter().map(|(_, extra, picture)| (extra, picture)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_the_store_says() {
        let app = json!({
            "platforms": { "windows": true, "linux": false },
            "supported_languages": "English<strong>*</strong>, French, Portuguese - Brazil<br><strong>*</strong>languages with full audio support",
            "categories": [
                { "id": 1, "description": "Multi-player" }, { "id": 2, "description": "Single-player" },
                { "id": 9, "description": "Co-op" }, { "id": 39, "description": "Shared/Split Screen Co-op" },
                { "id": 22, "description": "Steam Achievements" }
            ],
            "ratings": { "usk": { "rating": "12" }, "pegi": { "rating": "16" }, "esrb": { "rating": "<b>" } },
            "dlc": [5, 6, 5, "x"],
            "pc_requirements": { "minimum": "<strong>Minimum:</strong><br><ul><li>Requires a 64-bit processor<br></li><li><strong>OS *:</strong> Windows 7<br></li><li><strong>Memory:</strong> 4 GB RAM<br></li></ul>" }
        });
        let facts = json!({ "platforms": { "steam_deck_compat_category": 3, "steam_os_compat_category": 2 } });
        let about = parse_about(&app, &facts, "PT", Some(8 << 30));
        assert_eq!((about.deck, about.linux), (Deck::Verified, Some(Runs::Well)));
        let language = |name: &str, audio| Language { name: name.into(), audio };
        assert_eq!(
            about.languages,
            [language("English", true), language("French", false), language("Portuguese - Brazil", false)]
        );
        assert_eq!(about.players, ["Single-player", "Shared/Split Screen Co-op"]);
        assert_eq!(about.age.as_deref(), Some("PEGI 16"));
        assert_eq!(age(&app, "DE").as_deref(), Some("USK 12"));
        assert_eq!(age(&app, "US").as_deref(), Some("PEGI 16"));
        assert_eq!(about.extras, [5, 6]);
        #[cfg(not(target_os = "macos"))]
        {
            let need = |what: &str, wanted: &str, enough| Need { what: what.into(), wanted: wanted.into(), enough };
            assert_eq!(about.needs, [need("OS", "Windows 7", None), need("Memory", "4 GB RAM", Some(true))]);
            assert_eq!(needs(&app, Some(2 << 30))[1].enough, Some(false));
        }
        assert_eq!(parse_about(&Value::Null, &Value::Null, "US", None), About::default());
    }

    #[test]
    fn judges_linux_by_the_best_source() {
        let runs = |native: bool, os: u32, deck: u32| {
            let facts = json!({ "platforms": { "steam_deck_compat_category": deck, "steam_os_compat_category": os } });
            parse_about(&json!({ "platforms": { "linux": native } }), &facts, "US", None).linux
        };
        assert_eq!(runs(true, 1, 1), Some(Runs::Native));
        assert_eq!((runs(false, 2, 1), runs(false, 1, 1)), (Some(Runs::Well), Some(Runs::Badly)));
        assert_eq!(
            (runs(false, 0, 3), runs(false, 0, 2), runs(false, 0, 1)),
            (Some(Runs::Well), Some(Runs::WithHelp), None)
        );
    }

    #[test]
    fn extras_on_sale_come_first() {
        let item = |id: u32, price: &str, off: u32| {
            json!({
                "id": id, "appid": id, "name": format!("Extra {id}"), "visible": true,
                "assets": { "asset_url_format": format!("steam/apps/{id}/${{FILENAME}}?t=1"), "header": "header.jpg" },
                "best_purchase_option": { "formatted_final_price": price, "discount_pct": off }
            })
        };
        let mut odd = item(4, "", 0);
        odd["assets"]["asset_url_format"] = json!("steam/apps/../../x/${FILENAME}");
        let hidden = json!({ "id": 9, "success": 2 });
        let answer = json!({ "response": { "store_items": [item(1, "5€", 0), item(2, "1€", 80), item(3, "2€", 50), odd, hidden] } });
        let extras = parse_extras(&answer, &[2], None);
        assert_eq!(extras.iter().map(|(extra, _)| extra.appid).collect::<Vec<_>>(), [3, 1, 4, 2]);
        assert_eq!((extras[0].0.price.as_deref(), extras[0].0.savings_percent), (Some("2€"), 50));
        let address = "https://shared.steamstatic.com/store_item_assets/steam/apps/3/header.jpg?t=1";
        assert_eq!(extras[0].1.as_deref(), Some(address));
        assert_eq!((&extras[2].0.price, &extras[2].1), (&None, &None));
        assert!(extras[3].0.installed);
    }

    #[test]
    fn extras_have_the_usual_prices_and_music_comes_last() {
        let item = |id: u32, name: &str, off: u32| {
            json!({
                "appid": id, "name": name,
                "best_purchase_option": { "final_price_in_cents": "249", "formatted_final_price": "2,49€", "discount_pct": off }
            })
        };
        let mut songs = item(5, "Gods & Songs", 0);
        songs["type"] = json!(11);
        let items = [
            songs,
            item(1, "Cake Official Soundtrack", 50),
            item(2, "Cake - Frosting", 0),
            item(3, "Cake OST", 0),
            item(4, "Ghost Cake", 0),
        ];
        let extras = parse_extras(&json!({ "response": { "store_items": items } }), &[4], Some("EUR"));
        assert_eq!(extras.iter().map(|(extra, _)| extra.appid).collect::<Vec<_>>(), [2, 4, 1, 5, 3]);
        assert_eq!(extras[0].0.price.as_deref(), Some("€2.49"));
    }

    #[test]
    fn a_series_comes_before_what_is_only_alike() {
        let game = |series: &str, tags: &[(u32, u32)]| {
            let tags: Vec<_> = tags.iter().map(|(id, weight)| json!({ "tagid": id, "weight": weight })).collect();
            json!({ "franchises": [{ "name": series }], "tags": tags })
        };
        let facts = HashMap::from([
            (1, game("Cake", &[(1, 100), (2, 90), (9, 50)])),
            (2, game("Cake", &[(5, 100)])),
            (3, game("", &[(1, 90), (2, 100), (9, 50)])),
            (4, game("", &[(7, 100), (9, 50)])),
        ]);
        let found = compare(1, &[("d", 4), ("c", 3), ("b", 2), ("e", 5)], &facts);
        let similar = |id: &str, series: Option<&str>| Similar { id: id.into(), series: series.map(Into::into) };
        assert_eq!(found, [similar("b", Some("Cake")), similar("c", None)]);
        assert!(compare(8, &[("b", 2)], &facts).is_empty());
    }

    /// Asks the real store: `cargo test about -- --ignored`.
    #[test]
    #[ignore]
    fn live() {
        let game = Game {
            id: "steam:1313140".into(),
            title: "Cult of the Lamb".into(),
            source: Source::Steam,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: Some(1_313_140),
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let config = Config { country: Some("PT".into()), ..Config::default() };
        let about = about(&game, &config).unwrap();
        println!("{about:#?}\nPlaying: {:?}", players_online(&game));
        let extras = extras(&game, &about, &config).unwrap();
        println!("{extras:#?}");
        assert!(about.linux.is_some() && !extras.is_empty() && extras[0].image.is_some());
        let mut other = game.clone();
        (other.id, other.steam_appid) = ("steam:413150".into(), Some(413_150));
        println!("{:?}", similar(&game, &[other]));
        let news = crate::meta::news(&game).unwrap();
        println!("{:#?}", news.iter().take(3).collect::<Vec<_>>());
        assert!(!news.is_empty() && !news[0].lines.is_empty());
        assert!(crate::meta::news_pictures(&news[..3]).iter().any(Option::is_some));
    }
}
