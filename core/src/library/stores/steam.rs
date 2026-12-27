//! Steam games, and the shortcuts to other programs added to Steam.
use super::registry::{self, Hive};
use super::vdf::{self, Value};
use super::{appinfo, env_dir, home, is_extra, pc_game};
use crate::library::facts::Facts;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Account folders are named by the lower half of the 64-bit Steam id.
const FIRST_STEAM_ID: u64 = 76_561_197_960_265_728;

pub fn scan() -> Vec<Game> {
    let mut seen = HashSet::new();
    install_dirs()
        .into_iter()
        .filter_map(|dir| dir.canonicalize().ok())
        // On Linux most of these are links to the same folder.
        .filter(|dir| seen.insert(dir.clone()))
        .flat_map(|dir| scan_install(&dir))
        .collect()
}

/// Whether Steam's data on the game mentions anti-cheat. None when there is no data.
pub fn mentions_anticheat(appid: u32) -> Option<bool> {
    install_dirs().iter().find_map(|dir| appinfo::mentions_anticheat(&dir.join("appcache"), appid))
}

/// What Steam's data says about each game in `wanted`, as far as Steam has seen them.
pub fn facts(wanted: &HashSet<u32>) -> HashMap<u32, Facts> {
    let installs: BTreeSet<_> = install_dirs().iter().filter_map(|dir| dir.canonicalize().ok()).collect();
    installs.iter().flat_map(|dir| appinfo::facts(&dir.join("appcache"), wanted)).collect()
}

fn install_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        [
            registry::text(Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath"),
            registry::text(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
        ]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .chain([env_dir("ProgramFiles(x86)", r"C:\Program Files (x86)").join("Steam")])
        .collect()
    } else if cfg!(target_os = "macos") {
        vec![home().join("Library/Application Support/Steam")]
    } else {
        [
            ".steam/steam",
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ]
        .map(|dir| home().join(dir))
        .into()
    }
}

/// Bytes on disk by game id, as Steam counts them.
pub fn sizes() -> HashMap<String, u64> {
    let installs: BTreeSet<_> = install_dirs().iter().filter_map(|dir| dir.canonicalize().ok()).collect();
    let libraries: BTreeSet<_> = installs.iter().flat_map(|steam| libraries(steam)).collect();
    libraries
        .iter()
        .flat_map(|library| manifests(library))
        .filter_map(|m| Some((format!("steam:{}", m.appid), m.size?)))
        .collect()
}

struct Manifest {
    appid: u32,
    name: String,
    install_dir: PathBuf,
    last_played: Option<u64>,
    size: Option<u64>,
}

#[derive(Default)]
struct Played {
    minutes: Option<u32>,
    last: Option<u64>,
}

fn scan_install(steam: &Path) -> Vec<Game> {
    let account = account_dir(steam);
    let mut history = account.as_deref().map(play_history).unwrap_or_default();
    let manifests: Vec<Manifest> = libraries(steam).iter().flat_map(|library| manifests(library)).collect();
    let kinds = appinfo::kinds(&steam.join("appcache"), &manifests.iter().map(|m| m.appid).collect());

    let mut games: Vec<Game> = manifests
        .into_iter()
        .filter(|m| is_game(m.appid, &m.name, kinds.get(&m.appid).map(String::as_str)))
        .map(|m| {
            let played = history.remove(&m.appid).unwrap_or_default();
            let launch = LaunchTarget::Uri(format!("steam://rungameid/{}", m.appid));
            let mut game = pc_game(format!("steam:{}", m.appid), m.name, Source::Steam, launch);
            game.install_dir = Some(m.install_dir);
            game.steam_appid = Some(m.appid);
            game.playtime = played.minutes;
            game.last_played = played.last.or(m.last_played);
            add_custom_art(&mut game, account.as_deref(), m.appid);
            add_store_art(&mut game, &steam.join("appcache/librarycache").join(m.appid.to_string()));
            game
        })
        .collect();
    if let Some(account) = &account {
        games.extend(shortcuts(account));
    }
    games
}

/// An app in the user's account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct App {
    pub id: u32,
    pub name: String,
    pub minutes: Option<u32>,
    pub last_played: Option<u64>,
}

/// The games among `apps`, which open Steam's install dialog when launched.
pub fn owned<'a>(apps: impl Iterator<Item = &'a App>) -> Vec<Game> {
    let installs: BTreeSet<_> = install_dirs().iter().filter_map(|dir| dir.canonicalize().ok()).collect();
    owned_in(&installs, &apps.collect::<Vec<_>>())
}

fn owned_in(installs: &BTreeSet<PathBuf>, apps: &[&App]) -> Vec<Game> {
    let ids = apps.iter().map(|app| app.id).collect();
    let kinds: HashMap<_, _> =
        installs.iter().flat_map(|steam| appinfo::kinds(&steam.join("appcache"), &ids)).collect();
    let accounts: Vec<_> = installs.iter().map(|steam| (steam, account_dir(steam))).collect();
    apps.iter()
        .filter(|app| {
            let kind = kinds.get(&app.id).map(String::as_str);
            is_game(app.id, &app.name, kind) && (kind.is_some() || !is_extra(&app.name))
        })
        .map(|app| {
            let install = LaunchTarget::Uri(format!("steam://install/{}", app.id));
            let mut game = pc_game(format!("steam:{}", app.id), app.name.clone(), Source::Steam, install);
            game.steam_appid = Some(app.id);
            game.playtime = app.minutes;
            game.last_played = app.last_played;
            for (steam, account) in &accounts {
                if game.cover.is_none() {
                    add_custom_art(&mut game, account.as_deref(), app.id);
                    add_store_art(&mut game, &steam.join("appcache/librarycache").join(app.id.to_string()));
                }
            }
            game
        })
        .collect()
}

/// Folders that hold a `steamapps` folder.
fn libraries(steam: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![steam.to_owned()];
    for file in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
        let Some(vdf) = vdf::read(&steam.join(file)) else { continue };
        for (key, library) in vdf.get("libraryfolders").map(Value::entries).unwrap_or_default() {
            // Before 2021 each number was followed directly by the path.
            let path = library.text("path").or(library.as_str());
            if let Some(path) = path.filter(|_| key.parse::<u32>().is_ok()) {
                dirs.push(path.into());
            }
        }
    }
    let mut seen = HashSet::new();
    dirs.into_iter().filter_map(|dir| dir.canonicalize().ok()).filter(|dir| seen.insert(dir.clone())).collect()
}

fn manifests(library: &Path) -> Vec<Manifest> {
    let steamapps = library.join("steamapps");
    fs::read_dir(&steamapps)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "acf"))
        .filter_map(|path| manifest(&vdf::read(&path)?, &steamapps))
        .collect()
}

/// None unless the app is fully installed.
fn manifest(vdf: &Value, steamapps: &Path) -> Option<Manifest> {
    const FULLY_INSTALLED: i64 = 4;
    let app = vdf.get("AppState")?;
    if app.number("StateFlags")? & FULLY_INSTALLED == 0 {
        return None;
    }
    Some(Manifest {
        appid: app.number("appid")?.try_into().ok()?,
        name: app.text("name")?.to_owned(),
        install_dir: steamapps.join("common").join(app.text("installdir")?),
        last_played: timestamp(app, "LastPlayed"),
        size: app.number("SizeOnDisk").and_then(|size| u64::try_from(size).ok()).filter(|size| *size > 0),
    })
}

/// Steam writes 0 for "never".
fn timestamp(value: &Value, key: &str) -> Option<u64> {
    value.number(key)?.try_into().ok().filter(|&time| time > 0)
}

fn is_game(appid: u32, name: &str, kind: Option<&str>) -> bool {
    const REDISTRIBUTABLES: u32 = 228_980;
    if appid == REDISTRIBUTABLES {
        return false;
    }
    match kind {
        Some(kind) => matches!(kind, "game" | "demo" | "beta" | "mod"),
        None => !is_tool_name(name),
    }
}

/// Used when Steam's cache does not say what an app is.
fn is_tool_name(name: &str) -> bool {
    name.starts_with("Steam Linux Runtime")
        || name.strip_prefix("Proton ").is_some_and(|rest| {
            rest.starts_with(|c: char| c.is_ascii_digit())
                || ["Experimental", "Hotfix", "Next", "BattlEye", "EasyAntiCheat"].iter().any(|v| rest.starts_with(v))
        })
}

/// The folder of the account that signed in most recently.
fn account_dir(steam: &Path) -> Option<PathBuf> {
    let userdata = steam.join("userdata");
    let recent = vdf::read(&steam.join("config/loginusers.vdf")).and_then(|vdf| {
        vdf.get("users")?
            .entries()
            .iter()
            .filter_map(|(id, user)| {
                let folder = id.parse::<u64>().ok()?.checked_sub(FIRST_STEAM_ID)?;
                let dir = userdata.join(folder.to_string());
                dir.is_dir().then_some(((user.number("MostRecent") == Some(1), user.number("Timestamp")), dir))
            })
            .max_by_key(|(recency, _)| *recency)
            .map(|(_, dir)| dir)
    });
    recent.or_else(|| subfolders(&userdata).into_iter().max_by_key(|dir| modified(&dir.join("config/localconfig.vdf"))))
}

fn play_history(account: &Path) -> HashMap<u32, Played> {
    let Some(vdf) = vdf::read(&account.join("config/localconfig.vdf")) else { return HashMap::new() };
    let apps = vdf.at(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]);
    apps.map(Value::entries)
        .unwrap_or_default()
        .iter()
        .filter_map(|(id, app)| {
            let minutes = app.number("Playtime").and_then(|minutes| minutes.try_into().ok());
            Some((id.parse().ok()?, Played { minutes, last: timestamp(app, "LastPlayed") }))
        })
        .collect()
}

/// Programs the user added to Steam by hand.
fn shortcuts(account: &Path) -> Vec<Game> {
    let vdf = fs::read(account.join("config/shortcuts.vdf")).ok().and_then(|bytes| vdf::parse_binary(&bytes, None));
    let list = vdf.as_ref().and_then(|vdf| vdf.get("shortcuts")).map(Value::entries).unwrap_or_default();
    list.iter()
        .filter(|(_, item)| item.number("IsHidden") != Some(1))
        .filter_map(|(_, item)| {
            // Stored as a signed number, used everywhere else as an unsigned one.
            let id = i32::try_from(item.number("appid")?).ok()?.cast_unsigned();
            let run_id = u64::from(id) << 32 | 0x0200_0000;
            let mut game = pc_game(
                format!("steam-shortcut:{id}"),
                item.text("AppName")?.to_owned(),
                Source::Steam,
                LaunchTarget::Uri(format!("steam://rungameid/{run_id}")),
            );
            game.install_dir = item.text("StartDir").map(|dir| dir.trim_matches('"').into());
            game.last_played = timestamp(item, "LastPlayTime");
            add_custom_art(&mut game, Some(account), id);
            Some(game)
        })
        .collect()
}

// ---- For the page of one game ----

/// An update that Steam has not installed yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    /// Still to download, when Steam knows it already.
    pub bytes: Option<u64>,
    /// Steam began with it. Whether it is at it right now is not in its files.
    pub begun: bool,
}

/// The updates that wait for these games, by Steam's own files. Nothing is asked of Steam.
pub fn updates(appids: &[u32]) -> Vec<(u32, Update)> {
    updates_in(&all_libraries(), appids)
}

fn updates_in(libraries: &[PathBuf], appids: &[u32]) -> Vec<(u32, Update)> {
    let of = |appid: &u32| Some((*appid, waiting(manifest_in(libraries, *appid)?.get("AppState")?)?));
    appids.iter().filter_map(of).collect()
}

fn waiting(app: &Value) -> Option<Update> {
    const UPDATE_REQUIRED: i64 = 2;
    const UPDATE_RUNNING: i64 = 256;
    const UPDATE_STARTED: i64 = 1024;
    let target = app.number("TargetBuildID").filter(|build| *build > 0);
    let newer = target.is_some_and(|target| app.number("buildid").is_some_and(|build| build != target));
    let flags = app.number("StateFlags")?;
    if flags & UPDATE_REQUIRED == 0 && !newer {
        return None;
    }
    let number = |key| app.number(key).and_then(|bytes| u64::try_from(bytes).ok()).unwrap_or(0);
    let left = number("BytesToDownload").saturating_sub(number("BytesDownloaded"));
    Some(Update { bytes: Some(left).filter(|left| *left > 0), begun: flags & (UPDATE_RUNNING | UPDATE_STARTED) != 0 })
}

/// The add-ons of a game that are installed.
pub fn installed_extras(appid: u32) -> Vec<u32> {
    let Some(manifest) = manifest_of(appid) else { return Vec::new() };
    let depots = manifest.at(&["AppState", "InstalledDepots"]).map(Value::entries).unwrap_or_default();
    let mut extras: Vec<u32> =
        depots.iter().filter_map(|(_, depot)| depot.number("dlcappid")?.try_into().ok()).collect();
    extras.sort_unstable();
    extras.dedup();
    extras
}

fn manifest_of(appid: u32) -> Option<Value> {
    manifest_in(&all_libraries(), appid)
}

fn manifest_in(libraries: &[PathBuf], appid: u32) -> Option<Value> {
    let name = format!("steamapps/appmanifest_{appid}.acf");
    libraries.iter().find_map(|library| vdf::read(&library.join(&name)))
}

fn all_libraries() -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let dirs = install_dirs().into_iter().flat_map(|dir| libraries(&dir));
    dirs.filter(|dir| seen.insert(dir.clone())).collect()
}

/// Folders that hold Proton versions, from Steam itself and those the user added to it.
pub fn proton_folders() -> Vec<PathBuf> {
    let own = install_dirs().into_iter().map(|dir| dir.join("compatibilitytools.d"));
    let common = all_libraries().into_iter().map(|dir| dir.join("steamapps/common"));
    own.chain(["/usr/share/steam/compatibilitytools.d".into()]).chain(common).collect()
}

/// The Windows that Proton made for a game.
pub fn windows_folder(install_dir: &Path, appid: u32) -> Option<PathBuf> {
    let steamapps = install_dir.parent()?.parent()?;
    Some(steamapps.join(format!("compatdata/{appid}/pfx"))).filter(|dir| dir.is_dir())
}

/// The user's own pictures of a game, taken with Steam. Newest first.
pub fn screenshots(appid: u32) -> Vec<PathBuf> {
    let accounts = install_dirs().into_iter().filter_map(|dir| account_dir(&dir.canonicalize().ok()?));
    let mut seen = HashSet::new();
    accounts.filter(|dir| seen.insert(dir.clone())).flat_map(|dir| screenshots_in(&dir, appid)).collect()
}

fn screenshots_in(account: &Path, appid: u32) -> Vec<PathBuf> {
    const MOST: usize = 20_000;
    let entries = fs::read_dir(account.join(format!("760/remote/{appid}/screenshots")))
        .into_iter()
        .flatten()
        .flatten()
        .take(MOST);
    let mut pictures: Vec<PathBuf> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jpg" || ext == "png"))
        .collect();
    // Steam names them by date and time.
    pictures.sort_by(|a, b| b.cmp(a));
    pictures
}

/// Art the user picked in Steam.
fn add_custom_art(game: &mut Game, account: Option<&Path>, id: u32) {
    let Some(grid) = account.map(|dir| dir.join("config/grid")) else { return };
    let find = |suffix: &str| {
        ["png", "jpg", "jpeg", "webp"]
            .iter()
            .map(|ext| grid.join(format!("{id}{suffix}.{ext}")))
            .find(|path| path.is_file())
    };
    game.cover = find("p");
    game.hero = find("_hero");
    game.logo = find("_logo");
}

/// Art Steam downloaded, for whatever is still missing.
fn add_store_art(game: &mut Game, cache: &Path) {
    // Files are either right here or one folder deeper. Replaced art can stay
    // behind in its old folder, so the newest folder goes first.
    let mut dirs = subfolders(cache);
    dirs.sort_by_key(|dir| std::cmp::Reverse(modified(dir)));
    dirs.insert(0, cache.to_owned());
    let find = |name: &str| dirs.iter().map(|dir| dir.join(name)).find(|path| path.is_file());

    game.cover = game.cover.take().or_else(|| find("library_600x900.jpg")).or_else(|| find("library_capsule.jpg"));
    game.hero = game.hero.take().or_else(|| find("library_hero.jpg"));
    game.logo = game.logo.take().or_else(|| find("logo.png"));
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    fn acf(id: u32, name: &str, flags: u32) -> String {
        format!(
            r#""AppState" {{ "appid" "{id}" "name" "{name}" "StateFlags" "{flags}" "installdir" "{name}" "LastPlayed" "5" }}"#
        )
    }

    fn fake_steam(name: &str) -> TempDir {
        let steam = TempDir::new(name);
        let second = steam.write("second/steamapps/appmanifest_20.acf", acf(20, "Second Drive", 6));
        let second = second.ancestors().nth(2).unwrap().to_string_lossy().replace('\\', "\\\\");
        steam.write(
            "steamapps/libraryfolders.vdf",
            format!(r#""libraryfolders" {{ "0" {{ "path" "/nowhere" }} "1" {{ "path" "{second}" }} }}"#),
        );
        steam.write("steamapps/appmanifest_10.acf", acf(10, "First", 4));
        steam.write("steamapps/appmanifest_11.acf", acf(11, "Downloading", 1026));
        steam.write("steamapps/appmanifest_12.acf", acf(12, "Proton 9.0", 4));
        steam.write("steamapps/appmanifest_228980.acf", acf(228_980, "Common Files", 4));
        steam.write("steamapps/appmanifest_13.acf", "\"AppState\" { \"appid\"");
        steam
    }

    #[test]
    fn finds_installed_games_in_every_library() {
        let steam = fake_steam("steam-libraries");
        let mut games = scan_install(&steam.0);
        games.sort_by(|a, b| a.id.cmp(&b.id));
        let ids: Vec<_> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["steam:10", "steam:20"]);
        assert_eq!(games[0].launch, LaunchTarget::Uri("steam://rungameid/10".into()));
        assert_eq!(games[0].last_played, Some(5));
        assert_eq!(games[0].playtime, None);
        assert!(games[1].install_dir.as_ref().unwrap().ends_with("second/steamapps/common/Second Drive"));
    }

    #[test]
    fn uses_the_most_recent_account() {
        let steam = fake_steam("steam-accounts");
        steam.write(
            "config/loginusers.vdf",
            format!(
                r#""users" {{ "{}" {{ "Timestamp" "100" }} "{}" {{ "timestamp" "200" }} "{}" {{ "Timestamp" "300" }} }}"#,
                FIRST_STEAM_ID + 1,
                FIRST_STEAM_ID + 2,
                FIRST_STEAM_ID + 3,
            ),
        );
        for (account, minutes) in [(1, 11), (2, 22)] {
            steam.write(
                &format!("userdata/{account}/config/localconfig.vdf"),
                format!(
                    r#""UserLocalConfigStore" {{ "Software" {{ "valve" {{ "Steam" {{ "apps" {{
                        "10" {{ "LastPlayed" "900" "Playtime" "{minutes}" }} }} }} }} }} }}"#
                ),
            );
        }
        let games = scan_install(&steam.0);
        let game = games.iter().find(|g| g.id == "steam:10").unwrap();
        assert_eq!((game.playtime, game.last_played), (Some(22), Some(900)));
    }

    #[test]
    fn finds_art_at_either_depth() {
        let steam = fake_steam("steam-art");
        let cache = "appcache/librarycache/10";
        let cover = steam.write(&format!("{cache}/aa/library_capsule.jpg"), "");
        let logo = steam.write(&format!("{cache}/logo.png"), "");
        steam.write(&format!("{cache}/bb/library_hero_blur.jpg"), "");
        let mut game = pc_game(String::new(), String::new(), Source::Steam, LaunchTarget::Uri(String::new()));
        add_store_art(&mut game, &steam.0.join(cache));
        assert_eq!((game.cover, game.hero, game.logo), (Some(cover), None, Some(logo)));
    }

    #[test]
    fn reads_shortcuts() {
        let steam = TempDir::new("steam-shortcuts");
        let mut file = b"\0shortcuts\0".to_vec();
        for (key, appid, name, hidden) in [("0", 0x8000_0001_u32, "Mine", 0), ("1", 0x8000_0002, "Secret", 1)] {
            file.extend([b"\0", key.as_bytes(), b"\0\x02appid\0", &appid.to_le_bytes()].concat());
            file.extend([b"\x01appname\0", name.as_bytes(), b"\0\x01StartDir\0\"/games/mine\"\0"].concat());
            file.extend([b"\x02IsHidden\0", &[hidden, 0, 0, 0][..], b"\x02LastPlayTime\0\x07\0\0\0\x08"].concat());
        }
        file.extend(b"\x08\x08");
        steam.write("config/shortcuts.vdf", file);
        let cover = steam.write("config/grid/2147483649p.png", "");

        let games = shortcuts(&steam.0);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "steam-shortcut:2147483649");
        assert_eq!(games[0].title, "Mine");
        assert_eq!(games[0].launch, LaunchTarget::Uri("steam://rungameid/9223372041183297536".into()));
        assert_eq!(games[0].install_dir, Some("/games/mine".into()));
        assert_eq!(games[0].last_played, Some(7));
        assert_eq!(games[0].cover, Some(cover));
    }

    #[test]
    fn tells_games_from_tools() {
        assert!(is_game(1, "Proton Pulse", None));
        assert!(!is_game(1, "Proton Experimental", None));
        assert!(!is_game(1, "Steam Linux Runtime 3.0 (sniper)", None));
        assert!(is_game(1, "Anything", Some("game")));
        assert!(!is_game(1, "Paint Program", Some("application")));
    }

    #[test]
    fn turns_owned_apps_into_games_to_install() {
        let steam = TempDir::new("steam-owned");
        let cover = steam.write("appcache/librarycache/30/aa/library_600x900.jpg", "");
        let app = |id, name: &str| App { id, name: name.into(), minutes: Some(5), last_played: None };
        let apps =
            [app(30, "Quail Quest"), app(31, "Quail Quest Soundtrack"), app(32, "Proton 9.0"), app(228_980, "C")];
        let games = owned_in(&BTreeSet::from([steam.0.clone()]), &apps.iter().collect::<Vec<_>>());
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].id.as_str(), games[0].steam_appid), ("steam:30", Some(30)));
        assert_eq!(games[0].launch, LaunchTarget::Uri("steam://install/30".into()));
        assert_eq!((games[0].playtime, &games[0].cover), (Some(5), &Some(cover)));
        assert_eq!(games[0].install_dir, None);
    }

    #[test]
    fn sees_updates_that_wait() {
        let app = |more: &str| {
            let vdf = vdf::parse(&format!(r#""AppState" {{ "buildid" "5" {more} }}"#)).unwrap();
            waiting(vdf.get("AppState").unwrap())
        };
        assert_eq!(app(r#""StateFlags" "4" "TargetBuildID" "5" "BytesToDownload" "9""#), None);
        assert_eq!(app(r#""StateFlags" "4" "TargetBuildID" "0""#), None);
        assert_eq!(app(r#""StateFlags" "6""#), Some(Update { bytes: None, begun: false }));
        assert_eq!(app(r#""StateFlags" "1030""#), Some(Update { bytes: None, begun: true }));
        let half = r#""StateFlags" "4" "TargetBuildID" "6" "BytesToDownload" "9" "BytesDownloaded" "4""#;
        assert_eq!(app(half), Some(Update { bytes: Some(5), begun: false }));
        assert_eq!(app(""), None);
        // A broken file and a game that is not there say nothing.
        let steam = fake_steam("steam-updates");
        let libraries = libraries(&steam.0);
        let waiting: Vec<_> = updates_in(&libraries, &[10, 13, 20, 99]).into_iter().map(|(appid, _)| appid).collect();
        assert_eq!(waiting, [20]);
    }

    #[test]
    fn finds_own_screenshots_newest_first() {
        let account = TempDir::new("steam-screenshots");
        for name in ["20260101120000_1.jpg", "20260301120000_1.jpg", "notes.txt", "thumbnails/20260301120000_1.jpg"] {
            account.write(&format!("760/remote/10/screenshots/{name}"), "");
        }
        let names: Vec<_> =
            screenshots_in(&account.0, 10).iter().map(|path| path.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["20260301120000_1.jpg", "20260101120000_1.jpg"]);
        assert!(screenshots_in(&account.0, 11).is_empty());
    }

    #[test]
    fn finds_the_windows_of_a_game() {
        let steam = TempDir::new("steam-prefix");
        steam.write("steamapps/compatdata/10/pfx/drive_c/a", "");
        let game = steam.0.join("steamapps/common/Cake");
        assert_eq!(windows_folder(&game, 10), Some(steam.0.join("steamapps/compatdata/10/pfx")));
        assert_eq!(windows_folder(&game, 11), None);
    }
}
