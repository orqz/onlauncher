//! Games installed by Amazon Games on Windows. Elsewhere, Heroic installs them.
use super::{encode, env_dir, home, pc_game};
use crate::model::*;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

pub fn scan() -> Vec<Game> {
    if !cfg!(windows) {
        return vec![];
    }
    let data = env_dir("LOCALAPPDATA", home().join("AppData/Local"));
    installed(&data.join("Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite")).unwrap_or_default()
}

fn installed(database: &Path) -> rusqlite::Result<Vec<Game>> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare("SELECT Id, ProductTitle, InstallDirectory FROM DbSet WHERE Installed = 1")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.flatten().map(|(id, title, dir)| game(id, title, dir)).collect())
}

fn game(id: String, title: String, dir: Option<String>) -> Game {
    let launch = LaunchTarget::Uri(format!("amazon-games://play/{}", encode(&id)));
    let mut game = pc_game(format!("amazon:{id}"), title, Source::Amazon, launch);
    game.install_dir = dir.map(PathBuf::from);
    game
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn reads_the_database() {
        let dir = TempDir::new("amazon");
        let path = dir.0.join("games.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE DbSet (Id TEXT, ProductTitle TEXT, InstallDirectory TEXT, Installed INTEGER);
             INSERT INTO DbSet VALUES ('amzn1.a', 'Quail Quest', 'C:\\Games\\Quail', 1), ('b', 'Gone', '', 0), ('c', NULL, '', 1);",
        )
        .unwrap();
        let games = installed(&path).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].id.as_str(), games[0].title.as_str()), ("amazon:amzn1.a", "Quail Quest"));
        assert_eq!(games[0].launch, LaunchTarget::Uri("amazon-games://play/amzn1.a".into()));
    }
}
