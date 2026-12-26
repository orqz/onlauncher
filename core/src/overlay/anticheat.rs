//! Spots games with anti-cheat, so the overlay never loads into one.
//!
//! No single source knows them all, so three have to agree that there is none:
//! the names in the game's folder, Steam's own data, and a list kept by players.
use crate::library::mentions_anticheat;
use crate::meta;
use crate::model::*;
use serde_json::Value;
use std::collections::VecDeque;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Clear,
    Protected(String),
    /// Not everything could be looked at, which counts as protected.
    Unknown,
}

/// Parts of file and folder names, in lowercase, that anti-cheats are installed under.
const TRACES: &[(&str, &str)] = &[
    ("easyanticheat", "Easy Anti-Cheat"),
    ("easy_anti_cheat", "Easy Anti-Cheat"),
    ("start_protected_game", "Easy Anti-Cheat"),
    ("battleye", "BattlEye"),
    ("beclient", "BattlEye"),
    ("beservice", "BattlEye"),
    ("eaanticheat", "EA anti-cheat"),
    ("gameguard", "GameGuard"),
    ("gamemon.des", "GameGuard"),
    ("nprotect", "GameGuard"),
    ("xigncode", "XIGNCODE3"),
    ("punkbuster", "PunkBuster"),
    ("pbsvc", "PunkBuster"),
    ("pnkbstr", "PunkBuster"),
    ("equ8", "EQU8"),
    ("hackshield", "HackShield"),
    ("hshield", "HackShield"),
    ("mhyprot", "HoYoverse anti-cheat"),
    ("hoyokprotect", "HoYoverse anti-cheat"),
    ("randgrid.sys", "Ricochet"),
    ("neacsafe", "NetEase anti-cheat"),
    ("neacclient", "NetEase anti-cheat"),
    ("vgk.sys", "Vanguard"),
    ("faceit", "FACEIT"),
    ("anticheat", "anti-cheat"),
    ("anti-cheat", "anti-cheat"),
    ("anti_cheat", "anti-cheat"),
];

/// Far more files than anti-cheats hide behind, but few enough to look through in a moment.
const LIMIT: usize = 100_000;

pub fn check(game: &Game) -> Verdict {
    match game.source {
        Source::Roblox => return Verdict::Protected("Hyperion".into()),
        // Its games keep theirs out of sight.
        Source::BattleNet => return Verdict::Unknown,
        _ => {}
    }
    let folder = match &game.launch {
        // Emulated games never had one that still runs.
        LaunchTarget::Rom { .. } => return Verdict::Clear,
        LaunchTarget::Exe { path, .. } => game.install_dir.as_deref().or(path.parent()),
        LaunchTarget::Uri(_) => game.install_dir.as_deref(),
    };
    let found = folder.map_or(Verdict::Unknown, |folder| search(folder, LIMIT));
    if found != Verdict::Clear {
        return found;
    }
    match game.steam_appid.map(mentions_anticheat) {
        Some(Some(true)) => return Verdict::Protected("anti-cheat".into()),
        Some(None) => return Verdict::Unknown,
        _ => {}
    }
    meta::anticheat_list().map_or(Verdict::Unknown, |list| look_up(game, &list))
}

/// Finds the game by its Steam number, or by its title when it comes from elsewhere.
fn look_up(game: &Game, list: &Value) -> Verdict {
    let appid = game.steam_appid.map(|id| id.to_string());
    let title = meta::match_key(game.original_title());
    let entry = list.as_array().into_iter().flatten().find(|entry| {
        let listed = entry["storeIds"]["steam"].as_str();
        appid.is_some() && listed == appid.as_deref()
            || entry["name"].as_str().is_some_and(|name| meta::match_key(name) == title)
    });
    match entry {
        Some(entry) => Verdict::Protected(entry["anticheats"][0].as_str().unwrap_or("anti-cheat").into()),
        None => Verdict::Clear,
    }
}

/// Looks at names only, nearest folders first.
pub(super) fn search(folder: &Path, limit: usize) -> Verdict {
    let mut folders = VecDeque::from([folder.to_owned()]);
    let mut seen = 0;
    while let Some(folder) = folders.pop_front() {
        let Ok(entries) = folder.read_dir() else { return Verdict::Unknown };
        for entry in entries {
            let Ok(entry) = entry else { return Verdict::Unknown };
            seen += 1;
            if seen > limit {
                return Verdict::Unknown;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if let Some((_, anticheat)) = TRACES.iter().find(|(trace, _)| name.contains(trace)) {
                return Verdict::Protected((*anticheat).into());
            }
            // Links are not followed: they can lead anywhere, even in circles.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push_back(entry.path());
            }
        }
    }
    Verdict::Clear
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;

    #[test]
    fn finds_traces_deep_in_the_game() {
        let dir = TempDir::new("anticheat");
        dir.file("Game/Binaries/Win64/game.exe", b"");
        assert_eq!(search(&dir.0, 100), Verdict::Clear);
        dir.file("Game/Binaries/Win64/EasyAntiCheat/settings.json", b"");
        assert_eq!(search(&dir.0, 100), Verdict::Protected("Easy Anti-Cheat".into()));
    }

    #[test]
    fn what_cannot_be_checked_is_not_clear() {
        let dir = TempDir::new("anticheat-unknown");
        for name in ["a", "b", "c"] {
            dir.file(name, b"");
        }
        assert_eq!(search(&dir.0, 2), Verdict::Unknown);
        assert_eq!(search(&dir.0.join("gone"), 2), Verdict::Unknown);
    }

    #[test]
    fn looks_games_up_by_number_or_title() {
        let list = serde_json::json!([
            { "name": "Brawl Hall", "anticheats": ["Easy Anti-Cheat"], "storeIds": { "steam": "10" } }
        ]);
        let game = |title: &str, steam_appid| Game {
            id: String::new(),
            title: title.into(),
            source: Source::Local,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let found = Verdict::Protected("Easy Anti-Cheat".into());
        assert_eq!(look_up(&game("Renamed", Some(10)), &list), found);
        assert_eq!(look_up(&game("brawl hall", None), &list), found);
        assert_eq!(look_up(&game("Cake", Some(11)), &list), Verdict::Clear);
        assert_eq!(look_up(&game("Cake", None), &list), Verdict::Clear);
    }
}
