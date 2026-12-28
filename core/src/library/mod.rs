//! Finds installed games and starts them.
mod appimage;
pub mod arrange;
pub mod backup;
pub mod care;
pub mod copies;
pub mod disk;
mod exe;
pub mod facts;
mod inside;
pub(crate) mod launch;
mod local;
mod options;
pub mod own_art;
pub(crate) mod own_look;
mod own_shots;
pub mod owned;
mod peek;
mod pick;
pub mod places;
mod roms;
pub mod search;
mod shortcut;
pub(crate) mod stores;
pub mod suggest;
pub mod table;

use crate::model::*;
pub use launch::{Refused, launch, open_folder, open_steam_options, open_url};
pub use local::{add_game, add_path, forget};
pub use options::{
    Abilities, Cannot, Runner, Way, abilities, join_args, join_env, own_prefix, runners, split_args, split_env,
    steam_line, way,
};
pub use own_look::icon;
pub use own_shots::{OwnShot, own_shots};
pub use peek::{Kind, Peek, peek};
pub use pick::pick;
pub use shortcut::{PLAY, add_shortcut, has_shortcut, remove_shortcut};
use std::path::PathBuf;
pub use stores::{Update, screenshots, updates};
pub(crate) use stores::{installed_extras, mentions_anticheat, windows_folder};

/// The result of adding something the user picked.
pub enum Added {
    Game,
    Emulator(String),
    RomFolder,
    /// Nothing was added yet: this program could be a game or an emulator.
    GameOrEmulator(PathBuf),
    /// Nothing was added yet: several consoles use files like this one.
    WhichConsole(PathBuf),
}

/// Every game found on this computer, most recently played first, then by title.
pub fn scan(config: &Config) -> Vec<Game> {
    let mut games = stores::scan();
    games.extend(local::scan(config));
    games.extend(roms::scan(config));
    let mut seen = std::collections::HashSet::new();
    games.retain(|g| seen.insert(g.id.clone()));
    crate::meta::pictures::add_saved(&mut games, config);
    games.sort_by_cached_key(|g| (std::cmp::Reverse(g.last_played.unwrap_or(0)), g.title.to_lowercase()));
    games
}

/// When games that are not in the list yet came to this computer, in Unix seconds. The first time that is when their
/// folder was made, afterwards it is `now`. Blocking. The caller keeps the answer in [`Library::added`].
pub fn newly_added(games: &[Game], library: &Library, now: u64) -> std::collections::BTreeMap<String, u64> {
    let first = library.added.is_empty();
    let made = |game: &Game| {
        let about = disk::place(game)?.metadata().ok()?;
        let time = about.created().or_else(|_| about.modified()).ok()?;
        Some(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs().min(now))
    };
    let new = games.iter().filter(|game| !library.added.contains_key(&game.id));
    // Without a date it counts as old.
    new.map(|game| (game.id.clone(), if first { made(game).unwrap_or(0) } else { now })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::game;

    #[test]
    fn notices_new_games() {
        let dir = crate::testing::TempDir::new("added");
        let there = Game { source: Source::Epic, install_dir: Some(dir.0.clone()), ..game("a") };
        let now = crate::history::now();
        let mut library = Library::default();
        library.added = newly_added(&[there.clone(), game("b")], &library, now);
        assert!(library.added["a"] + 600 > now && library.added["b"] == 0);
        assert_eq!(newly_added(&[there, game("c")], &library, now + 5), [("c".to_owned(), now + 5)].into());
    }
}
