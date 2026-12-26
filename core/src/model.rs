//! Types shared by the scanners, the metadata client and the interface.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

mod saved;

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
    /// Game ids.
    pub favourites: std::collections::BTreeSet<String>,
    /// Things fade in place of travelling.
    pub reduce_motion: bool,
    /// The user's own free Twitch application, which IGDB asks for.
    pub twitch_client_id: Option<String>,
    pub twitch_client_secret: Option<Secret>,
    /// The user's own free Steam Web API key, for the friends list.
    pub steam_api_key: Option<Secret>,
    /// The user's Steam id, profile address or custom profile name.
    pub steam_profile: Option<String>,
    /// Friend account to the account it was linked to by hand, e.g.
    /// `steam:123`. See [`crate::friends::link`].
    pub friend_links: std::collections::BTreeMap<String, String>,
    /// Discord application to show the current game through. Nothing is shown without it.
    pub discord_app_id: Option<String>,
    pub overlay: Overlay,
    /// Two-letter country for prices, e.g. "PT". None follows the system.
    pub country: Option<String>,
    pub sound: Sound,
}

/// Text that must not end up in a log.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// What a service said about the keys in the settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    Works,
    /// Has to be corrected; one sentence without the key.
    Refused(String),
    /// Could not be found out right now; one sentence.
    Unsure(String),
}

/// The numbers shown on top of a running game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub on: bool,
    pub corner: Corner,
    /// A short table instead of a single line. Corners on the right always get the table.
    pub detailed: bool,
    /// Height of the text in pixels. A game that is already running keeps the old size.
    pub size: u32,
    pub fps: bool,
    /// Next to the frame rate, so not without it.
    pub frame_time: bool,
    /// The frame rate that all but the slowest 1% of frames reach.
    pub low: bool,
    pub cpu: bool,
    pub gpu: bool,
    pub ram: bool,
    pub video_memory: bool,
    pub clock: bool,
    /// How long this game has been running.
    pub session: bool,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            on: false,
            corner: Corner::default(),
            detailed: false,
            size: 24,
            fps: true,
            frame_time: true,
            low: true,
            cpu: true,
            gpu: true,
            ram: true,
            video_memory: true,
            clock: true,
            session: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Interface sounds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub on: bool,
    /// From 0 to 1.
    pub volume: f32,
}

impl Default for Sound {
    fn default() -> Self {
        Self { on: true, volume: 0.7 }
    }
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
    /// Three-letter code, e.g. "EUR".
    pub currency: String,
    /// What shoppers in the United States pay, shown to someone elsewhere.
    /// The interface must say so.
    pub us_only: bool,
    pub savings_percent: u32,
    pub metacritic: Option<u32>,
    /// Percentage of positive Steam reviews.
    pub steam_positive: Option<u32>,
    pub steam_appid: Option<u32>,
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
        saved::load(&data_dir().join("config.json"))
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir())?;
        let tmp = data_dir().join("config.json.tmp");
        write_private(&tmp, &serde_json::to_vec_pretty(self)?)?;
        saved::replace(&data_dir().join("config.json"), &tmp)
    }
}

/// The settings hold keys, so other users of the PC must not read them.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    // Permissions are only applied to new files.
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_saved_but_not_printed() {
        let config = Config { steam_api_key: Some(Secret::new("ABC123")), ..Config::default() };
        assert!(!format!("{config:?}").contains("ABC123"));
        let saved = serde_json::to_string(&config).unwrap();
        let loaded: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.steam_api_key, config.steam_api_key);
        assert!(serde_json::from_str::<Config>("{}").unwrap().steam_api_key.is_none());
    }
}
