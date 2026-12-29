use super::known::{Place, When};
use super::*;
use crate::emulators::host::test_host;
use crate::testing::TempDir;

fn game(dir: &TempDir) -> Game {
    Game {
        install_dir: Some(dir.0.join("lib/steamapps/common/Cake")),
        steam_appid: Some(10),
        ..Game::new("steam:10", "Cake", Source::Steam, LaunchTarget::Uri("steam://rungameid/10".into()))
    }
}

fn place(path: &str, os: &str, store: Option<&str>) -> Place {
    let mut place = Place { path: path.into(), ..Default::default() };
    place.when.push(When { os: Some(os.into()), store: store.map(Into::into) });
    place
}

const SAVES: &str = "lib/steamapps/compatdata/10/pfx/drive_c/users/steamuser/AppData/LocalLow/Cake/saves";

fn finder(dir: &TempDir) -> Finder {
    let places = [
        place("<home>/AppData/LocalLow/Cake/Saves", "windows", None),
        place("<home>/AppData/LocalLow/Cake/Saves/slot.json", "windows", Some("steam")),
        place("<base>/*.sav", "windows", None),
        place("<winAppData>/Other", "windows", Some("epic")),
        place("<xdgData>", "linux", None),
    ];
    Finder::on(&test_host(&dir.0), &game(dir), &StartOptions::default(), &places)
}

fn setup(name: &str) -> (TempDir, PathBuf, PathBuf) {
    let dir = TempDir::new(name);
    dir.file("lib/steamapps/common/Cake/one.sav", b"one");
    dir.file("lib/steamapps/common/Cake/cake.exe", b"MZ");
    dir.file("lib/steamapps/compatdata/10/pfx/drive_c/users/steamuser/AppData/Roaming/Other/a", b"");
    dir.file(&format!("{SAVES}/slot.json"), b"first");
    dir.file(&format!("{SAVES}/deep/b"), b"b");
    let root = dir.0.canonicalize().unwrap();
    (dir, root.join(SAVES), root.join("backups"))
}

fn save(home: &Path, dir: &TempDir, reason: Reason, at: u64) -> Option<Backup> {
    back_up_to(home, &game(dir), &finder(dir).places(), reason, at).unwrap()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "about Linux")]
fn finds_saves_inside_proton_and_the_game() {
    let (dir, saves, _) = setup("saves-find");
    let root = dir.0.canonicalize().unwrap();
    // The file inside the folder is already part of it.
    assert_eq!(finder(&dir).places(), [root.join("lib/steamapps/common/Cake/one.sav"), saves.clone()]);
    assert!(look(&finder(&dir)).unwrap().changed.is_some());
    let allows = |path: PathBuf| finder(&dir).allows(&path);
    assert!(allows(root.join("lib/steamapps/common/Cake/new.sav")));
    assert!(!allows(root.join("lib/steamapps/common/Cake/cake.exe")));
    assert!(!allows(saves.join("../../x")) && !allows(root.join("lib")));
}

#[test]
fn backs_up_only_what_changed_and_puts_it_back() {
    let (dir, saves, home) = setup("saves-restore");
    let first = save(&home, &dir, Reason::Asked, 100).unwrap();
    assert_eq!((first.files, first.bytes), (3, 9));
    assert_eq!(save(&home, &dir, Reason::Start, 200), None);

    fs::write(saves.join("slot.json"), "later").unwrap();
    fs::write(saves.join("new"), "new").unwrap();
    let undo = restore_from(&home, &game(&dir), &finder(&dir), &first, 300).unwrap().unwrap();
    assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"first");
    assert_eq!(fs::read(saves.join("deep/b")).unwrap(), b"b");
    assert!(!saves.join("new").exists());
    assert_eq!(saves.parent().unwrap().read_dir().unwrap().count(), 1, "nothing is left behind");

    assert_eq!((undo.reason, backups_in(&home).len()), (Reason::Restore, 2));
    restore_from(&home, &game(&dir), &finder(&dir), &undo, 400).unwrap();
    assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"later");
    assert_eq!(fs::read(saves.join("new")).unwrap(), b"new");
}

#[test]
fn brings_back_deleted_saves() {
    let (dir, saves, home) = setup("saves-deleted");
    let backup = save(&home, &dir, Reason::Asked, 100).unwrap();
    fs::remove_dir_all(&saves).unwrap();
    fs::remove_file(dir.0.join("lib/steamapps/common/Cake/one.sav")).unwrap();
    assert_eq!(restore_from(&home, &game(&dir), &finder(&dir), &backup, 200), Ok(None));
    assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"first");
}

#[test]
fn a_damaged_or_foreign_backup_changes_nothing() {
    let (dir, saves, home) = setup("saves-damaged");
    let backup = save(&home, &dir, Reason::Asked, 100).unwrap();
    fs::write(saves.join("slot.json"), "later").unwrap();
    let refused = |backup: &Backup| {
        let error = restore_from(&home, &game(&dir), &finder(&dir), backup, 200).unwrap_err();
        assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"later");
        error
    };
    let text = fs::read_to_string(backup.folder.join("about.json")).unwrap();
    let elsewhere = dir.0.join("elsewhere");
    let written = |path: &Path| serde_json::to_string(path).unwrap();
    // Windows does not mind capital letters, so the place can be written differently than in `saves`.
    let changed = text.replace(&written(finder(&dir).places().last().unwrap()), &written(&elsewhere));
    fs::write(backup.folder.join("about.json"), changed).unwrap();
    assert!(refused(&backup).contains("somewhere else") && !elsewhere.exists());
    fs::write(backup.folder.join("about.json"), text).unwrap();

    fs::remove_file(backup.folder.join("1/slot.json")).unwrap();
    assert!(refused(&backup).contains("damaged"));
    let outside = Backup { folder: dir.0.join("lib"), ..backup };
    assert!(refused(&outside).contains("damaged"));
}

#[test]
fn a_changed_letter_in_a_backup_is_noticed() {
    let (dir, saves, home) = setup("saves-flipped");
    let backup = save(&home, &dir, Reason::Asked, 100).unwrap();
    fs::write(saves.join("slot.json"), "later").unwrap();
    // The same length as before, so only the contents differ.
    fs::write(backup.folder.join("1/slot.json"), "firsu").unwrap();
    let error = restore_from(&home, &game(&dir), &finder(&dir), &backup, 200).unwrap_err();
    assert!(error.contains("damaged"), "{error}");
    assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"later");
    assert_eq!(backups_in(&home).len(), 1);
    // Also when it happens after the check.
    let sums = about(&backup.folder).unwrap().sums;
    assert!(copy::replace(&copy_of(&backup.folder, 1), &saves, 1, sums.as_ref()).is_err());
    assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"later");
    assert_eq!(saves.parent().unwrap().read_dir().unwrap().count(), 1, "nothing is left behind");
}

#[test]
fn an_older_backup_without_sums_still_comes_back() {
    let (dir, saves, home) = setup("saves-older");
    save(&home, &dir, Reason::Asked, 100).unwrap();
    let list = home.join("100/about.json");
    let mut about: serde_json::Value = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    assert_eq!(about.as_object_mut().unwrap().remove("sums").unwrap().as_array().unwrap().len(), 3);
    fs::write(&list, about.to_string()).unwrap();
    let older = backups_in(&home).remove(0);
    assert!(!older.checked);
    fs::write(saves.join("slot.json"), "later").unwrap();
    assert!(restore_from(&home, &game(&dir), &finder(&dir), &older, 200).unwrap().unwrap().checked);
    assert_eq!(fs::read(saves.join("slot.json")).unwrap(), b"first");
}

#[cfg(unix)]
#[test]
fn never_follows_links() {
    let (dir, saves, home) = setup("saves-links");
    let secret = dir.file("secret/key", b"secret");
    let link = saves.join("link");
    std::os::unix::fs::symlink(secret.parent().unwrap(), &link).unwrap();
    let backup = save(&home, &dir, Reason::Asked, 100).unwrap();
    assert_eq!(backup.files, 3);
    assert!(!backup.folder.join("1/link").exists());
    let error = restore_from(&home, &game(&dir), &finder(&dir), &backup, 200).unwrap_err();
    assert!(error.contains("links") && link.exists() && secret.exists());

    // The same when the save folder itself becomes a link.
    fs::remove_file(&link).unwrap();
    fs::rename(&saves, saves.with_file_name("moved")).unwrap();
    std::os::unix::fs::symlink(secret.parent().unwrap(), &saves).unwrap();
    assert_eq!(finder(&dir).places().len(), 1);
    assert!(restore_from(&home, &game(&dir), &finder(&dir), &backup, 200).is_err());
    assert_eq!(fs::read(&secret).unwrap(), b"secret");
}

#[test]
fn old_ones_make_room_unless_they_were_asked_for() {
    let (dir, saves, home) = setup("saves-many");
    save(&home, &dir, Reason::Asked, 1).unwrap();
    for at in 2..20 {
        fs::write(saves.join("slot.json"), at.to_string()).unwrap();
        save(&home, &dir, Reason::Start, at).unwrap();
    }
    let kept = backups_in(&home);
    assert_eq!(kept.iter().map(|backup| backup.at).collect::<Vec<_>>(), [19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 1]);
    // Two backups within a second get different folders.
    fs::write(saves.join("slot.json"), "again").unwrap();
    assert_ne!(save(&home, &dir, Reason::Asked, 19).unwrap().folder, kept[0].folder);
}

#[test]
fn unfinished_backups_do_not_count() {
    let (dir, _, home) = setup("saves-partial");
    let backup = save(&home, &dir, Reason::Asked, 100).unwrap();
    fs::rename(&backup.folder, home.join("100.partial")).unwrap();
    assert!(backups_in(&home).is_empty());
    assert!(save(&home, &dir, Reason::Asked, 100).is_some());
    assert_eq!(backups_in(&home).len(), 1);
}

#[test]
fn every_game_has_its_own_folder() {
    assert_ne!(folder_name("rom:/a/b"), folder_name("rom:/a-b"));
    let name = folder_name("rom:/home/../../é/../Cake.iso");
    assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "{name}");
}
