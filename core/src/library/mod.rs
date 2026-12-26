//! Finds installed games and starts them.
mod launch;
mod local;
pub mod owned;
mod peek;
mod roms;
pub(crate) mod stores;

use crate::model::*;
pub use launch::{launch, open_url};
pub use local::{add_game, add_path, forget};
pub use peek::{Kind, Peek, peek};
use std::path::PathBuf;
pub(crate) use stores::mentions_anticheat;

/// What came of adding something the user picked.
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
    games.sort_by_cached_key(|g| (std::cmp::Reverse(g.last_played.unwrap_or(0)), g.title.to_lowercase()));
    games
}
