//! The start options of one game.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartOptions {
    /// Added after the game's own arguments.
    pub args: Vec<String>,
    /// Environment variables.
    pub env: BTreeMap<String, String>,
    /// For Windows programs on Linux: the folder of a Proton version, or a Wine program.
    pub runner: Option<PathBuf>,
    /// The folder with the Windows files of that Proton or Wine.
    pub prefix: Option<PathBuf>,
    pub gamemode: bool,
    pub gamescope: Option<Gamescope>,
    /// The overlay for this game. None follows the settings.
    pub overlay: Option<bool>,
    /// A second program to start with the game.
    pub beside: Option<PathBuf>,
    /// Emulator id, for a game that runs better in another one than usual for its console.
    pub emulator: Option<String>,
    /// Chosen by the user when the saves were not found.
    pub save_folder: Option<PathBuf>,
    /// Back up the saves before each start.
    pub backup: bool,
    /// Remind the user after this many minutes.
    pub remind: Option<u32>,
}

impl StartOptions {
    /// Such options are not saved.
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gamescope {
    /// The size the game sees, or 0 for the size of the screen.
    pub width: u32,
    pub height: u32,
    /// Most frames per second, or 0 for no limit.
    pub fps: u32,
}
