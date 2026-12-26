//! Steam games, and the shortcuts to other programs added to Steam.
use super::registry::{self, Hive};
use super::vdf::{self, Value};
use super::{appinfo, env_dir, home, pc_game};
use crate::model::*;
use std::collections::{HashMap, HashSet};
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

struct Manifest {
    appid: u32,
    name: String,
    install_dir: PathBuf,
    last_played: Option<u64>,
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
        .filter(|m| is_game(m, kinds.get(&m.appid).map(String::as_str)))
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
    })
}

/// Steam writes 0 for "never".
fn timestamp(value: &Value, key: &str) -> Option<u64> {
    value.number(key)?.try_into().ok().filter(|&time| time > 0)
}

fn is_game(app: &Manifest, kind: Option<&str>) -> bool {
    const REDISTRIBUTABLES: u32 = 228_980;
    if app.appid == REDISTRIBUTABLES {
        return false;
    }
    match kind {
        Some(kind) => matches!(kind, "game" | "demo" | "beta" | "mod"),
        None => !is_tool_name(&app.name),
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
        let app = |name: &str| Manifest { appid: 1, name: name.into(), install_dir: PathBuf::new(), last_played: None };
        assert!(is_game(&app("Proton Pulse"), None));
        assert!(!is_game(&app("Proton Experimental"), None));
        assert!(!is_game(&app("Steam Linux Runtime 3.0 (sniper)"), None));
        assert!(is_game(&app("Anything"), Some("game")));
        assert!(!is_game(&app("Paint Program"), Some("application")));
    }
}
