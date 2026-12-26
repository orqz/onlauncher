//! Games installed through other launchers.
mod appinfo;
mod epic;
mod gog;
mod heroic;
#[cfg(target_os = "linux")]
mod lutris;
mod registry;
mod steam;
mod ubisoft;
mod vdf;

use crate::model::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A launcher that is missing or has unreadable files simply adds nothing.
pub fn scan() -> Vec<Game> {
    let mut games = steam::scan();
    games.extend(epic::scan());
    games.extend(gog::scan());
    games.extend(heroic::scan());
    #[cfg(target_os = "linux")]
    games.extend(lutris::scan());
    games.extend(ubisoft::scan());
    drop_ubisoft_copies(&mut games);
    games
}

/// Ubisoft Connect also registers its games bought on Steam or Epic. Keep the
/// entry of the store that installed them.
fn drop_ubisoft_copies(games: &mut Vec<Game>) {
    let owned: HashSet<String> = games
        .iter()
        .filter(|g| g.source != Source::Ubisoft)
        .filter_map(|g| g.install_dir.as_deref().map(folder_key))
        .collect();
    games.retain(|g| {
        g.source != Source::Ubisoft || !g.install_dir.as_deref().is_some_and(|dir| owned.contains(&folder_key(dir)))
    });
}

/// Windows launchers disagree on slashes and capitals for the same folder.
fn folder_key(dir: &Path) -> String {
    dir.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn pc_game(id: String, title: String, source: Source, launch: LaunchTarget) -> Game {
    Game {
        id,
        title,
        source,
        platform: "PC".into(),
        launch,
        install_dir: None,
        steam_appid: None,
        cover: None,
        hero: None,
        logo: None,
        playtime: None,
        last_played: None,
    }
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// A folder named by an environment variable, or `fallback` when it is not set.
fn env_dir(name: &str, fallback: impl Into<PathBuf>) -> PathBuf {
    std::env::var_os(name).filter(|dir| !dir.is_empty()).map_or_else(|| fallback.into(), PathBuf::from)
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// The text under `key`, unless it is missing or empty.
fn json_text<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|text| !text.is_empty())
}

/// Percent-encodes one part of a launch address.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is removed again when the test ends.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("onlauncher-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub fn write(&self, path: &str, content: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn installed(source: Source, dir: &str) -> Game {
        let mut game = pc_game(format!("{source:?}:{dir}"), "Game".into(), source, LaunchTarget::Uri(String::new()));
        game.install_dir = Some(dir.into());
        game
    }

    #[test]
    fn ubisoft_entry_yields_to_the_store_that_installed_it() {
        let mut games = vec![
            installed(Source::Steam, r"D:\Steam\steamapps\common\Siege"),
            installed(Source::Ubisoft, "d:/steam/steamapps/common/Siege/"),
            installed(Source::Ubisoft, "D:/Ubisoft/Rayman/"),
        ];
        drop_ubisoft_copies(&mut games);
        assert_eq!(games.len(), 2);
        assert_eq!(games[1].install_dir, Some("D:/Ubisoft/Rayman/".into()));
    }

    #[test]
    fn encodes_address_parts() {
        assert_eq!(encode("Quail-1.0"), "Quail-1.0");
        assert_eq!(encode("a:b/c d&é"), "a%3Ab%2Fc%20d%26%C3%A9");
    }
}
