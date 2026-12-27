//! Games installed by the itch app, from the database of its helper "butler".
//!
//! <https://github.com/itchio/butler/tree/master/database/models>
use super::heroic::unix_time;
use super::{env_dir, home, pc_game};
use crate::model::*;
use rusqlite::{Connection, OpenFlags, Row, types::FromSql};
use std::path::{Path, PathBuf};

pub fn scan() -> Vec<Game> {
    databases().iter().flat_map(|path| installed(path).unwrap_or_default()).collect()
}

fn databases() -> Vec<PathBuf> {
    let folders = if cfg!(windows) {
        vec![env_dir("APPDATA", home().join("AppData/Roaming")).join("itch")]
    } else if cfg!(target_os = "macos") {
        vec![home().join("Library/Application Support/itch")]
    } else {
        vec![
            env_dir("XDG_CONFIG_HOME", home().join(".config")).join("itch"),
            home().join(".var/app/io.itch.itch/config/itch"),
        ]
    };
    folders.into_iter().map(|dir| dir.join("db/butler.db")).collect()
}

fn installed(database: &Path) -> rusqlite::Result<Vec<Game>> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "SELECT games.id AS game, games.title, games.classification, caves.*, install_locations.path AS location
         FROM caves JOIN games ON games.id = caves.game_id
         LEFT JOIN install_locations ON install_locations.id = caves.install_location_id",
    )?;
    let mut rows = query.query([])?;
    let mut games: Vec<Game> = Vec::new();
    while let Some(row) = rows.next()? {
        // Several versions of one game can be installed, but itch is asked for the game.
        games.extend(game(row).filter(|game| games.iter().all(|known| known.id != game.id)));
    }
    Ok(games)
}

fn game(row: &Row) -> Option<Game> {
    // itch also sells tools, books and music.
    let kind: String = column(row, "classification").unwrap_or_default();
    if !matches!(kind.as_str(), "" | "game" | "game_mod") {
        return None;
    }
    let id: u32 = column(row, "game")?;
    let title: String = column(row, "title").filter(|title: &String| !title.is_empty())?;
    // Starts what is installed, after a question in the app.
    let launch = LaunchTarget::Uri(format!("itch://install?game_id={id}&launch"));
    let mut game = pc_game(format!("itch:{id}"), title, Source::Itch, launch);
    let folder = |name: &str| column::<String>(row, name).filter(|text| !text.is_empty()).map(PathBuf::from);
    game.install_dir =
        folder("custom_install_folder").or_else(|| Some(folder("location")?.join(folder("install_folder_name")?)));
    game.playtime = column::<i64>(row, "seconds_run").and_then(|seconds| u32::try_from(seconds / 60).ok());
    game.last_played = column::<String>(row, "last_touched_at").and_then(|time| unix_time(&time.replace(' ', "T")));
    Some(game)
}

fn column<T: FromSql>(row: &Row, name: &str) -> Option<T> {
    row.get::<_, Option<T>>(name).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn reads_the_database() {
        let dir = TempDir::new("itch");
        let path = dir.0.join("butler.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, title TEXT, classification TEXT);
             CREATE TABLE install_locations (id TEXT PRIMARY KEY, path TEXT);
             CREATE TABLE caves (id TEXT PRIMARY KEY, game_id INTEGER, seconds_run INTEGER, last_touched_at DATETIME,
                                 install_location_id TEXT, install_folder_name TEXT, custom_install_folder TEXT);
             INSERT INTO games VALUES (7, 'Quail Quest', 'game'), (8, 'Quail Editor', 'tool'), (9, 'Zebra', 'game');
             INSERT INTO install_locations VALUES ('main', '/games/itch');
             INSERT INTO caves VALUES
                 ('a', 7, 600, '2026-01-31 18:30:00+00:00', 'main', 'quail', ''), ('b', 7, 0, NULL, 'main', 'demo', ''),
                 ('c', 8, 0, NULL, 'main', 'editor', ''), ('d', 9, 0, NULL, '', '', '/games/zebra');",
        )
        .unwrap();
        let games = installed(&path).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!((games[0].id.as_str(), games[0].title.as_str()), ("itch:7", "Quail Quest"));
        assert_eq!(games[0].install_dir, Some("/games/itch/quail".into()));
        assert_eq!((games[0].playtime, games[0].last_played), (Some(10), Some(1_769_884_200)));
        assert_eq!(games[0].launch, LaunchTarget::Uri("itch://install?game_id=7&launch".into()));
        assert_eq!((games[1].install_dir.clone(), games[1].last_played), (Some("/games/zebra".into()), None));
        assert!(installed(&dir.write("empty.db", "")).is_err());
    }
}
