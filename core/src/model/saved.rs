//! Reads and writes the user's files without losing data.
//!
//! Next to `config.json` are `config.json.sum`, which tells damage from a change by hand, and `config.json.bak`, the
//! version before the last change, with a sum of its own.
use super::write_private;
use crate::files::hash;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};

/// Messages for a damaged file. Files without them are repaired without a message.
pub struct Words {
    /// The version before the last change is used.
    pub older: &'static str,
    /// The file is gone, but the version before the last change is there.
    pub missing: &'static str,
    /// Something could not be recovered.
    pub lost: &'static str,
    /// The file exists but can't be read, so it is left alone.
    pub closed: &'static str,
}

const REPAIRED: &str = "A damaged file was repaired. Nothing is lost.";

/// Files that could not be read. They are not written until the next start, as what is in memory is not what the user
/// has.
static CLOSED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
static NEWS: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
static TURN: Mutex<()> = Mutex::new(());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn tell(words: Option<&'static str>) {
    let Some(words) = words else { return };
    let mut news = lock(&NEWS);
    if !news.contains(&words) {
        news.push(words);
    }
}

/// A message about a damaged file that was not shown yet.
pub fn news() -> Option<&'static str> {
    let mut news = lock(&NEWS);
    (!news.is_empty()).then(|| news.remove(0))
}

pub fn is_closed(path: &Path) -> bool {
    lock(&CLOSED).contains(path)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// The version before the last change.
pub fn last_good(path: &Path) -> PathBuf {
    beside(path, ".bak")
}

/// Kept next to a file to tell whether it is still what was written.
#[derive(Clone, Debug, PartialEq)]
struct Sum {
    hash: u64,
    /// The positions of all set bits, combined with xor. One flipped bit changes it by exactly its own position.
    places: u64,
    length: u64,
    /// When the file was written. Damage does not change it, an editor does.
    time: u128,
}

impl Sum {
    fn of(bytes: &[u8], time: u128) -> Self {
        let mut places = 0;
        for (at, byte) in bytes.iter().enumerate() {
            for bit in (0..8).filter(|bit| byte >> bit & 1 == 1) {
                places ^= at as u64 * 8 + bit + 1;
            }
        }
        Self { hash: hash(bytes), places, length: bytes.len() as u64, time }
    }

    fn text(&self) -> String {
        let text = format!("{:016x} {:x} {} {}", self.hash, self.places, self.length, self.time);
        // The sum can be damaged too, and must not condemn a good file.
        format!("{text} {:016x}\n", hash(&text))
    }

    fn read(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(beside(path, ".sum")).ok()?;
        let mut parts = text.trim_end().split(' ');
        let sum = Self {
            hash: u64::from_str_radix(parts.next()?, 16).ok()?,
            places: u64::from_str_radix(parts.next()?, 16).ok()?,
            length: parts.next()?.parse().ok()?,
            time: parts.next()?.parse().ok()?,
        };
        (sum.text() == text).then_some(sum)
    }

    /// The original bytes, if a single bit is wrong.
    fn repair_bit(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let place = (self.places ^ Self::of(bytes, 0).places).checked_sub(1)?;
        let mut mended = bytes.to_vec();
        *mended.get_mut(usize::try_from(place / 8).ok()?)? ^= 1 << (place % 8);
        (self.length == bytes.len() as u64 && hash(&mended) == self.hash).then_some(mended)
    }
}

fn written_at(path: &Path) -> u128 {
    let time = fs::metadata(path).and_then(|about| about.modified()).ok();
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_nanos())
}

enum State {
    /// As written, changed by hand, or from before there were sums.
    Good,
    Mended(Vec<u8>),
    Damaged,
}

fn judge<T: DeserializeOwned>(path: &Path, bytes: &[u8]) -> State {
    let Some(sum) = Sum::read(path).filter(|sum| sum.hash != hash(bytes)) else { return State::Good };
    let touched = sum.time != written_at(path);
    match sum.repair_bit(bytes) {
        // The user may have changed a 2 to a 3, but not one name to another.
        Some(mended) if touched && fits::<T>(bytes) && same_names(bytes, &mended) => State::Good,
        Some(mended) => State::Mended(mended),
        None if touched => State::Good,
        None => State::Damaged,
    }
}

fn fits<T: DeserializeOwned>(bytes: &[u8]) -> bool {
    serde_json::from_slice::<T>(bytes).is_ok()
}

fn same_names(a: &[u8], b: &[u8]) -> bool {
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len() && a.iter().all(|(name, value)| b.get(name).is_some_and(|other| same(value, other)))
            }
            (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
            _ => true,
        }
    }
    let read = |bytes| serde_json::from_slice::<Value>(bytes).ok();
    read(a).zip(read(b)).is_some_and(|(a, b)| same(&a, &b))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let mut tries = 0;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) if tries == 3 => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
        tries += 1;
    }
}

/// Reads a file of the user. A damaged one is repaired or replaced by the version before it, after a copy was kept.
pub fn load<T: Default + DeserializeOwned>(path: &Path, words: Option<&Words>) -> T {
    let _turn = lock(&TURN);
    let bytes = match read(path) {
        Ok(Some(bytes)) => bytes,
        // onlauncher itself never removes the file and leaves the backup.
        Ok(None) => {
            let Some((value, bytes)) = backup(path) else { return T::default() };
            let _ = put(path, &bytes);
            tell(words.map(|words| words.missing));
            return value;
        }
        Err(_) => {
            lock(&CLOSED).insert(path.to_owned());
            tell(words.map(|words| words.closed));
            return backup(path).map(|(value, _)| value).unwrap_or_default();
        }
    };
    let state = judge::<T>(path, &bytes);
    let known = if let State::Mended(mended) = &state { mended } else { &bytes };
    if !matches!(state, State::Damaged)
        && let Ok(value) = serde_json::from_slice(known)
    {
        if let State::Mended(mended) = &state {
            let _ = put(path, mended);
            tell(words.map(|_| REPAIRED));
        }
        return value;
    }
    // Copying also keeps the permissions.
    let _ = fs::copy(path, spare(path, Some(&bytes)));
    let json = serde_json::from_slice::<Value>(known).ok();
    // One invalid value, from the user or a newer version, is no reason to go back.
    if (json.is_none() || matches!(state, State::Damaged))
        && let Some((value, bytes)) = backup(path)
    {
        let _ = put(path, &bytes);
        tell(words.map(|words| words.older));
        return value;
    }
    tell(words.map(|words| words.lost));
    let fits = |value: &Value| serde_json::from_value::<T>(value.clone()).is_ok();
    json.and_then(|value| valid_part(value, &fits))
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// The version before, if that one is good.
fn backup<T: DeserializeOwned>(path: &Path) -> Option<(T, Vec<u8>)> {
    let path = last_good(path);
    let bytes = fs::read(&path).ok()?;
    let bytes = match judge::<T>(&path, &bytes) {
        State::Good => bytes,
        State::Mended(mended) => mended,
        State::Damaged => return None,
    };
    Some((serde_json::from_slice(&bytes).ok()?, bytes))
}

/// Replaces a file of the user. The version before is kept as the backup, unless it is damaged or empty.
pub fn save<T: Default + Serialize + DeserializeOwned>(path: &Path, value: &T) -> Result<()> {
    let _turn = lock(&TURN);
    if is_closed(path) {
        return Err(Error::other("The file could not be read at the start."));
    }
    let bytes = serde_json::to_vec_pretty(value)?;
    if serde_json::to_vec_pretty(value)? != bytes {
        return Err(Error::other("The memory of this PC makes mistakes."));
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if let Ok(now) = fs::read(path)
        && matches!(judge::<T>(path, &now), State::Good)
        && let Ok(known) = serde_json::from_slice::<T>(&now)
    {
        if now == bytes && Sum::read(path).is_some() {
            return Ok(());
        }
        let empty = serde_json::to_vec_pretty(&known)? == serde_json::to_vec_pretty(&T::default())?;
        if now != bytes && !(empty && backup::<T>(path).is_some()) {
            keep(path, &now)?;
        }
    }
    put(path, &bytes)
}

/// Makes the current version the backup. The file itself stays in place all the time.
fn keep(path: &Path, bytes: &[u8]) -> Result<()> {
    let (good, new) = (last_good(path), beside(path, ".bak.tmp"));
    let _ = fs::remove_file(&new);
    if fs::hard_link(path, &new).is_err() {
        write_checked(&new, bytes)?;
    }
    #[cfg(unix)]
    fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let sum = Sum::of(bytes, written_at(&new));
    replace(&good, &new)?;
    note(&good, &sum)
}

fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let new = beside(path, ".tmp");
    write_checked(&new, bytes)?;
    let sum = Sum::of(bytes, written_at(&new));
    replace(path, &new)?;
    note(path, &sum)
}

fn note(path: &Path, sum: &Sum) -> Result<()> {
    let new = beside(path, ".sum.tmp");
    write_private(&new, sum.text().as_bytes())?;
    fs::rename(new, beside(path, ".sum"))
}

/// Reads the file back, as a mistake would not be noticed before the next start.
fn write_checked(path: &Path, bytes: &[u8]) -> Result<()> {
    for _ in 0..2 {
        write_private(path, bytes)?;
        if fs::read(path)? == bytes {
            return Ok(());
        }
    }
    let _ = fs::remove_file(path);
    Err(Error::other("The file was not written correctly."))
}

/// For files that are only needed for a while.
pub fn remove(path: &Path) {
    let _turn = lock(&TURN);
    if !is_closed(path) {
        for ending in [".bak", ".bak.sum", ".sum", ""] {
            let _ = fs::remove_file(beside(path, ending));
        }
    }
}

/// Moves a finished file to `path`, which has the old or the new content at any time.
fn replace(path: &Path, finished: &Path) -> Result<()> {
    // Without this, a power cut could leave an empty file under the final name.
    fs::OpenOptions::new().write(true).open(finished)?.sync_all()?;
    fs::rename(finished, path)
}

/// A free name such as `config.broken-1.json`, or one that already holds the same bytes.
fn spare(path: &Path, bytes: Option<&[u8]>) -> PathBuf {
    let mut number = 1;
    loop {
        let name = path.with_extension(format!("broken-{number}.json"));
        let same = bytes.is_some_and(|bytes| fs::read(&name).is_ok_and(|known| known == bytes));
        if same || !name.exists() {
            return name;
        }
        number += 1;
    }
}

/// Removes only the invalid values, also inside groups of settings.
fn valid_part(value: Value, fits: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if fits(&value) {
        return Some(value);
    }
    let Value::Object(fields) = value else {
        return None;
    };
    let mut kept = Map::new();
    for (key, value) in fields {
        let together = |value: &Value| {
            let mut all = kept.clone();
            all.insert(key.clone(), value.clone());
            Value::Object(all)
        };
        let part = valid_part(value, &|value: &Value| fits(&together(value)));
        if let Some(part) = part {
            kept.insert(key, part);
        }
    }
    let kept = Value::Object(kept);
    fits(&kept).then_some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Config, Secret, Shelf};
    use crate::testing::TempDir;

    fn load(path: &Path) -> Config {
        super::load(path, None)
    }

    #[test]
    fn keeps_everything_that_still_makes_sense() {
        let dir = TempDir::new("config-value");
        let text = br#"{ "shelves": { "a": "Playing", "b": "Someday" }, "rom_dirs": 7, "local_games": ["/g/cake"] }"#;
        let path = dir.file("config.json", text);
        for _ in 0..2 {
            let config = load(&path);
            assert_eq!(config.shelves, [("a".to_owned(), Shelf::Playing)].into());
            assert_eq!(config.local_games, [PathBuf::from("/g/cake")]);
            assert!(config.rom_dirs.is_empty());
        }
        assert_eq!(fs::read(dir.0.join("config.broken-1.json")).unwrap(), text);
        assert!(!dir.0.join("config.broken-2.json").exists());
    }

    #[test]
    fn every_broken_file_is_kept() {
        let dir = TempDir::new("config-broken");
        for (number, text) in [(1, "{ \"rom_dirs\": ["), (2, "")] {
            let path = dir.file("config.json", text.as_bytes());
            assert!(load(&path).rom_dirs.is_empty());
            let copy = dir.0.join(format!("config.broken-{number}.json"));
            assert_eq!(fs::read_to_string(copy).unwrap(), text);
        }
    }

    #[test]
    fn good_and_missing_files_leave_no_copies() {
        let dir = TempDir::new("config-good");
        assert!(load(&dir.0.join("config.json")).rom_dirs.is_empty());
        let path = dir.file("config.json", br#"{ "rom_dirs": ["/roms"] }"#);
        assert_eq!(load(&path).rom_dirs, [PathBuf::from("/roms")]);
        assert_eq!(dir.0.read_dir().unwrap().count(), 1);
    }

    #[test]
    fn replacing_leaves_only_the_new_file() {
        let dir = TempDir::new("config-replace");
        let path = dir.file("config.json", b"old");
        replace(&path, &dir.file("config.json.tmp", b"new")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(dir.0.read_dir().unwrap().count(), 1);
    }

    /// Settings that were saved twice, so there is a backup.
    fn saved(dir: &TempDir) -> (PathBuf, Config, Config) {
        let path = dir.0.join("config.json");
        let mut old = Config { steam_api_key: Some(Secret::new("ABC123")), ..Config::default() };
        old.shelves.insert("steam:1".into(), Shelf::Playing);
        old.favourites.insert("steam:2".into());
        save(&path, &old).unwrap();
        let mut new = old.clone();
        new.shelves.insert("steam:3".into(), Shelf::Finished);
        save(&path, &new).unwrap();
        (path, old, new)
    }

    fn same(a: &Config, b: &Config) -> bool {
        serde_json::to_value(a).unwrap() == serde_json::to_value(b).unwrap()
    }

    /// Changes a file like a bad disk does, without changing its time.
    fn damage(path: &Path, bytes: &[u8]) {
        let time = fs::metadata(path).unwrap().modified().unwrap();
        fs::write(path, bytes).unwrap();
        fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn no_flipped_bit_loses_anything() {
        let dir = TempDir::new("config-flips");
        let (path, _, new) = saved(&dir);
        let good = fs::read(&path).unwrap();
        for at in (0..good.len() * 8).step_by(3) {
            let mut bad = good.clone();
            bad[at / 8] ^= 1 << (at % 8);
            damage(&path, &bad);
            assert!(same(&load(&path), &new), "bit {at}");
            assert_eq!(fs::read(&path).unwrap(), good, "bit {at}");
            // The same with a new time, where only a changed value may pass for a change by hand.
            fs::write(&path, &bad).unwrap();
            let config = load(&path);
            assert!(config.shelves.keys().eq(new.shelves.keys()) && config.favourites.len() == 1, "bit {at}");
            put(&path, &good).unwrap();
        }
        put(&path, &good).unwrap();
        let sum = fs::read(beside(&path, ".sum")).unwrap();
        for at in 0..sum.len() * 8 {
            let mut bad = sum.clone();
            bad[at / 8] ^= 1 << (at % 8);
            fs::write(beside(&path, ".sum"), &bad).unwrap();
            assert!(same(&load(&path), &new), "bit {at} of the sum");
        }
    }

    #[test]
    fn larger_damage_goes_back_one_change() {
        let dir = TempDir::new("config-damage");
        let (path, old, _) = saved(&dir);
        let good = fs::read(&path).unwrap();
        let parses = String::from_utf8(good.clone()).unwrap().replace("shelves", "sholvas").into_bytes();
        for bad in [&good[..good.len() / 2], b"", &vec![0; good.len()], &parses] {
            put(&path, &good).unwrap();
            damage(&path, bad);
            let config = load(&path);
            assert!(same(&config, &old));
            // The next save writes the current settings and keeps a good backup.
            save(&path, &config).unwrap();
            assert!(same(&load(&path), &old) && backup::<Config>(&path).is_some_and(|(config, _)| same(&config, &old)));
        }
    }

    #[test]
    fn a_missing_file_goes_back_one_change() {
        let dir = TempDir::new("config-missing");
        let (path, old, _) = saved(&dir);
        fs::remove_file(&path).unwrap();
        assert!(same(&load(&path), &old) && path.is_file());
        // Without a file or a good backup, the settings are the usual ones.
        fs::remove_file(&path).unwrap();
        fs::write(last_good(&path), "no").unwrap();
        assert!(same(&load(&path), &Config::default()) && !path.exists());
        save(&path, &old).unwrap();
        remove(&path);
        assert!(same(&load(&path), &Config::default()));
    }

    #[test]
    fn an_unfinished_save_is_never_read() {
        const LAST: usize = 60;
        let dir = TempDir::new("config-race");
        let path = dir.0.join("config.json");
        let named = |name: usize| Config { country: Some(name.to_string()), ..Config::default() };
        let read = || load(&path).country.and_then(|name| name.parse::<usize>().ok()).expect("never without settings");
        save(&path, &named(0)).unwrap();
        save(&path, &named(1)).unwrap();
        for vanishes in [false, true] {
            std::thread::scope(|scope| {
                let writer = scope.spawn(|| (2..=LAST).for_each(|name| save(&path, &named(name)).unwrap()));
                let mut before = 0;
                while !writer.is_finished() {
                    if vanishes {
                        // Another program may delete the file. Then the backup is used.
                        let _ = fs::remove_file(&path);
                    }
                    let now = read();
                    assert!(now <= LAST && (vanishes || now >= before), "{now} after {before}");
                    before = now;
                }
            });
            save(&path, &named(LAST)).unwrap();
            assert_eq!(read(), LAST);
            assert!(!dir.0.join("config.broken-1.json").exists());
        }
    }

    #[test]
    fn a_good_backup_is_never_replaced_by_a_bad_one() {
        let dir = TempDir::new("config-backup");
        let (path, old, new) = saved(&dir);
        let kept = || backup::<Config>(&path).unwrap().0;
        assert!(same(&kept(), &old));
        save(&path, &new).unwrap();
        assert!(same(&kept(), &old), "nothing changed, so nothing moves");
        // Damaged while onlauncher runs.
        damage(&path, b"{ half");
        save(&path, &new).unwrap();
        assert!(same(&kept(), &old) && same(&load(&path), &new));
        // Empty settings replace the file, but not the backup.
        save(&path, &Config::default()).unwrap();
        assert!(same(&kept(), &new));
        save(&path, &old).unwrap();
        assert!(same(&kept(), &new));
        #[cfg(unix)]
        for ending in ["", ".bak", ".sum", ".bak.sum"] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(beside(&path, ending)).unwrap().permissions().mode() & 0o777, 0o600, "{ending}");
        }
        // With both gone there is no backup, but the copies stay.
        fs::write(&path, "no").unwrap();
        fs::write(last_good(&path), "no").unwrap();
        assert!(same(&load(&path), &Config::default()));
        assert!(dir.0.join("config.broken-1.json").exists());
    }

    #[test]
    fn changes_by_hand_and_older_files_count() {
        let dir = TempDir::new("config-hand");
        let (path, ..) = saved(&dir);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("Finished", "Backlog")).unwrap();
        assert_eq!(load(&path).shelves["steam:3"], Shelf::Backlog);
        // One changed digit is also one changed bit.
        let mut config = load(&path);
        config.finished.insert("a".into(), 1002);
        save(&path, &config).unwrap();
        fs::write(&path, fs::read_to_string(&path).unwrap().replace("1002", "1003")).unwrap();
        assert_eq!(load(&path).finished["a"], 1003);
        for name in [".sum", ".bak", ".bak.sum"] {
            fs::remove_file(beside(&path, name)).unwrap();
        }
        let mut config = load(&path);
        assert_eq!(config.finished["a"], 1003);
        config.finished.clear();
        save(&path, &config).unwrap();
        assert_eq!(backup::<Config>(&path).unwrap().0.finished["a"], 1003);
    }

    #[test]
    fn what_cannot_be_read_is_left_alone() {
        let dir = TempDir::new("config-closed");
        let path = dir.0.join("config.json");
        // Reading a folder as a file always fails.
        fs::create_dir(&path).unwrap();
        dir.file("config.json.bak", br#"{ "country": "PT" }"#);
        let words = Words { older: "older", missing: "missing", lost: "lost", closed: "closed for this test" };
        let config: Config = super::load(&path, Some(&words));
        assert_eq!(config.country.as_deref(), Some("PT"));
        assert!(lock(&NEWS).contains(&"closed for this test"));
        assert!(save(&path, &config).is_err());
        fs::remove_dir(&path).unwrap();
        // The file comes back, but what is in memory is not its content.
        dir.file("config.json", br#"{ "country": "NL" }"#);
        assert!(save(&path, &config).is_err() && is_closed(&path));
        remove(&path);
        assert_eq!(fs::read(&path).unwrap(), br#"{ "country": "NL" }"#);
    }
}
