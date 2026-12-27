//! Files written by earlier versions still open, with everything in them.
use crate::history::History;
use crate::library::backup::Backup;
use crate::meta::deals::{self, Wishes};
use crate::model::{Config, saved};
use crate::testing::TempDir;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// `testdata` holds made-up files as onlauncher wrote them on 27 December 2026. They are never written again.
fn copies(name: &str) -> TempDir {
    let dir = TempDir::new(name);
    let old = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata");
    for file in old.read_dir().unwrap().map(|file| file.unwrap().path()) {
        std::fs::copy(&file, dir.0.join(file.file_name().unwrap())).unwrap();
    }
    dir
}

/// Opens the file and gives it back as it would be saved now, with what is in the file itself.
fn reopened<T: Default + Serialize + DeserializeOwned>(dir: &TempDir, name: &str) -> (Value, Value) {
    let path = dir.0.join(name);
    let now = serde_json::to_value(saved::load::<T>(&path, None)).unwrap();
    (now, serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
}

#[test]
fn everything_in_old_files_is_kept() {
    let dir = copies("old-files");
    for (now, mut then) in [
        reopened::<Config>(&dir, "config.json"),
        reopened::<Config>(&dir, "config.json.bak"),
        reopened::<Wishes>(&dir, "wishes.json"),
        reopened::<BTreeMap<String, deals::History>>(&dir, "prices.json"),
    ] {
        // Nothing could ever set these.
        then.as_object_mut().unwrap().remove("friend_links");
        assert_eq!(now, then);
    }
}

#[test]
fn an_old_backup_brings_the_library_back() {
    let dir = copies("old-backup");
    let old: Config = saved::load(&dir.0.join("config.json"), None);
    let mut config = Config::default();
    Backup::read(&dir.0.join("backup.json")).unwrap().restore(&mut config);
    assert!(!config.shelves.is_empty() && config.shelves == old.shelves && config.library == old.library);
    assert_eq!((config.finished, config.opinions, config.favourites), (old.finished, old.opinions, old.favourites));
}

#[test]
fn old_play_history_is_counted() {
    let history = History::load_from(&copies("old-history").0);
    assert_eq!((history.sessions("steam:10").len(), history.seconds("steam:10")), (2, 1320));
    assert_eq!((history.sessions("gog:7").len(), history.seconds("gog:7")), (1, 660));
}
