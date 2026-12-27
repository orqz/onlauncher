//! Games installed through other launchers.
mod amazon;
mod appinfo;
mod battlenet;
#[cfg(target_os = "linux")]
mod desktop;
mod epic;
mod galaxy;
mod gog;
mod heroic;
mod itch;
#[cfg(target_os = "linux")]
mod lutris;
mod prism;
pub(crate) mod registry;
mod steam;
mod ubisoft;
mod vdf;

pub(super) use gog::working_dir as gog_dir;
pub use steam::{
    App as SteamApp, Update, facts as steam_facts, installed_extras, mentions_anticheat, proton_folders, screenshots,
    sizes as steam_sizes, updates, windows_folder,
};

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
    games.extend(itch::scan());
    games.extend(amazon::scan());
    games.extend(battlenet::scan());
    games.extend(prism::scan());
    #[cfg(target_os = "linux")]
    games.extend(desktop::scan());
    drop_ubisoft_copies(&mut games);
    games
}

/// Every game the user owns, installed or not. `steam` is what Steam says about
/// the account; the rest is what other launchers keep in their own files.
///
/// The Epic, Ubisoft and EA launchers are missing here, as they keep no
/// documented list of what the user owns.
pub fn owned(steam: &[SteamApp]) -> Vec<Game> {
    #[cfg(target_os = "linux")]
    let (in_lutris, from_lutris) = lutris::owned();
    #[cfg(not(target_os = "linux"))]
    let (in_lutris, from_lutris) = (Vec::<SteamApp>::new(), Vec::<Game>::new());

    let mut games = steam::owned(steam.iter().chain(&in_lutris));
    games.extend(heroic::owned().into_iter().chain(galaxy::owned()).chain(from_lutris).filter(|g| !is_extra(&g.title)));
    let mut seen = HashSet::new();
    games.retain(|game| seen.insert(game.id.clone()));
    games
}

/// Things stores sell next to games, told by name where a store does not say.
fn is_extra(title: &str) -> bool {
    const ENDINGS: &[&str] =
        &["soundtrack", " ost", "original score", "artbook", "art book", "dedicated server", " sdk"];
    let title = title.trim().to_lowercase();
    ENDINGS.iter().any(|ending| title.ends_with(ending))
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
    let dir = dir.to_string_lossy().replace('\\', "/").to_lowercase();
    // Resolved Windows paths start with `\\?\`, and those on a network with `\\?\UNC\`.
    let dir = match dir.strip_prefix("//?/unc/") {
        Some(rest) => format!("//{rest}"),
        None => dir.strip_prefix("//?/").unwrap_or(&dir).to_owned(),
    };
    dir.trim_end_matches('/').to_owned()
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
        original: None,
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
    fn tells_extras_by_name() {
        for extra in ["Quail Quest Soundtrack", "Quail Quest OST", "Quail Dedicated Server", "Quail SDK "] {
            assert!(is_extra(extra), "{extra}");
        }
        for game in ["Quail Quest", "Frost", "Soundtrack Hero"] {
            assert!(!is_extra(game), "{game}");
        }
    }

    #[test]
    fn resolved_windows_folders_are_the_same_folders() {
        let same = |a: &str, b: &str| folder_key(Path::new(a)) == folder_key(Path::new(b));
        assert!(same(r"\\?\D:\Steam\steamapps\common\Siege", "d:/steam/steamapps/common/Siege/"));
        assert!(same(r"\\?\UNC\nas\games\Siege", r"\\nas\games\Siege"));
        assert!(!same(r"\\?\D:\Siege", r"\\?\E:\Siege"));
    }

    #[test]
    fn encodes_address_parts() {
        assert_eq!(encode("Quail-1.0"), "Quail-1.0");
        assert_eq!(encode("a:b/c d&é"), "a%3Ab%2Fc%20d%26%C3%A9");
    }
}
