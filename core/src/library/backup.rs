//! Backups of what the user did with the library.
use crate::files;
use crate::history::{Date, now};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const LARGEST: u64 = 32 << 20;
const KEPT: usize = 10;
/// The first ones had no `sum`.
const VERSION: u32 = 2;
/// Stands in the file while its sum is taken.
const NO_SUM: &str = "0000000000000000";

/// Everything that is about games. Holds no keys, accounts or other settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    /// Required, so that other files are not taken for a backup.
    pub onlauncher: u32,
    /// Unix seconds.
    pub made: u64,
    /// Tells a damaged file from a good one, as both may be readable.
    #[serde(default)]
    pub sum: String,
    #[serde(default)]
    pub shelves: BTreeMap<String, Shelf>,
    #[serde(default)]
    pub finished: BTreeMap<String, u64>,
    #[serde(default)]
    pub opinions: BTreeMap<String, Opinion>,
    #[serde(default)]
    pub favourites: BTreeSet<String>,
    #[serde(default)]
    pub library: Library,
}

impl Backup {
    pub fn of(config: &Config) -> Self {
        Self {
            onlauncher: VERSION,
            made: now(),
            sum: NO_SUM.into(),
            shelves: config.shelves.clone(),
            finished: config.finished.clone(),
            opinions: config.opinions.clone(),
            favourites: config.favourites.clone(),
            library: config.library.clone(),
        }
    }

    /// The caller saves `config`.
    pub fn restore(self, config: &mut Config) {
        config.shelves = self.shelves;
        config.finished = self.finished;
        config.opinions = self.opinions;
        config.favourites = self.favourites;
        config.library = self.library;
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = read(path)?;
        let backup: Self =
            serde_json::from_slice(&bytes).map_err(|_| "This backup is damaged. Nothing was changed.".to_owned())?;
        if backup.onlauncher > VERSION {
            return Err("This backup comes from a newer onlauncher.".into());
        }
        if backup.onlauncher != 1 {
            let text = String::from_utf8_lossy(&bytes);
            let empty = text.replacen(&line(&backup.sum), &line(NO_SUM), 1);
            if backup.sum != sum(&empty) {
                return Err("This backup is damaged. Nothing was changed.".into());
            }
        }
        Ok(backup)
    }
}

pub(super) fn read(path: &Path) -> Result<Vec<u8>, String> {
    files::read(path, LARGEST).map_err(|error| match error.kind() {
        ErrorKind::FileTooLarge => "That file is too large.".into(),
        _ => "That file could not be read.".into(),
    })
}

fn sum(text: &str) -> String {
    format!("{:016x}", files::hash(text))
}

fn line(sum: &str) -> String {
    format!("\"sum\": \"{sum}\"")
}

fn dir() -> PathBuf {
    data_dir().join("backups")
}

/// Keeps the library as it is now, before a large change. Deletes the oldest backups, but not `needed`.
pub fn back_up(config: &Config, needed: Option<&Path>) -> Result<PathBuf, String> {
    back_up_and_tidy(&dir(), config, needed)
}

fn back_up_and_tidy(dir: &Path, config: &Config, needed: Option<&Path>) -> Result<PathBuf, String> {
    let path = back_up_in(dir, config)?;
    let spared = |old: &PathBuf| *old != path && Some(old.as_path()) != needed;
    for old in backups_in(dir).into_iter().skip(KEPT).filter(spared) {
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

/// The settings with all their copies, and every backup, as they are on the disk. None if one can't be read.
pub(super) fn all_texts(dir: &Path) -> Option<Vec<Vec<u8>>> {
    let list = |dir: &Path| match dir.read_dir() {
        Ok(files) => files.map(|file| Some(file.ok()?.path())).collect::<Option<Vec<_>>>(),
        Err(error) => (error.kind() == std::io::ErrorKind::NotFound).then(Vec::new),
    };
    let mut files = list(dir)?;
    files.retain(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("config.")));
    files.extend(list(&dir.join("backups"))?);
    files.iter().map(|path| fs::read(path).ok()).collect()
}

pub fn back_up_in(dir: &Path, config: &Config) -> Result<PathBuf, String> {
    let sorry = || "The backup could not be written.".to_owned();
    let backup = Backup::of(config);
    let empty = serde_json::to_string_pretty(&backup).map_err(|_| sorry())?;
    let sum = sum(&empty);
    let text = empty.replacen(&line(NO_SUM), &line(&sum), 1);
    let path = save(dir, "onlauncher library", "json", text.as_bytes())?;
    // Read again at once, or a bad copy would only be noticed when it is needed.
    if Backup::read(&path) != Ok(Backup { sum, ..backup }) {
        let _ = fs::remove_file(&path);
        return Err(sorry());
    }
    Ok(path)
}

/// Newest first.
pub fn backups() -> Vec<PathBuf> {
    backups_in(&dir())
}

fn backups_in(dir: &Path) -> Vec<PathBuf> {
    let files = dir.read_dir().into_iter().flatten().flatten().map(|file| file.path());
    let mut found: Vec<_> = files
        .filter(|path| path.extension().is_some_and(|ending| ending == "json"))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .collect();
    // Of two from the same moment, the later one has the higher number in its name.
    found.sort_by_key(|(time, path)| Reverse((*time, path.as_os_str().len(), path.clone())));
    found.into_iter().map(|(_, path)| path).collect()
}

pub(super) fn save(dir: &Path, name: &str, ending: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    let Date { year, month, day } = Date::today();
    let sorry = |_| "The file could not be written there.".to_owned();
    fs::create_dir_all(dir).map_err(sorry)?;
    for number in 1..1000 {
        let count = if number == 1 { String::new() } else { format!(" ({number})") };
        let path = dir.join(format!("{name} {year}-{month:02}-{day:02}{count}.{ending}"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let written = file.write_all(bytes).and_then(|()| file.sync_all());
                return written.map(|()| path.clone()).map_err(|error| {
                    // Half a file is useless.
                    let _ = fs::remove_file(&path);
                    sorry(error)
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(sorry(error)),
        }
    }
    Err("There are too many files of this name already.".into())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::testing::TempDir;

    pub(in crate::library) fn rated() -> Config {
        let mut config = Config { steam_api_key: Some(Secret::new("SECRET")), ..Config::default() };
        config.put_on("a", Shelf::Finished, 1_700_000_000);
        config.rate("a", Rating::from_halves(9));
        config.write_note("a", "Good, \"really\"\n=1+1");
        config.library.collect("Best", None);
        config
    }

    #[test]
    fn brings_everything_back() {
        let dir = TempDir::new("backup");
        let config = rated();
        let path = back_up_in(&dir.0, &config).unwrap();
        let second = back_up_in(&dir.0, &config).unwrap();
        assert!(path != second && backups_in(&dir.0).len() == 2);
        assert!(!fs::read_to_string(&path).unwrap().contains("SECRET"));
        let mut other = Config { country: Some("PT".into()), ..Config::default() };
        other.favourites.insert("z".into());
        Backup::read(&path).unwrap().restore(&mut other);
        assert_eq!(
            (&other.shelves, &other.opinions, &other.library),
            (&config.shelves, &config.opinions, &config.library)
        );
        assert!(other.favourites.is_empty() && other.country.is_some() && other.steam_api_key.is_none());
        for (name, text) in [("a.json", "{}"), ("b.json", "no"), ("c.json", r#"{"onlauncher":99,"made":1}"#)] {
            assert!(Backup::read(&dir.file(name, text.as_bytes())).is_err(), "{name}");
        }
        assert!(Backup::read(&dir.0).is_err());
    }

    #[test]
    fn the_newest_is_first_even_within_one_moment() {
        let dir = TempDir::new("backup-order");
        let mut made: Vec<_> = (0..11).map(|_| back_up_in(&dir.0, &rated()).unwrap()).collect();
        for path in &made {
            fs::File::options().write(true).open(path).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        }
        made.reverse();
        assert_eq!(backups_in(&dir.0), made);
    }

    #[test]
    fn the_backup_in_use_outlives_the_tidying() {
        let dir = TempDir::new("backup-needed");
        let made: Vec<_> = (0..KEPT as u64)
            .map(|at| {
                let path = back_up_in(&dir.0, &rated()).unwrap();
                let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000 + at);
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(time).unwrap();
                path
            })
            .collect();
        back_up_and_tidy(&dir.0, &rated(), Some(&made[0])).unwrap();
        assert!(made[0].is_file());
        back_up_and_tidy(&dir.0, &rated(), None).unwrap();
        assert!(!made[0].exists() && !made[1].exists() && made[2].exists());
        assert_eq!(backups_in(&dir.0).len(), KEPT);
    }

    #[test]
    fn all_damage_is_noticed() {
        let dir = TempDir::new("backup-damage");
        let path = back_up_in(&dir.0, &rated()).unwrap();
        let good = fs::read(&path).unwrap();
        for at in 0..good.len() {
            for bit in 0..8 {
                let mut bad = good.clone();
                bad[at] ^= 1 << bit;
                fs::write(&path, &bad).unwrap();
                assert!(Backup::read(&path).is_err(), "bit {bit} of byte {at}");
            }
        }
        fs::write(&path, &good[..good.len() / 2]).unwrap();
        assert!(Backup::read(&path).is_err());
        // From before backups had a sum.
        let old = dir.file("old.json", br#"{"onlauncher":1,"made":1,"favourites":["a"]}"#);
        assert!(Backup::read(&old).is_ok_and(|backup| backup.favourites.contains("a")));
    }
}
