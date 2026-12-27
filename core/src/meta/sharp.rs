//! Game art at twice the size of what Steam keeps on the PC.
//!
//! The interface shows the local picture at once and swaps the sharp one in when it arrives.
use super::*;
use std::sync::{Arc, Condvar, MutexGuard, mpsc};
use std::time::Instant;

pub(super) const BROWSE: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
const ASSETS: &str = "https://shared.steamstatic.com/store_item_assets";

/// Only this many games around the selection are ever fetched.
const NEARBY: usize = 7;
/// The same for a screen full of small covers.
const COVERS: usize = 18;
/// Room for the art of about 250 games.
const DISK_LIMIT: u64 = 512 << 20;
/// How long to leave a picture alone after it could not be had.
const RETRY: Duration = Duration::from_secs(10 * 60);

/// Pictures to show in place of the local ones; None keeps those.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharpArt {
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
}

/// Fetches sharp art for the games around the selection on a thread of its own.
pub struct Sharpener {
    queue: Arc<Queue>,
    done: Mutex<mpsc::Receiver<(String, SharpArt)>>,
}

impl Default for Sharpener {
    fn default() -> Self {
        Self::new()
    }
}

impl Sharpener {
    pub fn new() -> Self {
        let queue = Arc::new(Queue::default());
        let (tx, rx) = mpsc::channel();
        let theirs = queue.clone();
        thread::spawn(move || work(&theirs, &tx));
        Self { queue, done: Mutex::new(rx) }
    }

    /// Replaces what is being fetched. Call it when the selection comes to rest,
    /// with the selected game first, or with no games to stop, as when one starts.
    pub fn near(&self, games: &[&Game]) {
        self.want(games.iter().filter_map(|g| Wanted::new(g)), NEARBY);
    }

    /// The same for Steam games that the user does not have, such as those on sale.
    /// Their art arrives under [`app_key`].
    pub fn near_apps(&self, appids: &[u32]) {
        self.want(appids.iter().map(|&id| Wanted::app(id)), COVERS);
    }

    fn want(&self, wanted: impl Iterator<Item = Wanted>, most: usize) {
        let mut state = self.queue.lock();
        state.wanted = wanted.take(most).collect();
        state.turn += 1;
        self.queue.changed.notify_one();
    }

    /// Game ids and their art, as it arrives. Never blocks.
    /// Old files get deleted, so fall back to the local picture if one fails to load.
    pub fn take(&self) -> Vec<(String, SharpArt)> {
        let done = self.done.lock();
        done.map(|done| done.try_iter().collect()).unwrap_or_default()
    }
}

impl Drop for Sharpener {
    fn drop(&mut self) {
        self.queue.lock().closed = true;
        self.queue.changed.notify_one();
    }
}

/// What the art of a game asked for with [`Sharpener::near_apps`] is called. Differs from the ids of
/// games, whose own pictures may have been chosen by the user.
pub fn app_key(appid: u32) -> String {
    format!("app:{appid}")
}

/// The cover and the wide art of any Steam game, such as one a friend is playing. Blocking.
pub fn steam_art(appid: u32) -> SharpArt {
    let Some(urls) = addresses(&[appid]).remove(&appid) else {
        return SharpArt::default();
    };
    let mut found = download_to(&dir(), &[urls.cover, urls.hero]).into_iter();
    let art = SharpArt { cover: found.next().flatten(), hero: found.next().flatten(), logo: None };
    [&art.cover, &art.hero].into_iter().flatten().for_each(|path| touch(path));
    art
}

/// The web address of a Steam game's cover, once it is certain that there is a picture. Blocking.
pub(super) fn public_cover(appid: u32) -> Option<String> {
    // The normal size is plenty, and it is there more often than the sharp one.
    let urls = addresses(&[appid]).remove(&appid)?.cover;
    urls.into_iter().rev().find(|url| image(&dir(), url).is_some())
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    wanted: Vec<Wanted>,
    turn: u64,
    closed: bool,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Waits for a turn other than `seen`. None once nobody is listening.
    fn next(&self, seen: u64) -> Option<(u64, Vec<Wanted>)> {
        let state = self.lock();
        let waiting = |state: &mut State| !state.closed && state.turn == seen;
        let state = self.changed.wait_while(state, waiting);
        let state = state.unwrap_or_else(|broken| broken.into_inner());
        (!state.closed).then(|| (state.turn, state.wanted.clone()))
    }

    fn is_current(&self, turn: u64) -> bool {
        let state = self.lock();
        !state.closed && state.turn == turn
    }
}

fn dir() -> PathBuf {
    cache_dir().join("sharp")
}

fn work(queue: &Queue, done: &mpsc::Sender<(String, SharpArt)>) {
    let mut turn = 0;
    let mut missing: HashMap<String, Instant> = HashMap::new();
    while let Some((next, wanted)) = queue.next(turn) {
        turn = next;
        if wanted.is_empty() {
            continue;
        }
        let ids: Vec<u32> = wanted.iter().map(|w| w.appid).collect();
        let known = addresses(&ids);
        missing.retain(|_, since| since.elapsed() < RETRY);
        for game in &wanted {
            if !queue.is_current(turn) {
                break;
            }
            let Some(found) = known.get(&game.appid) else {
                continue;
            };
            let urls = game.urls(found).map(|mut urls| {
                urls.retain(|url| !missing.contains_key(url));
                urls
            });
            let pictures = download_to(&dir(), &urls);
            for (picture, urls) in pictures.iter().zip(&urls) {
                match picture {
                    Some(path) => touch(path),
                    None => missing.extend(urls.iter().map(|url| (url.clone(), Instant::now()))),
                }
            }
            let mut pictures = pictures.into_iter();
            let art = SharpArt {
                cover: pictures.next().flatten(),
                hero: pictures.next().flatten(),
                logo: pictures.next().flatten(),
            };
            // For a game that is not here nobody knows better, so that there is nothing is an answer too.
            let stranger = game.id == app_key(game.appid);
            if (stranger || art != SharpArt::default()) && done.send((game.id.clone(), art)).is_err() {
                return;
            }
        }
        prune(&dir(), DISK_LIMIT);
    }
}

// ---- Which pictures ----

#[derive(Clone)]
struct Wanted {
    id: String,
    appid: u32,
    cover: Local,
    hero: Local,
    logo: Vec<String>,
}

/// What the PC already has for one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Local {
    Nothing,
    Small,
    /// Picked by the user in Steam, so never replaced.
    Chosen,
}

impl Local {
    fn of(path: &Option<PathBuf>) -> Self {
        match path {
            None => Local::Nothing,
            Some(path) if path.parent().is_some_and(|dir| dir.ends_with("config/grid")) => Local::Chosen,
            Some(_) => Local::Small,
        }
    }

    /// `urls` holds the sharp address first and the normal one last.
    fn pick(self, urls: &[String]) -> Vec<String> {
        let sharp = |url: &&String| url.contains("_2x.");
        match self {
            Local::Nothing => urls.to_vec(),
            Local::Small => urls.iter().filter(sharp).cloned().collect(),
            Local::Chosen => Vec::new(),
        }
    }
}

impl Wanted {
    fn new(game: &Game) -> Option<Self> {
        let appid = game.steam_appid?;
        Some(Self {
            id: game.id.clone(),
            appid,
            cover: Local::of(&game.cover),
            hero: Local::of(&game.hero),
            logo: Local::of(&game.logo).pick(&logo_urls(appid, game.logo.as_deref())),
        })
    }

    fn app(appid: u32) -> Self {
        Self { id: app_key(appid), appid, cover: Local::Nothing, hero: Local::Nothing, logo: logo_urls(appid, None) }
    }

    fn urls(&self, known: &Addresses) -> [Vec<String>; 3] {
        [self.cover.pick(&known.cover), self.hero.pick(&known.hero), self.logo.clone()]
    }
}

// ---- Where they are ----

/// Web addresses of one game's art, sharp ones first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Addresses {
    pub cover: Vec<String>,
    pub hero: Vec<String>,
    /// The store's wide picture with the logo on it, 616 by 353.
    pub capsule: Vec<String>,
}

/// Newer art sits in folders with unguessable names, which the store's own
/// lookup knows. Games it can't tell about get the classic addresses.
pub(super) fn addresses(ids: &[u32]) -> HashMap<u32, Addresses> {
    let path = |id: u32| cache_dir().join(format!("art-{id}.json"));
    let read = |id: u32| serde_json::from_slice::<Value>(&fs::read(path(id)).ok()?).ok();
    let (fresh, old): (Vec<u32>, Vec<u32>) = ids.iter().partition(|&&id| is_fresh(&path(id), WEEK));
    let mut assets: HashMap<u32, Value> = HashMap::new();
    if !old.is_empty()
        && let Ok(bytes) = fetch(&browse_url(&old), JSON_LIMIT)
        && let Ok(answer) = serde_json::from_slice::<Value>(&bytes)
    {
        for (id, found) in parse_items(&answer) {
            let _ = write_atomic(&path(id), found.to_string().as_bytes());
            assets.insert(id, found);
        }
    }
    for id in fresh.into_iter().chain(old) {
        if !assets.contains_key(&id)
            && let Some(saved) = read(id)
        {
            assets.insert(id, saved);
        }
    }
    let of = |&id: &u32| (id, parse_addresses(id, assets.get(&id).unwrap_or(&Value::Null)));
    ids.iter().map(of).collect()
}

fn browse_url(ids: &[u32]) -> String {
    let ids: Vec<Value> = ids.iter().map(|id| serde_json::json!({ "appid": id })).collect();
    let input = serde_json::json!({
        "ids": ids,
        "context": { "language": "english", "country_code": "US" },
        "data_request": { "include_assets": true },
    });
    format!("{BROWSE}?input_json={}", encode(&input.to_string()))
}

/// The `assets` of every game the store answered for, null if it lists none.
fn parse_items(answer: &Value) -> Vec<(u32, Value)> {
    let items = list(&answer["response"]["store_items"]).iter();
    items
        .filter_map(|item| {
            // "appid" is left out for games the store does not show.
            let id = number(&item["id"])? as u32;
            Some((id, item["assets"].clone()))
        })
        .collect()
}

fn parse_addresses(id: u32, assets: &Value) -> Addresses {
    let format = assets["asset_url_format"].as_str().unwrap_or_default();
    let urls = |names: &[&str]| -> Vec<String> {
        let files = names.iter().filter_map(|name| assets[*name].as_str());
        files.filter_map(|file| asset_url(id, format, file)).collect()
    };
    let or_classic = |found: Vec<String>, names: &[&str]| {
        if !found.is_empty() {
            return found;
        }
        let classic = names.iter().map(|name| format!("{STEAM_ART}/{id}/{name}"));
        classic.collect()
    };
    Addresses {
        cover: or_classic(
            urls(&["library_capsule_2x", "library_capsule"]),
            &["library_600x900_2x.jpg", "library_600x900.jpg"],
        ),
        hero: or_classic(urls(&["library_hero_2x", "library_hero"]), &["library_hero_2x.jpg", "library_hero.jpg"]),
        capsule: or_classic(urls(&["main_capsule"]), &["capsule_616x353.jpg"]),
    }
}

/// Fills a file name into e.g. `steam/apps/620/${FILENAME}?t=1790187113`.
fn asset_url(id: u32, format: &str, file: &str) -> Option<String> {
    let (folder, version) = format.split_once("${FILENAME}")?;
    let safe = |c: char| c.is_ascii_alphanumeric() || "/_-.".contains(c);
    if folder != format!("steam/apps/{id}/") || file.contains("..") || !file.chars().all(safe) {
        return None;
    }
    // A file in a hashed folder never changes, while the version does whenever
    // anything on the store page does.
    let version = if file.contains('/') { "" } else { version };
    let plain = version.chars().all(|c| c.is_ascii_alphanumeric() || "?=".contains(c));
    plain.then(|| format!("{ASSETS}/{folder}{file}{version}"))
}

/// The store lookup leaves logos out, but Steam's own cache uses the same
/// folder names as the server: `librarycache/620/<hash>/logo.png`.
fn logo_urls(id: u32, local: Option<&Path>) -> Vec<String> {
    let folder = local.and_then(|path| path.parent()?.file_name()?.to_str());
    let hash = folder.filter(|name| name.len() == 40 && name.bytes().all(|b| b.is_ascii_hexdigit()));
    let base = match hash {
        Some(hash) => format!("{STEAM_ART}/{id}/{hash}"),
        None => format!("{STEAM_ART}/{id}"),
    };
    ["logo_2x.png", "logo.png"].map(|name| format!("{base}/{name}")).into()
}

#[cfg(test)]
mod tests {
    use super::super::tests::game;
    use super::*;
    use serde_json::json;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn finds_art_in_hashed_folders() {
        let assets = json!({
            "asset_url_format": "steam/apps/7/${FILENAME}?t=99",
            "library_capsule": "library_600x900.jpg",
            "library_capsule_2x": "library_600x900_2x.jpg",
            "main_capsule": "capsule_616x353.jpg",
            "library_hero": format!("{HASH}/library_hero.jpg"),
            "library_hero_2x": format!("{HASH}/library_hero_2x.jpg"),
        });
        let found = parse_addresses(7, &assets);
        assert_eq!(found.cover[0], format!("{ASSETS}/steam/apps/7/library_600x900_2x.jpg?t=99"));
        assert_eq!(found.hero[0], format!("{ASSETS}/steam/apps/7/{HASH}/library_hero_2x.jpg"));
        assert_eq!((found.cover.len(), found.hero.len()), (2, 2));
        assert_eq!(found.capsule, [format!("{ASSETS}/steam/apps/7/capsule_616x353.jpg?t=99")]);
    }

    #[test]
    fn unknown_games_get_the_classic_addresses() {
        let classic = parse_addresses(7, &Value::Null);
        assert_eq!(classic.cover[0], format!("{STEAM_ART}/7/library_600x900_2x.jpg"));
        assert_eq!(classic.hero[0], format!("{STEAM_ART}/7/library_hero_2x.jpg"));
        // Addresses that lead elsewhere are not used.
        for (format, file) in [
            ("steam/apps/8/${FILENAME}", "library_hero_2x.jpg"),
            ("steam/apps/7/${FILENAME}", "../8/library_hero_2x.jpg"),
            ("steam/apps/7/${FILENAME}", "a?b.jpg"),
            ("steam/apps/7/", "library_hero_2x.jpg"),
        ] {
            assert_eq!(asset_url(7, format, file), None);
        }
    }

    #[test]
    fn reads_the_store_answer() {
        let answer = json!({"response": {"store_items": [
            {"id": 7, "appid": 7, "success": 1, "assets": {"library_hero": "a.jpg"}},
            {"id": 8, "success": 15},
            {"success": 1},
        ]}});
        let items = parse_items(&answer);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], (7, json!({"library_hero": "a.jpg"})));
        assert_eq!(items[1], (8, Value::Null));
        assert!(parse_items(&json!([])).is_empty());
        assert!(browse_url(&[7]).contains("%22appid%22%3A7"));
    }

    #[test]
    fn only_fetches_what_is_better() {
        let mut local = game("Seven", Source::Steam, "PC", Some(7));
        local.cover = Some("/steam/userdata/1/config/grid/7p.png".into());
        local.hero = Some("/steam/appcache/librarycache/7/library_hero.jpg".into());
        local.logo = Some(format!("/steam/appcache/librarycache/7/{HASH}/logo.png").into());
        let known = parse_addresses(7, &Value::Null);
        let urls = Wanted::new(&local).unwrap().urls(&known);
        assert!(urls[0].is_empty());
        assert_eq!(urls[1], [format!("{STEAM_ART}/7/library_hero_2x.jpg")]);
        assert_eq!(urls[2], [format!("{STEAM_ART}/7/{HASH}/logo_2x.png")]);

        let bare = Wanted::new(&game("Seven", Source::Steam, "PC", Some(7))).unwrap();
        assert_eq!(bare.urls(&known).map(|urls| urls.len()), [2, 2, 2]);
        assert!(Wanted::new(&game("Seven", Source::Local, "PC", None)).is_none());
    }

    #[test]
    fn a_new_selection_replaces_the_old_one() {
        // Built without its thread, so nothing is fetched.
        let sharpener = Sharpener { queue: Arc::default(), done: Mutex::new(mpsc::channel().1) };
        let games: Vec<Game> = (1..20).map(|id| game("Game", Source::Steam, "PC", Some(id))).collect();
        let games: Vec<&Game> = games.iter().collect();
        sharpener.near(&games);
        let (turn, wanted) = sharpener.queue.next(0).unwrap();
        assert_eq!((wanted.len(), wanted[0].appid), (NEARBY, 1));
        sharpener.near(&games[5..6]);
        assert!(!sharpener.queue.is_current(turn));
        let (turn, wanted) = sharpener.queue.next(turn).unwrap();
        assert_eq!((wanted.len(), wanted[0].appid), (1, 6));
        assert!(sharpener.take().is_empty());
        sharpener.near_apps(&[7, 8]);
        let (turn, wanted) = sharpener.queue.next(turn).unwrap();
        assert_eq!((wanted.len(), wanted[1].id.as_str()), (2, "app:8"));
        let urls = wanted[0].urls(&parse_addresses(7, &Value::Null));
        assert_eq!(urls.map(|urls| urls.len()), [2, 2, 2]);
        let queue = sharpener.queue.clone();
        drop(sharpener);
        assert!(queue.next(turn).is_none());
    }

    #[test]
    #[ignore = "uses the network and the real cache"]
    fn live() {
        let games = [5_099_290, 774_801, 620].map(|id| game(&id.to_string(), Source::Steam, "PC", Some(id)));
        let sharpener = Sharpener::new();
        sharpener.near(&games.each_ref());
        for _ in 0..30 {
            thread::sleep(Duration::from_secs(1));
            for found in sharpener.take() {
                println!("{found:#?}");
            }
        }
    }
}
