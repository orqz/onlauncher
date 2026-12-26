//! Finds installed games and starts them.
mod launch;
mod local;
mod roms;
mod stores;

use crate::model::*;
pub use launch::{launch, open_url};
pub use local::add_path;

pub enum Added {
    Game,
    Emulator(String),
    RomFolder,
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
