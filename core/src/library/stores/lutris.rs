//! Games installed through Lutris, from its SQLite database.
use super::{SteamApp, encode, env_dir, home, pc_game};
use crate::model::*;
use rusqlite::{Connection, OpenFlags, Row, types::FromSql};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub fn scan() -> Vec<Game> {
    installs().iter().flat_map(|(data, cache)| scan_install(data, cache).unwrap_or_default()).collect()
}

/// Data and cache folders.
fn installs() -> [(PathBuf, PathBuf); 2] {
    let flatpak = home().join(".var/app/net.lutris.Lutris");
    [
        (env_dir("XDG_DATA_HOME", home().join(".local/share")), env_dir("XDG_CACHE_HOME", home().join(".cache"))),
        (flatpak.join("data"), flatpak.join("cache")),
    ]
    .map(|(data, cache)| (data.join("lutris"), cache.join("lutris")))
}

/// What Lutris last saw in the user's accounts, with Steam's part on its own.
pub fn owned() -> (Vec<SteamApp>, Vec<Game>) {
    let mut found = (Vec::new(), Vec::new());
    for (data, _) in installs() {
        if let Ok((steam, games)) = owned_in(&data) {
            found.0.extend(steam);
            found.1.extend(games);
        }
    }
    found
}

fn owned_in(data: &Path) -> rusqlite::Result<(Vec<SteamApp>, Vec<Game>)> {
    let db = Connection::open_with_flags(data.join("pga.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "SELECT service, appid, name FROM service_games WHERE NOT EXISTS (
             SELECT 1 FROM games WHERE installed = 1 AND games.service = service_games.service
                                   AND service_id = service_games.appid)",
    )?;
    let mut rows = query.query([])?;
    let (mut steam, mut games) = (Vec::new(), Vec::new());
    while let Some(row) = rows.next()? {
        let text = |name| column::<String>(row, name).filter(|text| !text.is_empty());
        let (Some(service), Some(appid), Some(title)) = (text("service"), text("appid"), text("name")) else {
            continue;
        };
        if service == "steam" {
            steam.extend(appid.parse().ok().map(|id| SteamApp { id, name: title, ..Default::default() }));
        } else {
            games.extend(owned_game(&service, &appid, title));
        }
    }
    Ok((steam, games))
}

/// None for services that list more than what the user bought, such as Flathub.
fn owned_game(service: &str, appid: &str, title: String) -> Option<Game> {
    // Epic and GOG ids match those of the stores' own launchers.
    let (id, source) = match service {
        "egs" => (format!("epic:{appid}"), Source::Epic),
        "gog" => (format!("gog:{appid}"), Source::Gog),
        // Not the number Ubisoft Connect uses.
        "ubisoft" => (format!("lutris:ubisoft:{appid}"), Source::Ubisoft),
        "amazon" | "ea_app" | "humblebundle" | "itchio" | "zoomplatform" => {
            (format!("lutris:{service}:{appid}"), Source::Lutris)
        }
        _ => return None,
    };
    let install = LaunchTarget::Uri(format!("lutris:install/{service}:{}", encode(appid)));
    Some(pc_game(id, title, source, install))
}

fn scan_install(data: &Path, cache: &Path) -> rusqlite::Result<Vec<Game>> {
    let db = Connection::open_with_flags(data.join("pga.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let hidden = hidden_games(&db).unwrap_or_default();
    // Older versions lack some columns, so take all and look each one up by name.
    let mut query = db.prepare("SELECT * FROM games WHERE installed = 1")?;
    let mut rows = query.query([])?;
    let mut games = Vec::new();
    while let Some(row) = rows.next()? {
        games.extend(game(row, &hidden, &[data, cache]));
    }
    Ok(games)
}

/// Lutris hides games by putting them in a category with this name.
fn hidden_games(db: &Connection) -> rusqlite::Result<HashSet<i64>> {
    db.prepare(
        "SELECT game_id FROM games_categories JOIN categories ON categories.id = category_id WHERE name = '.hidden'",
    )?
    .query_map([], |row| row.get(0))?
    .collect()
}

fn game(row: &Row, hidden: &HashSet<i64>, art_dirs: &[&Path]) -> Option<Game> {
    let id: i64 = column(row, "id")?;
    // Steam games are listed from Steam itself.
    if hidden.contains(&id) || column::<String>(row, "runner").as_deref() == Some("steam") {
        return None;
    }
    let title = column::<String>(row, "name").filter(|name| !name.is_empty())?;
    let launch = LaunchTarget::Uri(format!("lutris:rungameid/{id}"));
    let mut game = pc_game(format!("lutris:{id}"), title, Source::Lutris, launch);
    game.install_dir = column::<String>(row, "directory").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    game.cover = column::<String>(row, "slug").and_then(|slug| {
        art_dirs.iter().map(|dir| dir.join(format!("coverart/{slug}.jpg"))).find(|path| path.is_file())
    });
    game.playtime = column::<f64>(row, "playtime").map(|hours| (hours * 60.0).round() as u32);
    game.last_played = column::<i64>(row, "lastplayed").and_then(|t| t.try_into().ok()).filter(|&t| t > 0);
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
        let lutris = TempDir::new("lutris");
        let db = Connection::open(lutris.0.join("pga.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, slug TEXT, runner TEXT, directory TEXT,
                                 lastplayed INTEGER, installed INTEGER, playtime REAL);
             CREATE TABLE categories (id INTEGER PRIMARY KEY, name TEXT);
             CREATE TABLE games_categories (game_id INTEGER, category_id INTEGER);
             INSERT INTO games VALUES
                 (1, 'Quail Quest', 'quail-quest', 'wine', '/games/quail', 1700000000, 1, 1.5),
                 (2, 'Not Installed', 'not-installed', 'wine', '', 0, 0, 0),
                 (3, 'From Steam', 'from-steam', 'steam', '', 0, 1, 0),
                 (4, 'Hidden', 'hidden', 'linux', '', 0, 1, 0),
                 (5, 'Bare', NULL, NULL, NULL, NULL, 1, NULL);
             INSERT INTO categories VALUES (9, '.hidden');
             INSERT INTO games_categories VALUES (4, 9);",
        )
        .unwrap();
        let cover = lutris.write("coverart/quail-quest.jpg", "");

        let games = scan_install(&lutris.0, Path::new("/nowhere")).unwrap();
        assert_eq!(games.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["lutris:1", "lutris:5"]);
        assert_eq!(games[0].launch, LaunchTarget::Uri("lutris:rungameid/1".into()));
        assert_eq!(games[0].install_dir, Some("/games/quail".into()));
        assert_eq!(games[0].cover, Some(cover));
        assert_eq!((games[0].playtime, games[0].last_played), (Some(90), Some(1_700_000_000)));
        assert_eq!((games[1].playtime, games[1].last_played), (None, None));
    }

    #[test]
    fn reads_databases_from_older_versions() {
        let lutris = TempDir::new("lutris-old");
        let db = Connection::open(lutris.0.join("pga.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, installed INTEGER);
             INSERT INTO games VALUES (1, 'Quail Quest', 1);",
        )
        .unwrap();
        assert_eq!(scan_install(&lutris.0, &lutris.0).unwrap().len(), 1);
    }

    #[test]
    fn reads_what_the_user_owns() {
        let lutris = TempDir::new("lutris-owned");
        let db = Connection::open(lutris.0.join("pga.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, installed INTEGER, service TEXT, service_id TEXT);
             CREATE TABLE service_games (id INTEGER PRIMARY KEY, service TEXT, appid TEXT, name TEXT);
             INSERT INTO games VALUES (1, 'Old Quest', 1, 'gog', '77'), (2, 'Quail Quest', 0, 'egs', 'Quail');
             INSERT INTO service_games (service, appid, name) VALUES
                 ('gog', '77', 'Old Quest'), ('gog', '78', 'New Quest'), ('egs', 'Quail', 'Quail Quest'),
                 ('steam', '10', 'Steam Quest'), ('steam', 'x', 'Broken'), ('humblebundle', 'a b', 'Bee'),
                 ('flathub', 'org.example', 'Free For All'), ('gog', '79', NULL);",
        )
        .unwrap();
        let (steam, games) = owned_in(&lutris.0).unwrap();
        assert_eq!(steam, [SteamApp { id: 10, name: "Steam Quest".into(), ..Default::default() }]);
        let ids: Vec<_> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["gog:78", "epic:Quail", "lutris:humblebundle:a b"]);
        assert_eq!(games[0].launch, LaunchTarget::Uri("lutris:install/gog:78".into()));
        assert_eq!(games[2].launch, LaunchTarget::Uri("lutris:install/humblebundle:a%20b".into()));
    }

    #[test]
    fn missing_or_broken_database_is_an_error_not_a_panic() {
        let lutris = TempDir::new("lutris-broken");
        assert!(scan_install(&lutris.0, &lutris.0).is_err());
        assert!(owned_in(&lutris.0).is_err());
        lutris.write("pga.db", "this is not a database");
        assert!(scan_install(&lutris.0, &lutris.0).is_err());
    }
}
