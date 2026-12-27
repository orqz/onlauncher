//! Backs up the saves of a game, and puts a backup back.
//!
//! A backup is a folder of its own that is never written to again. Putting one back starts with a backup of what is
//! there now, so no save is ever the only copy of something that gets replaced. Links are never followed.
//!
//! `saves/<game>/<time>/` in [`data_dir`] holds `about.json`, and one numbered copy for each place.
mod copy;
mod find;
mod known;

use crate::history::now;
use crate::meta::write_atomic;
use crate::model::*;
use crate::overlay::anticheat::{self, Verdict};
use crate::play;
use find::Finder;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Backups made without being asked for. Older ones make room for new ones.
const KEEP: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    /// The user asked for it.
    Asked,
    /// Made before a start.
    Start,
    /// Made before another backup was put back.
    Restore,
}

/// Where a game keeps its saves.
#[derive(Clone, Debug, PartialEq)]
pub struct Saves {
    /// Files and folders. Never empty.
    pub places: Vec<PathBuf>,
    /// Unix seconds.
    pub changed: Option<u64>,
}

impl Saves {
    /// The folder to show to the user.
    pub fn folder(&self) -> Option<&Path> {
        let first = self.places.first()?;
        if first.is_dir() { Some(first) } else { first.parent() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub folder: PathBuf,
    /// Unix seconds.
    pub at: u64,
    pub reason: Reason,
    pub files: usize,
    pub bytes: u64,
    /// Damage would be noticed. Not so in older ones.
    pub checked: bool,
}

/// `about.json` of a backup.
#[derive(Debug, Serialize, Deserialize)]
struct About {
    id: String,
    title: String,
    at: u64,
    reason: Reason,
    /// In the order of the numbered copies.
    places: Vec<PathBuf>,
    files: usize,
    bytes: u64,
    /// Sorted. Missing in older ones.
    #[serde(default)]
    sums: Option<copy::Sums>,
}

/// Looks for the saves. The error is a sentence for the user. Blocking, and may go online once a month.
pub fn find(game: &Game, config: &Config) -> Result<Saves, String> {
    look(&Finder::new(game, config, false)?)
}

fn look(finder: &Finder) -> Result<Saves, String> {
    let places = finder.places();
    if places.is_empty() {
        return Err("No saves were found. If the game has some, choose their folder.".into());
    }
    let changed = places.iter().filter_map(|place| copy::changed(place)).max();
    Ok(Saves { places, changed })
}

/// Whether a folder can be used as the save folder of a game. The error is a sentence for the user.
pub fn check_folder(folder: &Path) -> Result<PathBuf, String> {
    find::check_chosen(folder)
}

/// Newest first.
pub fn backups(game: &Game) -> Vec<Backup> {
    backups_in(&home_of(game))
}

/// Copies the saves of a game. None if nothing changed since the last backup. Blocking.
pub fn back_up(game: &Game, config: &Config, reason: Reason) -> Result<Option<Backup>, String> {
    let saves = look(&Finder::new(game, config, reason == Reason::Start)?)?;
    let _turn = turn();
    back_up_to(&home_of(game), game, &saves.places, reason, now())
}

/// Backs up before a start. The error is why that was not possible, and then the user decides. What is returned is only
/// for the user to know later. Blocking.
pub fn before_start(game: &Game, config: &Config) -> Result<Option<String>, String> {
    let places = Finder::new(game, config, true)?.places();
    if places.is_empty() {
        // Also so before a game is played for the first time.
        return Ok(Some("No saves were found. If the game has some, choose their folder.".into()));
    }
    let mut size = copy::Size::default();
    for place in &places {
        copy::measure(place, &mut size)?;
    }
    if size.files > 0 {
        back_up(game, config, Reason::Start)?;
    }
    Ok(None)
}

/// Puts a backup back, after backing up what is there now, which is returned. Blocking.
pub fn restore(game: &Game, config: &Config, backup: &Backup) -> Result<Option<Backup>, String> {
    match anticheat::check(game) {
        Verdict::Clear => {}
        Verdict::Protected(name) => {
            return Err(format!("onlauncher changes nothing in this game, because it uses {name}."));
        }
        Verdict::Unknown => {
            return Err(
                "onlauncher changes nothing in this game, because it could not be checked for anti-cheat.".into()
            );
        }
    }
    if play::seems_running(game) {
        return Err(format!("Close {} first.", game.title));
    }
    let finder = Finder::new(game, config, false)?;
    let _turn = turn();
    restore_from(&home_of(game), game, &finder, backup, now())
}

/// One at a time, so that two backups never share a folder.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn home_of(game: &Game) -> PathBuf {
    data_dir().join("saves").join(folder_name(&game.id))
}

/// A folder name for a game id. Readable, and different for every id.
pub(crate) fn folder_name(id: &str) -> String {
    let readable: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    // From the end, because ids of files start with the same folders.
    let start = readable.len().saturating_sub(40);
    format!("{}-{:016x}", readable[start..].trim_matches('-'), crate::meta::hash(id))
}

fn backups_in(home: &Path) -> Vec<Backup> {
    let entries = fs::read_dir(home).into_iter().flatten().flatten();
    let mut backups: Vec<_> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let about = about(&entry.path())?;
            let About { at, reason, files, bytes, sums, .. } = about;
            Some(Backup { folder: entry.path(), at, reason, files, bytes, checked: sums.is_some() })
        })
        .collect();
    backups.sort_by(|a, b| (b.at, &b.folder).cmp(&(a.at, &a.folder)));
    backups
}

/// None for unfinished ones, which do not have the name of a finished one yet.
fn about(folder: &Path) -> Option<About> {
    if folder.extension().is_some() {
        return None;
    }
    serde_json::from_slice(&fs::read(folder.join("about.json")).ok()?).ok()
}

fn back_up_to(home: &Path, game: &Game, places: &[PathBuf], reason: Reason, at: u64) -> Result<Option<Backup>, String> {
    let failed = |_| "The backup could not be written. Check the free space on your drive.".to_owned();
    let known = backups_in(home);
    if let Some(last) = known.first()
        && about(&last.folder).is_some_and(|about| about.places == places)
        && (0..).zip(places).all(|(number, place)| copy::is_same(place, &copy_of(&last.folder, number)))
    {
        return Ok(None);
    }
    fs::create_dir_all(home).map_err(failed)?;
    let mut name = at;
    while home.join(name.to_string()).exists() {
        name += 1;
    }
    let folder = home.join(name.to_string());
    let partial = folder.with_extension("partial");
    // Left behind by a crash. Only ever written here.
    let _ = fs::remove_dir_all(&partial);
    let made: Result<Backup, String> = (|| {
        fs::create_dir(&partial).map_err(failed)?;
        let (mut size, mut sums) = (copy::Size::default(), copy::Sums::new());
        for (number, place) in places.iter().enumerate() {
            copy::copy(place, &copy_of(&partial, number), number, &mut size, &mut sums)?;
        }
        sums.sort();
        if size.files == 0 {
            return Err("There are no saves yet.".into());
        }
        let about = About {
            id: game.id.clone(),
            title: game.title.clone(),
            at,
            reason,
            places: places.to_vec(),
            files: size.files,
            bytes: size.bytes,
            sums: Some(sums),
        };
        let text = serde_json::to_vec_pretty(&about).map_err(|_| "This save folder has an unreadable name.")?;
        write_atomic(&partial.join("about.json"), &text).map_err(failed)?;
        fs::rename(&partial, &folder).map_err(failed)?;
        Ok(Backup { folder: folder.clone(), at, reason, files: size.files, bytes: size.bytes, checked: true })
    })();
    if made.is_err() {
        let _ = fs::remove_dir_all(&partial);
    }
    let made = made?;
    if reason == Reason::Start {
        // Only what nobody asked for goes, and never the newest.
        let old = known.iter().filter(|backup| backup.reason == Reason::Start).skip(KEEP - 1);
        old.for_each(|backup| drop(fs::remove_dir_all(&backup.folder)));
    }
    Ok(Some(made))
}

fn copy_of(backup: &Path, number: usize) -> PathBuf {
    backup.join(number.to_string())
}

fn restore_from(home: &Path, game: &Game, finder: &Finder, backup: &Backup, at: u64) -> Result<Option<Backup>, String> {
    let broken = || "This backup is damaged, so nothing was changed.".to_owned();
    if backup.folder.parent() != Some(home) {
        return Err(broken());
    }
    let about = about(&backup.folder).filter(|about| about.id == game.id).ok_or_else(broken)?;
    // The list is a file like any other, so it does not decide alone where something is written.
    if !about.places.iter().all(|place| finder.allows(place)) {
        return Err("The game now keeps its saves somewhere else, so nothing was changed.".into());
    }
    let mut size = copy::Size::default();
    for number in 0..about.places.len() {
        copy::measure(&copy_of(&backup.folder, number), &mut size).map_err(|_| broken())?;
    }
    if (size.files, size.bytes) != (about.files, about.bytes) {
        return Err(broken());
    }
    if let Some(known) = &about.sums {
        let mut sums = copy::Sums::new();
        for number in 0..about.places.len() {
            copy::add_sums(&copy_of(&backup.folder, number), number, &mut sums).map_err(|_| broken())?;
        }
        sums.sort();
        if sums != *known {
            return Err(broken());
        }
    }

    // What is there now, and also what is about to be replaced.
    let mut current = finder.places();
    let more =
        about.places.iter().filter(|place| place.exists() && !current.iter().any(|known| place.starts_with(known)));
    let more: Vec<_> = more.cloned().collect();
    current.extend(more);
    for place in &current {
        if copy::has_links(place) {
            return Err("There are links in the save folder, so put this backup back by hand.".into());
        }
    }
    let mut now = copy::Size::default();
    for place in &current {
        copy::measure(place, &mut now)?;
    }
    let saved = if now.files == 0 { None } else { back_up_to(home, game, &current, Reason::Restore, at)? };

    for (number, place) in about.places.iter().enumerate() {
        copy::replace(&copy_of(&backup.folder, number), place, number, about.sums.as_ref())?;
    }
    Ok(saved)
}

#[cfg(test)]
mod tests;
