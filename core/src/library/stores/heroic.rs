//! Epic, GOG, Amazon and hand-added games installed through the Heroic Games Launcher.
use super::{encode, env_dir, home, json_text, pc_game, read_json};
use crate::model::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn scan() -> Vec<Game> {
    config_dirs().iter().flat_map(|dir| scan_config(dir)).collect()
}

fn config_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![env_dir("APPDATA", home().join("AppData/Roaming")).join("heroic")]
    } else if cfg!(target_os = "macos") {
        vec![home().join("Library/Application Support/heroic")]
    } else {
        vec![
            env_dir("XDG_CONFIG_HOME", home().join(".config")).join("heroic"),
            home().join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
        ]
    }
}

fn scan_config(config: &Path) -> Vec<Game> {
    let mut games = epic(config);
    games.extend(gog(config));
    games.extend(amazon(config));
    games.extend(sideloaded(config));

    let played = read_json(&config.join("store/timestamp.json")).unwrap_or_default();
    for (app, game) in &mut games {
        let Some(times) = played.get(app.as_str()) else { continue };
        game.playtime = times.get("totalPlayed").and_then(Value::as_f64).map(|minutes| minutes as u32);
        game.last_played = json_text(times, "lastPlayed").and_then(unix_time);
    }
    games.into_iter().map(|(_, game)| game).collect()
}

/// Games in the user's Epic and GOG accounts, from the lists Heroic saved.
pub fn owned() -> Vec<Game> {
    let amazon = |dir: &PathBuf| {
        amazon_library(dir).into_iter().map(|(id, title)| game(&id, title, Source::Amazon, None).1).collect::<Vec<_>>()
    };
    config_dirs().iter().flat_map(|dir| [owned_in(dir), amazon(dir)].concat()).collect()
}

/// What Heroic installs next to GOG's games. It is listed like a game.
const REDISTRIBUTABLES: &str = "gog-redist";

/// Asked to start a game that is not installed, Heroic offers to install it.
fn owned_in(config: &Path) -> Vec<Game> {
    [("legendary_library", "library", Source::Epic), ("gog_library", "games", Source::Gog)]
        .into_iter()
        .flat_map(|(file, key, source)| {
            let library = read_json(&config.join(format!("store_cache/{file}.json"))).unwrap_or_default();
            let games = list(&library, key)
                .iter()
                .filter(|info| !info.get("install").is_some_and(is_dlc))
                .filter(|info| info.get("installable").and_then(Value::as_bool) != Some(false))
                .filter_map(|info| {
                    let title = json_text(info, "title")?.to_owned();
                    let app = json_text(info, "app_name").filter(|app| *app != REDISTRIBUTABLES)?;
                    Some(game(app, title, source, None).1)
                });
            games.collect::<Vec<_>>()
        })
        .collect()
}

/// Games paired with the name Heroic files them under.
type Named = Vec<(String, Game)>;

/// Heroic installs Epic games with Legendary, which keeps its own list.
fn epic(config: &Path) -> Named {
    let installed = read_json(&config.join("legendaryConfig/legendary/installed.json"));
    let Some(Value::Object(apps)) = installed else { return Vec::new() };
    apps.iter()
        .filter(|(_, info)| !is_dlc(info))
        .filter_map(|(app, info)| {
            let title = json_text(info, "title")?.to_owned();
            Some(game(app, title, Source::Epic, json_text(info, "install_path")))
        })
        .collect()
}

fn gog(config: &Path) -> Named {
    let library = read_json(&config.join("store_cache/gog_library.json")).unwrap_or_default();
    let titles: HashMap<&str, &str> = list(&library, "games")
        .iter()
        .filter_map(|game| Some((json_text(game, "app_name")?, json_text(game, "title")?)))
        .collect();
    let installed = read_json(&config.join("gog_store/installed.json")).unwrap_or_default();
    list(&installed, "installed")
        .iter()
        .filter(|info| !is_dlc(info))
        .filter_map(|info| {
            let app = json_text(info, "appName").filter(|app| *app != REDISTRIBUTABLES)?;
            let dir = json_text(info, "install_path");
            let title = match titles.get(app) {
                Some(title) => (*title).to_owned(),
                None => Path::new(dir?).file_name()?.to_string_lossy().into_owned(),
            };
            Some(game(app, title, Source::Gog, dir))
        })
        .collect()
}

/// Heroic installs Amazon's games with Nile, which keeps lists of what is owned and what is installed.
fn amazon(config: &Path) -> Named {
    let installed = read_json(&config.join("nile_config/nile/installed.json")).unwrap_or_default();
    let dirs: HashMap<&str, Option<&str>> = installed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|info| Some((json_text(info, "id")?, json_text(info, "path"))))
        .collect();
    let games = amazon_library(config).into_iter();
    games.filter_map(|(id, title)| Some(game(&id, title, Source::Amazon, *dirs.get(id.as_str())?))).collect()
}

/// Ids and titles of all games in the user's Amazon account.
fn amazon_library(config: &Path) -> Vec<(String, String)> {
    let library = read_json(&config.join("nile_config/nile/library.json")).unwrap_or_default();
    let products = library.as_array().into_iter().flatten().filter_map(|entry| entry.get("product"));
    products
        .filter_map(|product| Some((json_text(product, "id")?.to_owned(), json_text(product, "title")?.to_owned())))
        .collect()
}

fn sideloaded(config: &Path) -> Named {
    let library = read_json(&config.join("sideload_apps/library.json")).unwrap_or_default();
    list(&library, "games")
        .iter()
        .filter(|info| info.get("is_installed").and_then(Value::as_bool) == Some(true))
        .filter_map(|info| {
            let title = json_text(info, "title")?.to_owned();
            Some(game(json_text(info, "app_name")?, title, Source::Local, json_text(info, "folder_name")))
        })
        .collect()
}

fn list<'a>(file: &'a Value, key: &str) -> &'a [Value] {
    file.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn is_dlc(info: &Value) -> bool {
    info.get("is_dlc").and_then(Value::as_bool) == Some(true)
}

fn game(app: &str, title: String, source: Source, dir: Option<&str>) -> (String, Game) {
    // Epic, GOG and Amazon ids match those of the stores' own launchers, so a game
    // known to both is listed once.
    let (prefix, runner) = match source {
        Source::Epic => ("epic", "legendary"),
        Source::Gog => ("gog", "gog"),
        Source::Amazon => ("amazon", "nile"),
        _ => ("heroic", "sideload"),
    };
    let launch = LaunchTarget::Uri(format!("heroic://launch/{runner}/{}", encode(app)));
    let mut game = pc_game(format!("{prefix}:{app}"), title, source, launch);
    game.install_dir = dir.map(PathBuf::from);
    (app.to_owned(), game)
}

/// Unix seconds of a time such as `2026-01-31T18:30:00.000Z` or `2026-01-31T19:30:00+01:00`.
pub(super) fn unix_time(text: &str) -> Option<u64> {
    let (date, time) = text.split_once('T')?;
    let [year, month, day] = numbers(date, '-')?;
    let (time, zone) = time.split_at(time.find(['+', '-']).unwrap_or(time.len()));
    let [hour, minute, second] = numbers(time.split(['.', 'Z']).next()?, ':')?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Count years from March, so that a leap day is the last day of its year.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    const DAYS_TO_1970: u64 = 719_468;
    let there = (days - DAYS_TO_1970) * 86_400 + hour * 3_600 + minute * 60 + second;
    there.checked_add_signed(-ahead(zone).unwrap_or(0))
}

/// Seconds that a zone such as `+01:00` is ahead of UTC.
fn ahead(zone: &str) -> Option<i64> {
    let (hours, minutes) = zone.get(1..)?.split_once(':')?;
    let seconds = hours.parse::<u8>().ok()? as i64 * 3_600 + minutes.parse::<u8>().ok()? as i64 * 60;
    Some(if zone.starts_with('-') { -seconds } else { seconds })
}

fn numbers(text: &str, separator: char) -> Option<[u64; 3]> {
    let numbers: Option<Vec<u64>> = text.split(separator).map(|n| n.parse::<u32>().ok().map(u64::from)).collect();
    numbers?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn reads_amazon_games() {
        let config = TempDir::new("heroic-amazon");
        config.write(
            "nile_config/nile/installed.json",
            r#"[{"id":"a.1","path":"/games/quail","size":5}, {"id":"x"}, 3]"#,
        );
        config.write(
            "nile_config/nile/library.json",
            r#"[{"product":{"id":"a.1","title":"Quail Quest"}}, {"product":{"id":"a.2","title":"Zebra"}}, {"id":"b"}]"#,
        );
        let games = scan_config(&config.0);
        assert_eq!((games.len(), games[0].id.as_str(), games[0].source), (1, "amazon:a.1", Source::Amazon));
        assert_eq!(games[0].install_dir, Some("/games/quail".into()));
        assert_eq!(games[0].launch, LaunchTarget::Uri("heroic://launch/nile/a.1".into()));
        assert_eq!(amazon_library(&config.0).len(), 2);
    }

    #[test]
    fn reads_every_kind_of_game() {
        let config = TempDir::new("heroic");
        config.write(
            "legendaryConfig/legendary/installed.json",
            r#"{ "Quail": { "title": "Quail Quest", "install_path": "/games/Quail", "is_dlc": false },
                 "Hat": { "title": "Quail Hat", "install_path": "/games/Quail", "is_dlc": true } }"#,
        );
        config.write(
            "gog_store/installed.json",
            r#"{ "installed": [ { "appName": "77", "install_path": "/games/old" },
                                { "appName": "gog-redist", "install_path": "/games/redist" },
                                { "appName": "78", "install_path": "/games/Untitled One" } ] }"#,
        );
        config.write("store_cache/gog_library.json", r#"{ "games": [ { "app_name": "77", "title": "Old Quest" } ] }"#);
        config.write(
            "sideload_apps/library.json",
            r#"{ "games": [ { "app_name": "x y", "title": "Mine", "is_installed": true },
                            { "app_name": "z", "title": "Gone", "is_installed": false } ] }"#,
        );
        config.write(
            "store/timestamp.json",
            r#"{ "77": { "lastPlayed": "2024-02-29T12:00:01.500Z", "totalPlayed": 90 } }"#,
        );

        let games = scan_config(&config.0);
        let found: Vec<_> = games.iter().map(|g| (g.id.as_str(), g.title.as_str(), g.source)).collect();
        assert_eq!(
            found,
            [
                ("epic:Quail", "Quail Quest", Source::Epic),
                ("gog:77", "Old Quest", Source::Gog),
                ("gog:78", "Untitled One", Source::Gog),
                ("heroic:x y", "Mine", Source::Local),
            ]
        );
        assert_eq!(games[0].launch, LaunchTarget::Uri("heroic://launch/legendary/Quail".into()));
        assert_eq!(games[3].launch, LaunchTarget::Uri("heroic://launch/sideload/x%20y".into()));
        assert_eq!((games[1].playtime, games[1].last_played), (Some(90), Some(1_709_208_001)));
    }

    #[test]
    fn reads_what_the_user_owns() {
        let config = TempDir::new("heroic-owned");
        config.write(
            "store_cache/legendary_library.json",
            r#"{ "library": [
                { "app_name": "Quail", "title": "Quail Quest", "is_installed": false, "install": { "is_dlc": false } },
                { "app_name": "Hat", "title": "Quail Hat", "install": { "is_dlc": true } },
                { "app_name": "Web", "title": "Only Elsewhere", "installable": false },
                { "title": "Nameless" } ],
                "__timestamp.library": "yesterday" }"#,
        );
        config.write(
            "store_cache/gog_library.json",
            r#"{ "games": [ { "app_name": "77", "title": "Old Quest" }, { "app_name": "gog-redist", "title": "Helpers" } ] }"#,
        );
        let games = owned_in(&config.0);
        let found: Vec<_> = games.iter().map(|g| (g.id.as_str(), g.title.as_str(), g.source)).collect();
        assert_eq!(found, [("epic:Quail", "Quail Quest", Source::Epic), ("gog:77", "Old Quest", Source::Gog)]);
        assert_eq!(games[1].launch, LaunchTarget::Uri("heroic://launch/gog/77".into()));
    }

    #[test]
    fn missing_or_broken_files_give_nothing() {
        let config = TempDir::new("heroic-broken");
        config.write("store_cache/legendary_library.json", r#"{ "library": 5 }"#);
        config.write("store_cache/gog_library.json", "[");
        assert!(owned_in(&config.0).is_empty());
        assert!(scan_config(&config.0).is_empty());
        config.write("legendaryConfig/legendary/installed.json", "[1, 2]");
        config.write("gog_store/installed.json", r#"{ "installed": {} }"#);
        config.write("sideload_apps/library.json", "{");
        assert!(scan_config(&config.0).is_empty());
    }

    #[test]
    fn converts_times() {
        assert_eq!(unix_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_time("2000-03-01T00:00:00.000Z"), Some(951_868_800));
        for same in ["2000-03-01T00:00:00+00:00", "2000-03-01T02:00:00.5+02:00", "2000-02-29T19:00:00-05:00"] {
            assert_eq!(unix_time(same), Some(951_868_800), "{same}");
        }
        assert_eq!(unix_time("1970-01-01T00:00:00+02:00"), None);
        for bad in ["", "yesterday", "2024-13-01T00:00:00Z", "2024-01T00:00:00Z", "1969-12-31T00:00:00Z"] {
            assert_eq!(unix_time(bad), None, "{bad}");
        }
    }
}
