//! Reads and replaces the settings file without ever losing what was in it.
use super::Config;
use serde_json::{Map, Value};
use std::fs;
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

/// Whatever cannot be understood is left out, after keeping a copy of the file.
pub fn load(path: &Path) -> Config {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            // A file that cannot be read cannot be copied, but it can be moved out of the way.
            if error.kind() != ErrorKind::NotFound {
                let _ = fs::rename(path, spare(path, None));
            }
            return Config::default();
        }
    };
    if let Ok(config) = serde_json::from_slice(&bytes) {
        return config;
    }
    // Copying also keeps who may read the file.
    let _ = fs::copy(path, spare(path, Some(&bytes)));
    let fits = |value: &Value| serde_json::from_value::<Config>(value.clone()).is_ok();
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| valid_part(value, &fits))
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// Puts a finished file in the place of `path`, which holds the old or the new one at any time.
pub fn replace(path: &Path, finished: &Path) -> Result<()> {
    // Without this, a power cut could leave an empty file under the final name.
    fs::OpenOptions::new().write(true).open(finished)?.sync_all()?;
    fs::rename(finished, path)
}

/// A free name such as `config.broken-1.json`, or one that already holds the same bytes.
pub fn spare(path: &Path, bytes: Option<&[u8]>) -> PathBuf {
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

/// Leaves out only the values that do not fit, also inside a group of settings.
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
    use crate::emulators::host::TempDir;
    use crate::model::Shelf;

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
}
