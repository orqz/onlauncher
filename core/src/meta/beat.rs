//! How long a game takes, from IGDB, and a link to its HowLongToBeat page.
//!
//! HowLongToBeat has no public API, so it is only ever linked to.
use super::*;
use std::time::Instant;

const IGDB: &str = "https://api.igdb.com/v4";
const TWITCH_TOKEN: &str = "https://id.twitch.tv/oauth2/token";
const WIKIDATA: &str = "https://query.wikidata.org/sparql";
const HLTB: &str = "https://howlongtobeat.com";

const MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The list had about 41,000 entries in December 2026.
const FEWEST_PAGES: usize = 20_000;
/// IGDB allows four requests a second.
const REQUEST_GAP: Duration = Duration::from_millis(260);
/// How long to leave Wikidata alone after it could not answer.
const WIKIDATA_PAUSE: Duration = HOUR;

const GAME_FIELDS: &str = "name,url,first_release_date,platforms.name,version_parent";

/// Shown when no keys are set; also the error [`beat_times`] returns then.
pub const BEAT_SETUP: &str = "Add your own free Twitch client ID and secret to see how long games take.";

/// Average hours, as reported by players.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeatTimes {
    pub main: Option<f32>,
    pub extras: Option<f32>,
    pub complete: Option<f32>,
    /// Must be shown next to the numbers, linking to `url`.
    pub source: String,
    pub url: Option<String>,
}

/// Whether the keys for [`beat_times`] are set.
pub fn beat_ready(config: &Config) -> bool {
    Keys::from(config).is_some()
}

/// Asks Twitch whether it knows the client ID and secret. Blocking.
pub fn check_beat(config: &Config) -> Check {
    let unknown = || Check::Refused("Twitch does not know this client ID and secret.".into());
    let Some(keys) = Keys::from(config) else { return unknown() };
    match new_token(&keys, 0) {
        Ok(_) => Check::Works,
        Err(error) if error == refused() => unknown(),
        Err(error) => Check::Unsure(error),
    }
}

/// `None` when the game is not known for sure or nobody has sent in times.
/// Blocking; call from a background thread.
pub fn beat_times(game: &Game, config: &Config) -> Result<Option<BeatTimes>, String> {
    let keys = Keys::from(config).ok_or(BEAT_SETUP)?;
    let Some(found) = find_game(game, &keys)? else {
        return Ok(None);
    };
    let ids = found.ids();
    let wanted = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let query = format!("fields game_id,hastily,normally,completely; where game_id = ({wanted}); limit 10;");
    let raw = igdb("game_time_to_beats", &query, &keys)?;
    Ok(ids.iter().find_map(|&id| parse_times(&raw, id, found.url.clone())))
}

/// The game's HowLongToBeat page, or a search there when the page is not known.
/// Needs no keys. Blocking; call from a background thread.
pub fn beat_link(game: &Game) -> String {
    hltb_page(game).unwrap_or_else(|| format!("{HLTB}/?q={}", encode(&search_title(game))))
}

/// Wikidata (CC0) lists which HowLongToBeat page belongs to a Steam id.
///
/// It turns away apps that ask often without giving contact details, so the
/// whole list is fetched once a month instead of asking per game. That also
/// keeps the user's games private.
fn hltb_page(game: &Game) -> Option<String> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let appid = sure_appid(game).ok()?;
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let pages = cached("hltb-pages.json", MONTH, ask_wikidata, Value::is_object);
    hltb_link(&pages.ok()?, appid)
}

/// All pages by Steam id, as JSON.
fn ask_wikidata() -> Result<Vec<u8>, String> {
    // A file, so that restarting the app does not cut the pause short.
    let failure = cache_dir().join("wikidata-failed");
    if is_fresh(&failure, WIKIDATA_PAUSE) {
        return Err("Wikidata is not answering right now.".into());
    }
    let query = "SELECT DISTINCT ?steam ?page WHERE { ?game wdt:P1733 ?steam; wdt:P2816 ?page }";
    let request = agent().get(format!("{WIKIDATA}?query={}", encode(query))).header("Accept", "text/csv");
    let pages = receive(request.call(), JSON_LIMIT).and_then(|csv| {
        let pages = parse_hltb_pages(&String::from_utf8_lossy(&csv));
        // Wikidata cuts an answer short when it runs out of time.
        let whole = pages.as_object().is_some_and(|p| p.len() >= FEWEST_PAGES);
        whole.then(|| pages.to_string().into_bytes()).ok_or_else(|| "Wikidata's answer was cut short.".into())
    });
    if pages.is_err() {
        let _ = write_atomic(&failure, b"");
    }
    pages
}

/// Turns lines such as `620,7231` into `{"620": [7231]}`.
fn parse_hltb_pages(csv: &str) -> Value {
    let mut pages: HashMap<String, Vec<u64>> = HashMap::new();
    for line in csv.lines() {
        if let Some((steam, page)) = line.trim().split_once(',')
            && let (Ok(steam), Ok(page)) = (steam.parse::<u32>(), page.parse())
        {
            pages.entry(steam.to_string()).or_default().push(page);
        }
    }
    serde_json::json!(pages)
}

/// None when several pages claim the same game.
fn hltb_link(pages: &Value, appid: u32) -> Option<String> {
    let [page] = list(&pages[appid.to_string()]) else {
        return None;
    };
    Some(format!("{HLTB}/game/{}", page.as_u64()?))
}

// ---- Finding the game ----

#[derive(Clone, Debug, PartialEq)]
struct Found {
    id: u64,
    /// The game this is an edition of, which usually has the times.
    parent: Option<u64>,
    title: String,
    url: Option<String>,
    year: Option<u32>,
    platforms: Vec<String>,
}

impl Found {
    fn parse(raw: &Value) -> Option<Self> {
        let id = |value: &Value| value.as_u64().filter(|id| *id > 0);
        Some(Found {
            id: id(&raw["id"])?,
            parent: id(&raw["version_parent"]),
            title: text(&raw["name"]),
            url: Some(text(&raw["url"])).filter(|u| u.starts_with("https://www.igdb.com/")),
            year: number(&raw["first_release_date"]).map(year_of),
            platforms: list(&raw["platforms"]).iter().map(|p| text(&p["name"])).collect(),
        })
    }

    fn ids(&self) -> Vec<u64> {
        [self.id].into_iter().chain(self.parent).collect()
    }
}

fn find_game(game: &Game, keys: &Keys) -> Result<Option<Found>, String> {
    // The Steam release of an emulated game is often a remake or a port.
    if game.source != Source::Emulated
        && let Ok(appid) = sure_appid(game)
    {
        let query = format!(
            "fields external_game_source.name,{}; where uid = \"{appid}\"; limit 50;",
            GAME_FIELDS.split(',').map(|f| format!("game.{f}")).collect::<Vec<_>>().join(",")
        );
        let raw = igdb("external_games", &query, keys)?;
        if let Some(found) = pick_by_steam_id(game.original_title(), &raw) {
            return Ok(Some(found));
        }
    }
    let title = search_title(game);
    if match_key(&title).is_empty() {
        return Ok(None);
    }
    let query = format!("search \"{}\"; fields {GAME_FIELDS}; limit 50;", quoted(&title));
    let raw = igdb("games", &query, keys)?;
    Ok(pick_by_title(game, &raw))
}

/// Other stores use plain numbers as well, so the store's name is checked here.
fn pick_by_steam_id(title: &str, raw: &Value) -> Option<Found> {
    let mut found: Vec<Found> = Vec::new();
    for item in list(raw) {
        if match_key(&text(&item["external_game_source"]["name"])) != "steam" {
            continue;
        }
        if let Some(game) = Found::parse(&item["game"])
            && found.iter().all(|f| f.id != game.id)
        {
            found.push(game);
        }
    }
    if found.len() > 1 {
        let titles: Vec<String> = found.iter().map(|f| f.title.clone()).collect();
        let [index] = matching(title, &titles, false)[..] else {
            return None;
        };
        return Some(found.swap_remove(index));
    }
    found.pop()
}

/// Accepts only a single game with this title on this platform.
fn pick_by_title(game: &Game, raw: &Value) -> Option<Found> {
    let emulated = game.source == Source::Emulated;
    let last = last_year(&game.platform).filter(|_| emulated);
    let mut found: Vec<Found> = list(raw)
        .iter()
        .filter_map(Found::parse)
        .filter(|f| f.platforms.iter().any(|p| same_platform(&game.platform, p)))
        .filter(|f| !matches!((f.year, last), (Some(year), Some(last)) if year > last))
        .collect();
    let titles: Vec<String> = found.iter().map(|f| f.title.clone()).collect();
    match matching(&search_title(game), &titles, emulated)[..] {
        [index] => Some(found.swap_remove(index)),
        _ => None,
    }
}

/// ROM names carry region tags such as "(USA)".
fn search_title(game: &Game) -> String {
    if game.source == Source::Emulated { without_tags(game.original_title()) } else { game.original_title().to_owned() }
}

/// Compares one of our platform names with IGDB's, such as
/// "Sega Mega Drive/Genesis".
fn same_platform(ours: &str, theirs: &str) -> bool {
    const ALIASES: &[(&str, &[&str])] = &[
        ("pc", &["pcmicrosoftwindows", "linux", "mac", "dos"]),
        ("entertainmentsystem", &["familycomputer"]),
        ("supernintendo", &["supernintendoentertainmentsystem", "superfamicom"]),
        ("famicomdisksystem", &["familycomputerdisksystem"]),
        ("megacd", &["cd"]),
        ("megadrive32x", &["32x"]),
        ("neogeo", &["neogeoaes", "neogeomvs"]),
        ("neogeopocket", &["neogeopocketcolor"]),
        ("wonderswan", &["wonderswancolor"]),
    ];
    let key = |name: &str| {
        let key = match_key(name);
        let short = key.strip_prefix("nintendo").or_else(|| key.strip_prefix("sega"));
        short.unwrap_or(&key).to_owned()
    };
    let ours = key(ours);
    let aliases = ALIASES.iter().find(|(name, _)| *name == ours).map_or(&[][..], |(_, aliases)| aliases);
    theirs.split('/').any(|part| {
        let part = key(part);
        !part.is_empty() && (part == ours || aliases.contains(&part.as_str()))
    })
}

/// Close enough to tell a game from its remake.
fn year_of(unix_seconds: f64) -> u32 {
    (1970.0 + unix_seconds / 31_556_952.0).max(0.0) as u32
}

fn parse_times(raw: &Value, id: u64, url: Option<String>) -> Option<BeatTimes> {
    let row = list(raw).iter().find(|r| r["game_id"].as_u64() == Some(id))?;
    let hours = |key: &str| number(&row[key]).filter(|seconds| *seconds > 0.0).map(|seconds| (seconds / 3600.0) as f32);
    let times = BeatTimes {
        main: hours("hastily"),
        extras: hours("normally"),
        complete: hours("completely"),
        source: "IGDB".into(),
        url,
    };
    (times.main.is_some() || times.extras.is_some() || times.complete.is_some()).then_some(times)
}

// ---- IGDB ----

struct Keys {
    id: String,
    secret: String,
}

impl Keys {
    fn from(config: &Config) -> Option<Self> {
        let set = |value: Option<&str>| {
            let value = value?.trim();
            let valid = !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric());
            valid.then(|| value.to_owned())
        };
        Some(Keys {
            id: set(config.twitch_client_id.as_deref())?,
            secret: set(config.twitch_client_secret.as_ref().map(Secret::reveal))?,
        })
    }
}

struct Token {
    /// The keys it was made with.
    owner: u64,
    value: String,
    expires: Instant,
}

#[derive(Default)]
struct Session {
    token: Option<Token>,
    last_request: Option<Instant>,
}

fn igdb(endpoint: &str, query: &str, keys: &Keys) -> Result<Value, String> {
    let name = format!("igdb-{endpoint}-{:016x}.json", hash(query));
    cached(&name, MONTH, || request(endpoint, query, keys), Value::is_array)
}

fn request(endpoint: &str, query: &str, keys: &Keys) -> Result<Vec<u8>, String> {
    store::may_ask()?;
    static SESSION: Mutex<Session> = Mutex::new(Session { token: None, last_request: None });
    // Held throughout, so requests go out one at a time.
    let mut session = SESSION.lock().unwrap_or_else(|broken| broken.into_inner());
    let owner = hash(format!("{}:{}", keys.id, keys.secret));
    let token = match session.token.take() {
        Some(token) if token.owner == owner && token.expires > Instant::now() => token,
        _ => new_token(keys, owner)?,
    };
    if let Some(last) = session.last_request {
        thread::sleep(REQUEST_GAP.saturating_sub(last.elapsed()));
    }
    session.last_request = Some(Instant::now());
    let answer = agent()
        .post(format!("{IGDB}/{endpoint}"))
        .header("Client-ID", &keys.id)
        .header("Authorization", format!("Bearer {}", token.value))
        .header("Accept", "application/json")
        .send(query);
    if matches!(answer, Err(ureq::Error::StatusCode(401 | 403))) {
        return Err(refused());
    }
    session.token = Some(token);
    receive(answer, JSON_LIMIT)
}

fn new_token(keys: &Keys, owner: u64) -> Result<Token, String> {
    let answer = agent().post(TWITCH_TOKEN).send_form([
        ("client_id", keys.id.as_str()),
        ("client_secret", keys.secret.as_str()),
        ("grant_type", "client_credentials"),
    ]);
    if matches!(answer, Err(ureq::Error::StatusCode(400 | 401 | 403))) {
        return Err(refused());
    }
    let raw = serde_json::from_slice(&receive(answer, JSON_LIMIT)?).unwrap_or_default();
    parse_token(&raw, owner).ok_or_else(|| "Twitch sent an answer that makes no sense.".into())
}

fn parse_token(raw: &Value, owner: u64) -> Option<Token> {
    let value = text(&raw["access_token"]);
    let valid = !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric());
    let lifetime = Duration::from_secs(raw["expires_in"].as_u64()?.saturating_sub(60));
    Some(Token { owner, value: valid.then_some(value)?, expires: Instant::now().checked_add(lifetime)? })
}

fn refused() -> String {
    "Twitch did not accept the client ID and secret. Check them in the settings.".into()
}

/// Makes a title safe inside a quoted IGDB search.
fn quoted(title: &str) -> String {
    title.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !matches!(c, '"' | '\\')).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::game;
    use super::*;
    use serde_json::json;

    fn entry(id: u64, name: &str, released: i64, platforms: &[&str]) -> Value {
        let platforms: Vec<Value> = platforms.iter().map(|p| json!({"name": p})).collect();
        json!({"id": id, "name": name, "first_release_date": released,
            "platforms": platforms, "url": format!("https://www.igdb.com/games/{id}")})
    }

    #[test]
    fn asks_for_keys_when_none_are_set() {
        let portal = game("Portal 2", Source::Steam, "PC", Some(620));
        let mut config = Config::default();
        assert!(!beat_ready(&config));
        assert_eq!(beat_times(&portal, &config), Err(BEAT_SETUP.into()));
        config.twitch_client_id = Some("abc".into());
        config.twitch_client_secret = Some(Secret::new(" \n"));
        assert!(!beat_ready(&config));
        config.twitch_client_secret = Some(Secret::new(" def\n"));
        assert!(beat_ready(&config));
        config.twitch_client_secret = Some(Secret::new("d\r\nef"));
        assert!(!beat_ready(&config));
    }

    #[test]
    fn steam_ids_must_come_from_steam() {
        let row = |store: &str, game: Value| json!({"external_game_source": {"name": store}, "game": game});
        let lamp = || entry(1, "Lamp Quest", 0, &[]);
        let raw = json!([row("GOG", entry(9, "Other Game", 0, &[])), row("Steam", lamp()), row("Steam", lamp()),]);
        assert_eq!(pick_by_steam_id("Renamed", &raw).map(|f| f.id), Some(1));

        let shared = json!([row("Steam", lamp()), row("Steam", entry(2, "Lamp Quest: Oil", 0, &[])),]);
        let pick = |title| pick_by_steam_id(title, &shared).map(|f| f.id);
        assert_eq!(pick("Lamp Quest Deluxe Edition"), Some(1));
        assert_eq!(pick("Something Else"), None);
        assert_eq!(pick_by_steam_id("Lamp Quest", &json!({"a": 1})), None);
    }

    #[test]
    fn titles_must_fit_the_platform() {
        let raw = json!([
            entry(1, "Lamp Quest", 1_110_000_000, &["PlayStation 2"]),
            entry(
                2,
                "Lamp Quest",
                1_520_000_000,
                &["PlayStation 4", "PC (Microsoft Windows)"]
            ),
            entry(3, "Lamp Quest 2", 1_170_000_000, &["PlayStation 2"]),
            {"id": "bad", "platforms": 4},
        ]);
        let pick = |title, source, platform| pick_by_title(&game(title, source, platform, None), &raw).map(|f| f.id);
        let emulated = Source::Emulated;
        assert_eq!(pick("Lamp Quest (USA)", emulated, "PlayStation 2"), Some(1));
        assert_eq!(pick("Lamp Quest", Source::Epic, "PC"), Some(2));
        assert_eq!(pick("Lamp Quest", emulated, "Saturn"), None);
        assert_eq!(pick("Lamp Quest", emulated, "Unknown console"), None);
        assert_eq!(pick("Lamp", Source::Epic, "PC"), None);

        // Two equally good answers are no answer.
        let twins = json!([entry(1, "Lamp", 0, &["Linux"]), entry(2, "Lamp", 0, &["Mac"])]);
        let lamp = game("Lamp", Source::Local, "PC", None);
        assert_eq!(pick_by_title(&lamp, &twins), None);
        // Too late for the console, whatever the platform list says.
        let late = json!([entry(1, "Lamp", 1_600_000_000, &["PlayStation 2"])]);
        let lamp = game("Lamp", emulated, "PlayStation 2", None);
        assert_eq!(pick_by_title(&lamp, &late), None);
    }

    #[test]
    fn compares_platform_names() {
        for (ours, theirs) in [
            ("Mega Drive", "Sega Mega Drive/Genesis"),
            ("PC Engine", "TurboGrafx-16/PC Engine"),
            ("GameCube", "Nintendo GameCube"),
            ("Nintendo DS", "Nintendo DS"),
            ("Super Nintendo", "Super Nintendo Entertainment System"),
            ("Nintendo Entertainment System", "Family Computer"),
        ] {
            assert!(same_platform(ours, theirs), "{ours} / {theirs}");
        }
        assert!(!same_platform("PlayStation", "PlayStation 2"));
        assert!(!same_platform("Switch", "Nintendo Switch 2"));
        assert!(!same_platform("Nintendo Entertainment System", "Super Famicom"));
        assert_eq!(year_of(1_110_000_000.0), 2005);
        assert_eq!(year_of(-1e18), 0);
    }

    #[test]
    fn parses_times() {
        let raw = json!([
            {"game_id": 5, "hastily": 36000, "normally": 45000, "completely": 0},
            {"game_id": 6, "hastily": 0},
        ]);
        let times = parse_times(&raw, 5, None);
        assert_eq!(
            times,
            Some(BeatTimes { main: Some(10.0), extras: Some(12.5), complete: None, source: "IGDB".into(), url: None })
        );
        assert_eq!(parse_times(&raw, 6, None), None);
        assert_eq!(parse_times(&raw, 7, None), None);
        assert_eq!(parse_times(&json!("nope"), 5, None), None);
    }

    #[test]
    fn editions_fall_back_to_their_game() {
        let mut raw = entry(8, "Lamp Quest Gold Edition", 0, &[]);
        raw["version_parent"] = json!(5);
        raw["url"] = json!("https://example.com/");
        let found = Found::parse(&raw).expect("a valid entry");
        assert_eq!(found.ids(), [8, 5]);
        assert_eq!(found.url, None);
    }

    #[test]
    fn links_only_to_a_single_page() {
        let pages = parse_hltb_pages("steam,page\r\n620,42\r\n7,1\r\n7,2\r\n8,../x\r\n9");
        assert_eq!(hltb_link(&pages, 620).as_deref(), Some("https://howlongtobeat.com/game/42"));
        // Two pages for one game, a broken one, a cut-off line, and none at all.
        for appid in [7, 8, 9, 10] {
            assert_eq!(hltb_link(&pages, appid), None);
        }
    }

    #[test]
    fn handles_tokens_and_quotes() {
        let good = json!({"access_token": "abc123", "expires_in": 5000});
        assert!(parse_token(&good, 1).is_some_and(|t| t.value == "abc123"));
        assert!(parse_token(&json!({"access_token": "a b", "expires_in": 9}), 1).is_none());
        assert!(parse_token(&json!({"message": "no"}), 1).is_none());
        assert_eq!(quoted("A \"B\"\\; C\n"), "A B; C ");
    }

    #[test]
    #[ignore = "uses the network, the real cache and the user's own keys if set"]
    fn live() {
        let config = Config::load();
        for (title, source, platform, id) in [
            ("Hollow Knight", Source::Steam, "PC", Some(367520)),
            ("Portal 2", Source::Steam, "PC", Some(620)),
            ("Terraria", Source::Steam, "PC", Some(105600)),
            ("Celeste", Source::Epic, "PC", None),
            ("God of War (USA)", Source::Emulated, "PlayStation 2", None),
        ] {
            let game = game(title, source, platform, id);
            println!("{title}: {}", beat_link(&game));
            println!("  {:?}", beat_times(&game, &config));
        }
    }
}
