//! Types shared by the scanners, the metadata client and the interface.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

mod comfort;
mod library;
mod opinion;
pub(crate) mod saved;
mod start;

pub use comfort::{Clock, Comfort, Language, Start, is_night};
pub use library::{Ask, Collection, Company, Library, Mood, OwnArt, Rule, Sort, SpareTime};
pub use opinion::{Opinion, Rating};
pub use start::{Gamescope, StartOptions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Ubisoft,
    Lutris,
    Itch,
    Amazon,
    BattleNet,
    /// An instance of Prism Launcher.
    Minecraft,
    Roblox,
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
            Source::Itch => "itch.io",
            Source::Amazon => "Amazon Games",
            Source::BattleNet => "Battle.net",
            Source::Minecraft => "Minecraft",
            Source::Roblox => "Roblox",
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// The title before the user gave it a name of their own, which `title` then is.
    #[serde(default)]
    pub original: Option<String>,
}

impl Game {
    /// A game for the PC of which nothing else is known yet.
    pub fn new(id: impl Into<String>, title: impl Into<String>, source: Source, launch: LaunchTarget) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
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

    /// What the game is really called. For looking it up, and for telling others about it.
    pub fn original_title(&self) -> &str {
        self.original.as_deref().unwrap_or(&self.title)
    }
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
    /// Game id to when it was put on Finished, in Unix seconds. Kept by [`Config::put_on`].
    pub finished: std::collections::BTreeMap<String, u64>,
    /// Game id to the user's own rating and note.
    pub opinions: std::collections::BTreeMap<String, Opinion>,
    /// Game id to how it is started. Change it with [`Config::set_start`].
    pub starts: std::collections::BTreeMap<String, StartOptions>,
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
    /// Another Discord application than the one onlauncher has, for trying things out.
    pub discord_app_id: Option<String>,
    pub discord: Discord,
    pub overlay: Overlay,
    /// Two-letter country for prices, e.g. "PT". None follows the system.
    pub country: Option<String>,
    /// The user's own free IsThereAnyDeal key, for prices of many stores in the own currency.
    pub itad_key: Option<Secret>,
    /// The user's own free GG.deals key, for the best price on key sites.
    pub gg_deals_key: Option<Secret>,
    /// Leaves out the sites where people resell keys.
    pub hide_key_sites: bool,
    pub sound: Sound,
    pub library: Library,
    pub comfort: Comfort,
}

/// What friends may see on the user's Discord profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Discord {
    pub on: bool,
    /// Games from a store.
    pub stores: Showing,
    /// Games for a console.
    pub emulated: Showing,
    /// Own programs, games for adults, and games that are set to [`Showing::Nothing`].
    pub private: Private,
    /// Also while no game runs.
    pub browsing: bool,
    /// Game id to what is shown of that game, whatever its kind.
    pub games: std::collections::BTreeMap<String, Showing>,
}

impl Default for Discord {
    fn default() -> Self {
        Self {
            on: true,
            stores: Showing::default(),
            emulated: Showing::default(),
            private: Private::default(),
            browsing: false,
            games: Default::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Showing {
    /// Title, picture, where it is from and a link to its store page.
    #[default]
    Everything,
    Title,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Private {
    #[default]
    Nothing,
    /// "Playing a game", without saying which.
    Neutral,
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
    pub tone: Tone,
}

/// How high the interface sounds are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tone {
    Deep,
    #[default]
    Usual,
    Bright,
}

impl Tone {
    pub const ALL: [Tone; 3] = [Tone::Usual, Tone::Deep, Tone::Bright];

    pub fn pitch(self) -> f32 {
        match self {
            Tone::Deep => 0.75,
            Tone::Usual => 1.0,
            Tone::Bright => 1.335,
        }
    }
}

impl Default for Sound {
    fn default() -> Self {
        Self { on: true, volume: 0.7, tone: Tone::Usual }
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
    /// The trailer itself, for `meta::trailer`.
    pub trailer: Option<String>,
    /// Downloaded images.
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub screenshots: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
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
    /// When the sale is over, in Unix seconds, if the store says so.
    pub ends: Option<u64>,
    /// When the store was asked for this price, in Unix seconds.
    pub seen: Option<u64>,
    /// About what a foreign price is in the user's own currency. Has to be shown as such.
    pub about: Option<crate::meta::deals::Money>,
    /// None when only the price is known.
    pub facts: Option<StoreFacts>,
}

/// What a store tells about a game besides its price.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreFacts {
    pub kind: Kind,
    /// How many people reviewed it.
    pub reviews: u32,
    /// Made for a controller from start to end.
    pub controller: bool,
    /// Has a Linux version of its own.
    pub linux: bool,
    pub deck: Deck,
    /// Made of sexual content. Only shown to someone who looks for it.
    pub adult: bool,
    /// Several people can play on one screen.
    pub couch: bool,
    /// Unix seconds.
    pub released: Option<u64>,
    /// Steam's numbers for the words players describe it with, most fitting first.
    pub tags: Vec<u32>,
    /// The series, as the store names it.
    pub series: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Game,
    Dlc,
    /// Soundtracks, videos, programs and hardware.
    Other,
}

/// Valve's own test of a game on the Steam Deck.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Deck {
    #[default]
    Unknown,
    Unsupported,
    Playable,
    Verified,
}

/// `~/.onlauncher`, the same place on every system. Tests get a folder of their own instead, so they can never
/// change what the user has.
pub fn data_dir() -> PathBuf {
    if cfg!(any(test, feature = "throwaway-home")) {
        return std::env::temp_dir().join(format!("onlauncher-test-{}", std::process::id())).join(".onlauncher");
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    PathBuf::from(home.unwrap_or_default()).join(".onlauncher")
}

const SETTINGS: saved::Words = saved::Words {
    older: "Your settings were damaged. They are back as they were before the last change.",
    missing: "Your settings were missing. They are back as they were before the last change.",
    lost: "Some of your settings were damaged and are gone. The damaged file is kept.",
    closed: "Your settings can't be read right now. Nothing you change is saved.",
};

/// A sentence about a damaged file, once for each.
pub fn damage() -> Option<&'static str> {
    saved::news()
}

impl Config {
    /// How a game is started, which is the usual way unless the user chose something.
    pub fn start(&self, id: &str) -> StartOptions {
        self.starts.get(id).cloned().unwrap_or_default()
    }

    pub fn set_start(&mut self, id: &str, options: StartOptions) {
        if options.is_usual() {
            self.starts.remove(id);
        } else {
            self.starts.insert(id.into(), options);
        }
    }

    pub fn load() -> Self {
        saved::load(&Self::file(), Some(&SETTINGS))
    }

    pub fn save(&self) -> std::io::Result<()> {
        saved::save(&Self::file(), self)
    }

    /// Says why nothing is saved, if the settings could not be read.
    pub fn closed() -> Option<&'static str> {
        saved::is_closed(&Self::file()).then_some(SETTINGS.closed)
    }

    fn file() -> PathBuf {
        data_dir().join("config.json")
    }
}

/// The settings hold keys, so other users of the PC must not read them.
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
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
