//! Games in the user's GOG account, from the database GOG Galaxy keeps.
//!
//! The database is undocumented, so anything unexpected gives nothing.
use super::{env_dir, pc_game};
use crate::model::*;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub fn owned() -> Vec<Game> {
    database().and_then(|path| owned_in(&path).ok()).unwrap_or_default()
}

/// None on Linux, where there is no Galaxy.
fn database() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(env_dir("ProgramData", r"C:\ProgramData").join("GOG.com/Galaxy/storage/galaxy-2.0.db"))
    } else if cfg!(target_os = "macos") {
        Some("/Users/Shared/GOG.com/Galaxy/Storage/galaxy-2.0.db".into())
    } else {
        None
    }
}

fn owned_in(database: &Path) -> rusqlite::Result<Vec<Game>> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // Galaxy also lists games from other stores, under keys such as `steam_10`.
    let mut query = db.prepare(
        "SELECT gameReleaseKey, type, value FROM ProductPurchaseDates
         JOIN GamePieces ON releaseKey = gameReleaseKey
         JOIN GamePieceTypes ON GamePieceTypes.id = gamePieceTypeId
         WHERE type IN ('title', 'dlcs') AND gameReleaseKey LIKE 'gog\\_%' ESCAPE '\\'",
    )?;
    let mut rows = query.query([])?;
    let mut titles = BTreeMap::new();
    let mut dlcs = HashSet::new();
    while let Some(row) = rows.next()? {
        let (key, kind, value): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let value: Value = serde_json::from_str(&value).unwrap_or_default();
        if kind == "dlcs" {
            dlcs.extend(
                value["dlcs"].as_array().into_iter().flatten().filter_map(|dlc| Some(dlc.as_str()?.to_owned())),
            );
        } else if let Some(title) = value["title"].as_str().filter(|title| !title.is_empty()) {
            titles.insert(key, title.to_owned());
        }
    }
    Ok(titles.into_iter().filter(|(key, _)| !dlcs.contains(key)).filter_map(|(key, title)| game(&key, title)).collect())
}

fn game(key: &str, title: String) -> Option<Game> {
    let id: u64 = key.strip_prefix("gog_")?.parse().ok()?;
    // Galaxy has no address that installs, but its page of the game has the button.
    let page = LaunchTarget::Uri(format!("goggalaxy://openGameView/{id}"));
    Some(pc_game(format!("gog:{id}"), title, Source::Gog, page))
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn reads_owned_games() {
        let galaxy = TempDir::new("galaxy");
        let path = galaxy.0.join("galaxy-2.0.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            r#"CREATE TABLE ProductPurchaseDates (gameReleaseKey TEXT);
               CREATE TABLE GamePieceTypes (id INTEGER PRIMARY KEY, type TEXT);
               CREATE TABLE GamePieces (releaseKey TEXT, gamePieceTypeId INTEGER, value TEXT);
               INSERT INTO ProductPurchaseDates VALUES ('gog_1'), ('gog_2'), ('steam_10'), ('gog_dlc_3_a');
               INSERT INTO GamePieceTypes VALUES (1, 'title'), (2, 'dlcs'), (3, 'summary');
               INSERT INTO GamePieces VALUES
                   ('gog_1', 1, '{"title":"Quail Quest"}'), ('gog_1', 2, '{"dlcs":["gog_2"]}'), ('gog_1', 3, 'text'),
                   ('gog_2', 1, '{"title":"Quail Hat"}'), ('gog_2', 2, '{"dlcs":null}'),
                   ('steam_10', 1, '{"title":"Elsewhere"}'), ('gog_dlc_3_a', 1, '{"title":"Odd"}'),
                   ('gog_4', 1, '{"title":"Not Owned"}');"#,
        )
        .unwrap();
        let games = owned_in(&path).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].id.as_str(), games[0].title.as_str()), ("gog:1", "Quail Quest"));
        assert_eq!(games[0].launch, LaunchTarget::Uri("goggalaxy://openGameView/1".into()));
    }

    #[test]
    fn missing_or_strange_databases_are_errors() {
        let galaxy = TempDir::new("galaxy-broken");
        let path = galaxy.0.join("galaxy-2.0.db");
        assert!(owned_in(&path).is_err());
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE Other (id INTEGER)").unwrap();
        assert!(owned_in(&path).is_err());
    }
}
