//! Everything onlauncher knows about games, with no UI code.
pub mod achievements;
pub mod autostart;
pub mod capture;
pub mod desk;
pub mod emulators;
mod files;
pub mod friends;
pub mod history;
pub mod letters;
pub mod library;
pub mod meta;
pub mod model;
pub mod overlay;
pub mod pad;
pub mod play;
pub mod report;
pub mod saves;
mod steam_web;
pub mod typing;

pub use model::*;

#[cfg(test)]
mod old_files;
#[cfg(test)]
mod testing;
