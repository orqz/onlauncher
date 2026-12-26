//! Types shared by the scanners, the metadata client and the interface.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Ubisoft,
    Lutris,
    /// Any executable the user added by hand.
    Local,
    /// A ROM or disc image played through an emulator.
    Emulated,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Epic => "Epic",
            Source::Gog => "GOG",
            Source::Ubisoft => "Ubisoft",
            Source::Lutris => "Lutris",
            Source::Local => "On this PC",
            Source::Emulated => "Emulated",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shelf {
    #[default]
    None,
    Backlog,
    Playing,
    Finished,
}

/// How a game is started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LaunchTarget {
    /// A store address such as `steam://rungameid/10`, opened by the system.
    Uri(String),
    Exe {
        path: PathBuf,
        args: Vec<String>,
    },
    Rom {
        path: PathBuf,
        system: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    /// Stable across scans, e.g. `steam:359550`.
    pub id: String,
    pub title: String,
    pub source: Source,
    /// "PC", or the console name for emulated games.
    pub platform: String,
    pub launch: LaunchTarget,
    pub install_dir: Option<PathBuf>,
    pub steam_appid: Option<u32>,
    /// Portrait art, wide background and logo, when found on disk.
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    /// Minutes played, when the store keeps count.
    pub playtime: Option<u32>,
    /// Unix seconds.
    pub last_played: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Requirement {
    /// Short and plain, e.g. "PCSX2 emulator" or "PlayStation 2 BIOS".
    pub name: String,
    /// None when it cannot be checked automatically.
    pub ready: Option<bool>,
    /// One sentence on what to do about it.
    pub hint: String,
}

/// Saved as `config.json` in [`data_dir`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub rom_dirs: Vec<PathBuf>,
    /// Executables the user added by hand.
    pub local_games: Vec<PathBuf>,
    /// Emulator id to executable path, overriding detection.
    pub emulators: std::collections::BTreeMap<String, PathBuf>,
    /// ROM path to system id, for ambiguous extensions such as `.iso`.
    pub rom_systems: std::collections::BTreeMap<String, String>,
    /// Game id to shelf.
    pub shelves: std::collections::BTreeMap<String, Shelf>,
    /// The user's own free Twitch application, which IGDB asks for.
    pub twitch_client_id: Option<String>,
    pub twitch_client_secret: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub description: String,
    pub developer: String,
    pub release_date: String,
    pub genres: Vec<String>,
    pub controller: Option<String>,
    pub metacritic: Option<u32>,
    /// Percentage of positive Steam reviews and how many there are.
    pub steam_positive: Option<u32>,
    pub steam_reviews: Option<u32>,
    /// Page with the trailer, to open in a browser.
    pub trailer_url: Option<String>,
    /// Downloaded images.
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub screenshots: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Deal {
    pub title: String,
    pub store: String,
    pub price: f32,
    pub normal_price: f32,
    pub savings_percent: u32,
    pub metacritic: Option<u32>,
    pub url: String,
    pub image: Option<PathBuf>,
}

/// `~/.onlauncher`, the same place on every system.
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    PathBuf::from(home.unwrap_or_default()).join(".onlauncher")
}

impl Config {
    pub fn load() -> Self {
        std::fs::read(data_dir().join("config.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir())?;
        let tmp = data_dir().join("config.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, data_dir().join("config.json"))
    }
}
