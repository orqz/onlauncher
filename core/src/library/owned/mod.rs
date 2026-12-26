//! Games the user owns but has not installed, kept apart from the installed ones.
//!
//! Steam is asked at most once a day, with the user's own key. Everything else
//! comes from files other launchers leave on this computer, which are only read.
use super::launch::open_store;
use super::stores::{self, SteamApp};
use crate::meta::{cache_dir, match_key, write_atomic};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

mod steam;

/// Seconds between questions to Steam.
const PAUSE: u64 = 24 * 60 * 60;
/// Seconds until the next try after a failure. Doubles with every failure in a row.
const FIRST_RETRY: u64 = 15 * 60;

/// What to show when Steam is not set up yet.
pub const OWNED_SETUP: &str =
    "Add your own free Steam Web API key and your Steam profile to see the games you own but have not installed.";

/// A game to install rather than to play.
#[derive(Clone, Debug)]
pub struct OwnedGame {
    /// Has no `install_dir`, and its `launch` leads to the store's install dialog.
    pub game: Game,
}

#[derive(Clone, Debug, Default)]
pub struct Owned {
    /// By title.
    pub games: Vec<OwnedGame>,
    /// One sentence to show when Steam's part is missing or needs the user's attention.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    /// Worth another try later.
    Passing(String),
    /// Stays until the user changes something.
    Lasting(String),
}

/// Whether the key and the profile for Steam are set.
pub fn steam_ready(config: &Config) -> bool {
    account(config).is_some()
}

/// The list as it was last time, without going online. `installed` is what
/// [`scan`](super::scan) found.
pub fn saved(config: &Config, installed: &[Game]) -> Owned {
    let saved = Saved::load(&file());
    if saved.profile.as_deref() != account(config).map(|(_, profile)| profile) {
        return Owned::default();
    }
    saved.shown(installed)
}

/// Reads the launchers' files again and asks Steam if that is due, or in any
/// case with `now`, meant for when the user asks for it or changed the settings.
/// Blocking; call from a background thread.
pub fn refresh(config: &Config, installed: &[Game], now: bool) -> Owned {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner());

    let mut saved = Saved::load(&file());
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    saved.ask_steam(account(config), time, now, steam::fetch);
    saved.games = stores::owned(&saved.steam);
    saved.store(&file());
    saved.shown(installed)
}

/// Opens the store's own dialog or page to install the game. Nothing is
/// installed until the user confirms there.
pub fn install(owned: &OwnedGame) -> Result<(), String> {
    match &owned.game.launch {
        LaunchTarget::Uri(uri) => open_store(uri, &owned.game.title),
        _ => Err(format!("{} cannot be installed from here.", owned.game.title)),
    }
}

fn account(config: &Config) -> Option<(&Secret, &str)> {
    let key = config.steam_api_key.as_ref().filter(|key| !key.reveal().trim().is_empty())?;
    let profile = config.steam_profile.as_deref().map(str::trim).filter(|profile| !profile.is_empty())?;
    Some((key, profile))
}

fn file() -> PathBuf {
    cache_dir().join("owned.json")
}

/// Holds no key.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The profile `steam` belongs to.
    profile: Option<String>,
    steam: Vec<SteamApp>,
    /// From every store, installed or not.
    games: Vec<Game>,
    /// Unix seconds.
    asked: u64,
    next: u64,
    failures: u32,
    problem: Option<String>,
}

impl Saved {
    fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn store(&self, path: &Path) {
        // Without the file the list is only slower to appear next time.
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = write_atomic(path, &bytes);
        }
    }

    fn ask_steam(
        &mut self,
        account: Option<(&Secret, &str)>,
        time: u64,
        now: bool,
        fetch: impl FnOnce(&Secret, &str) -> Result<Vec<SteamApp>, Trouble>,
    ) {
        let profile = account.map(|(_, profile)| profile);
        if self.profile.as_deref() != profile {
            *self = Self { profile: profile.map(str::to_owned), ..Self::default() };
        }
        let Some((key, profile)) = account else { return };
        // A clock that was set back must not put this off for years.
        let due = time >= self.next || time < self.asked;
        if !due && !now {
            return;
        }
        self.asked = time;
        match fetch(key, profile) {
            Ok(apps) => {
                self.steam = apps;
                self.failures = 0;
                self.problem = None;
                self.next = time + PAUSE;
            }
            Err(Trouble::Passing(problem)) => {
                self.next = time + retry_after(self.failures);
                self.failures = self.failures.saturating_add(1);
                // The old list does well enough for a while.
                self.problem = self.steam.is_empty().then_some(problem);
            }
            Err(Trouble::Lasting(problem)) => {
                self.next = time + PAUSE;
                self.problem = Some(problem);
            }
        }
    }

    fn shown(self, installed: &[Game]) -> Owned {
        Owned { games: not_installed(self.games, installed), problem: self.problem }
    }
}

fn retry_after(failures: u32) -> u64 {
    FIRST_RETRY.saturating_mul(2u64.saturating_pow(failures)).min(PAUSE)
}

fn not_installed(mut games: Vec<Game>, installed: &[Game]) -> Vec<OwnedGame> {
    let ids: HashSet<&str> = installed.iter().map(|game| game.id.as_str()).collect();
    let mut sources: HashMap<String, HashSet<Source>> = HashMap::new();
    for game in installed.iter().filter(|game| game.source != Source::Emulated) {
        sources.entry(match_key(&game.title)).or_default().insert(game.source);
    }
    games.retain(|game| {
        // One store can sell two games with the same title, but tells them apart by
        // id. The same title from another store is a second copy.
        let title = match_key(&game.title);
        let copy = !title.is_empty()
            && sources.get(&title).is_some_and(|sources| sources.iter().any(|&source| source != game.source));
        !copy && !ids.contains(game.id.as_str())
    });
    games.sort_by_cached_key(|game| (game.title.to_lowercase(), game.id.clone()));
    games.into_iter().map(|game| OwnedGame { game }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, title: &str, source: Source) -> Game {
        Game {
            id: id.into(),
            title: title.into(),
            source,
            platform: "PC".into(),
            launch: LaunchTarget::Uri("steam://install/1".into()),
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

    fn apps() -> Vec<SteamApp> {
        vec![SteamApp { id: 30, name: "Quail Quest".into(), ..Default::default() }]
    }

    fn passing() -> Result<Vec<SteamApp>, Trouble> {
        Err(Trouble::Passing("Later.".into()))
    }

    #[test]
    fn leaves_out_installed_games() {
        let owned = vec![
            game("steam:3", "Zebra", Source::Steam),
            game("steam:1", "Installed", Source::Steam),
            game("steam:2", "Same Name", Source::Steam),
            game("epic:a", "Quail Quest™", Source::Epic),
            game("gog:7", "apple", Source::Gog),
            game("gog:8", "Old Console Game", Source::Gog),
        ];
        let installed = [
            game("steam:1", "Installed", Source::Steam),
            game("steam:9", "Same Name", Source::Steam),
            game("steam:10", "Quail Quest", Source::Steam),
            game("rom:x", "Old Console Game", Source::Emulated),
        ];
        let left: Vec<_> = not_installed(owned, &installed).into_iter().map(|owned| owned.game.id).collect();
        assert_eq!(left, ["gog:7", "gog:8", "steam:2", "steam:3"]);
    }

    #[test]
    fn asks_steam_once_a_day() {
        let key = Secret::new("KEY");
        let account = Some((&key, "someone"));
        let mut saved = Saved::default();
        saved.ask_steam(account, 1_000, false, |key, profile| {
            assert_eq!((key.reveal(), profile), ("KEY", "someone"));
            Ok(apps())
        });
        assert_eq!(saved.steam, apps());
        saved.ask_steam(account, 1_000 + PAUSE - 1, false, |_, _| panic!("too early"));
        let mut asked = 0;
        for (time, now) in [(1_000 + PAUSE, false), (1_000 + PAUSE, true), (5, false)] {
            saved.ask_steam(account, time, now, |_, _| {
                asked += 1;
                Ok(apps())
            });
        }
        assert_eq!(asked, 3);
    }

    #[test]
    fn failures_keep_the_list_and_back_off() {
        let key = Secret::new("KEY");
        let account = Some((&key, "someone"));
        let mut saved = Saved::default();
        saved.ask_steam(account, 0, false, |_, _| passing());
        assert_eq!((saved.next, saved.problem.as_deref()), (FIRST_RETRY, Some("Later.")));
        saved.ask_steam(account, saved.next, false, |_, _| Ok(apps()));
        let time = saved.next;
        saved.ask_steam(account, time, false, |_, _| passing());
        assert_eq!((saved.next, &saved.problem), (time + FIRST_RETRY, &None));
        saved.ask_steam(account, saved.next, false, |_, _| passing());
        assert_eq!(saved.next, time + FIRST_RETRY * 3);
        assert_eq!(saved.steam, apps());
        assert_eq!(retry_after(u32::MAX), PAUSE);

        let time = saved.next;
        saved.ask_steam(account, time, false, |_, _| Err(Trouble::Lasting("Wrong key.".into())));
        assert_eq!((saved.next, saved.problem.as_deref()), (time + PAUSE, Some("Wrong key.")));
        assert_eq!(saved.steam, apps());
    }

    #[test]
    fn another_account_starts_over() {
        let key = Secret::new("KEY");
        let mut saved = Saved::default();
        saved.ask_steam(Some((&key, "someone")), 0, false, |_, _| Ok(apps()));
        saved.ask_steam(Some((&key, "other")), 1, false, |_, _| passing());
        assert!(saved.steam.is_empty());
        saved.steam = apps();
        saved.ask_steam(None, 2, true, |_, _| panic!("nobody to ask about"));
        assert!(saved.steam.is_empty());
        assert_eq!(saved.profile, None);
    }

    #[test]
    fn needs_both_key_and_profile() {
        let config = |key: &str, profile: &str| Config {
            steam_api_key: Some(Secret::new(key)),
            steam_profile: Some(profile.into()),
            ..Config::default()
        };
        assert!(steam_ready(&config("KEY", "someone")));
        assert!(!steam_ready(&config(" ", "someone")));
        assert!(!steam_ready(&config("KEY", "")));
        assert!(!steam_ready(&Config::default()));
    }

    #[test]
    fn the_saved_list_survives_and_holds_no_key() {
        let dir = std::env::temp_dir().join(format!("onlauncher-owned-{}", std::process::id()));
        let path = dir.join("owned.json");
        let key = Secret::new("VERYSECRET");
        let mut saved = Saved { games: vec![game("steam:30", "Quail Quest", Source::Steam)], ..Saved::default() };
        saved.profile = Some("someone".into());
        saved.ask_steam(Some((&key, "someone")), 7, false, |_, _| Ok(apps()));
        saved.store(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        let loaded = Saved::load(&path);
        std::fs::write(&path, "{ half a fi").unwrap();
        let broken = Saved::load(&path);
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(!text.contains("VERYSECRET"));
        assert_eq!((loaded.steam, loaded.next), (apps(), 7 + PAUSE));
        assert_eq!(loaded.games.len(), 1);
        assert!(broken.games.is_empty());
    }
}
