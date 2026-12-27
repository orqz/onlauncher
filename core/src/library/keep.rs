//! Backups of what the user did with the library, lists for other programs, and ratings from elsewhere.
use crate::history::{Date, now};
use crate::meta::match_key;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const LARGEST: u64 = 32 << 20;
/// Backups made by onlauncher itself that are kept.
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
    /// Tells a damaged file, which may well be readable but wrong.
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

    /// Puts everything back as it was then. The caller saves `config`.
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

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let sorry = "That file could not be read.";
    if !path.is_file() {
        return Err(sorry.into());
    }
    let mut bytes = vec![];
    fs::File::open(path)
        .and_then(|file| file.take(LARGEST + 1).read_to_end(&mut bytes))
        .map_err(|_| sorry.to_owned())?;
    if bytes.len() as u64 > LARGEST { Err("That file is too large.".into()) } else { Ok(bytes) }
}

fn sum(text: &str) -> String {
    format!("{:016x}", crate::meta::hash(text))
}

/// How the sum stands in the file.
fn line(sum: &str) -> String {
    format!("\"sum\": \"{sum}\"")
}

fn dir() -> PathBuf {
    data_dir().join("backups")
}

/// Keeps the library as it is now, for before something large is changed. Old ones make way, but not `needed`.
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

/// Writes a backup to a folder of the user's choice.
pub fn back_up_in(dir: &Path, config: &Config) -> Result<PathBuf, String> {
    let sorry = || "The backup could not be written.".to_owned();
    let backup = Backup::of(config);
    let empty = serde_json::to_string_pretty(&backup).map_err(|_| sorry())?;
    let sum = sum(&empty);
    let text = empty.replacen(&line(NO_SUM), &line(&sum), 1);
    let path = save(dir, "onlauncher library", "json", text.as_bytes())?;
    // One that can't be read again would only be found out when it is needed.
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
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().map(|(_, path)| path).collect()
}

/// Never writes over a file that is there.
fn save(dir: &Path, name: &str, ending: &str, bytes: &[u8]) -> Result<PathBuf, String> {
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
                    // Half a file is of no use to anyone.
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

// ---- Lists for other programs ----

/// Writes all games as a table that any spreadsheet opens. Says nothing about folders or accounts.
pub fn export(dir: &Path, games: &[Game], config: &Config) -> Result<PathBuf, String> {
    save(dir, "My games", "csv", table(games, config).as_bytes())
}

fn table(games: &[Game], config: &Config) -> String {
    let date = |time: Option<u64>| {
        time.map(Date::of).map_or(String::new(), |d| format!("{}-{:02}-{:02}", d.year, d.month, d.day))
    };
    let mut table = "Title,Console,Store,Shelf,Rating,Hours,Last played,Finished,Note\r\n".to_owned();
    for game in games {
        let shelf = match config.shelves.get(&game.id) {
            None | Some(Shelf::None) => "",
            Some(Shelf::Backlog) => "Backlog",
            Some(Shelf::Playing) => "Playing",
            Some(Shelf::Finished) => "Finished",
        };
        let row = [
            game.title.clone(),
            game.platform.clone(),
            game.source.label().to_owned(),
            shelf.to_owned(),
            config.rating(&game.id).map_or(String::new(), |rating| rating.stars().to_string()),
            game.playtime.map_or(String::new(), |minutes| format!("{:.1}", f64::from(minutes) / 60.0)),
            date(game.last_played),
            date(config.finished_on(&game.id)),
            config.note(&game.id).to_owned(),
        ];
        table.push_str(&row.map(|cell| quote(&cell)).join(","));
        table.push_str("\r\n");
    }
    table
}

fn quote(cell: &str) -> String {
    // Spreadsheets would run these as formulas.
    let cell = if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{cell}") } else { cell.to_owned() };
    if cell.contains(['"', ',', ';', '\n', '\r']) { format!("\"{}\"", cell.replace('"', "\"\"")) } else { cell }
}

// ---- Ratings from elsewhere ----

/// What a list with ratings would change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ratings {
    /// Id, title and rating of games in the library that have no rating yet.
    pub new: Vec<(String, String, Rating)>,
    /// The same for games that are rated differently here.
    pub different: Vec<(String, String, Rating)>,
    /// Titles that are not in the library, or more than once.
    pub unknown: Vec<String>,
}

/// Reads a table with a title and a rating in each row, such as one from [`export`] or a website. Changes nothing.
pub fn read_ratings(path: &Path, games: &[Game], config: &Config) -> Result<Ratings, String> {
    ratings(&String::from_utf8_lossy(&read(path)?), games, config)
}

impl Ratings {
    /// Takes over the new ratings, and the different ones if the user wants that. Returns how many.
    pub fn apply(&self, replace: bool, config: &mut Config) -> usize {
        let different = self.different.iter().filter(|_| replace);
        self.new.iter().chain(different).map(|(id, _, rating)| config.rate(id, Some(*rating))).count()
    }
}

fn ratings(text: &str, games: &[Game], config: &Config) -> Result<Ratings, String> {
    const TITLES: &[&str] = &["title", "name", "game", "gametitle", "gamename"];
    const RATINGS: &[&str] =
        &["rating", "myrating", "yourrating", "userrating", "score", "myscore", "userscore", "stars", "review"];
    let mut rows = rows(text).into_iter();
    let head: Vec<String> = rows.next().unwrap_or_default().iter().map(|cell| match_key(cell)).collect();
    let column = |names: &[&str]| names.iter().find_map(|name| head.iter().position(|cell| cell == name));
    let (Some(title), Some(rating)) = (column(TITLES), column(RATINGS)) else {
        return Err("The first line of the file must name a column Title and a column Rating.".into());
    };
    let found: Vec<(String, f32, Option<f32>)> = rows
        .filter_map(|row| {
            let (value, most) = number(row.get(rating)?)?;
            Some((row.get(title)?.trim().to_owned(), value, most)).filter(|(title, ..)| !title.is_empty())
        })
        .collect();
    // Without "out of", the highest number tells whether these are stars, points out of ten or percent.
    let highest = found.iter().map(|(_, value, _)| *value).fold(0.0, f32::max);
    let scale = [5.0, 10.0, 100.0].into_iter().find(|most| highest <= *most).ok_or("The ratings go beyond 100.")?;

    let mut known: HashMap<String, Vec<&Game>> = HashMap::new();
    for game in games {
        // Known by both names once it is renamed.
        for title in BTreeSet::from([match_key(&game.title), match_key(game.original_title())]) {
            known.entry(title).or_default().push(game);
        }
    }
    let mut ratings = Ratings::default();
    let mut seen = BTreeSet::new();
    for (title, value, most) in found {
        let halves = (value / most.unwrap_or(scale) * 10.0).round().clamp(1.0, 10.0) as u8;
        let Some(rating) = Rating::from_halves(halves) else {
            continue;
        };
        let Some([game]) = known.get(&match_key(&title)).map(Vec::as_slice) else {
            ratings.unknown.push(title);
            continue;
        };
        if !seen.insert(&game.id) {
            continue;
        }
        let entry = (game.id.clone(), game.title.clone(), rating);
        match config.rating(&game.id) {
            None => ratings.new.push(entry),
            Some(own) if own != rating => ratings.different.push(entry),
            Some(_) => {}
        }
    }
    Ok(ratings)
}

/// A rating above zero, and out of how many if it says so, as in "7/10", "80%" or "★★★½".
fn number(cell: &str) -> Option<(f32, Option<f32>)> {
    let cell = cell.trim().trim_start_matches('\'');
    if cell.starts_with(['★', '½']) {
        let stars = cell.chars().filter(|c| *c == '★').count() as f32;
        return Some((stars + if cell.contains('½') { 0.5 } else { 0.0 }, Some(5.0)));
    }
    let parse = |text: &str| text.trim().replace(',', ".").parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0);
    if let Some(percent) = cell.strip_suffix('%') {
        return Some((parse(percent)?, Some(100.0)));
    }
    match cell.split_once('/') {
        Some((value, most)) => {
            let (value, most) = (parse(value)?, parse(most)?);
            (value <= most).then_some((value, Some(most)))
        }
        None => Some((parse(cell)?, None)),
    }
}

/// Splits a table at the sign its first line uses most. Lines without anything are left out.
fn rows(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or_default();
    let between = [',', ';', '\t'].into_iter().max_by_key(|sign| first.matches(*sign).count()).unwrap_or(',');
    let (mut rows, mut row, mut cell) = (vec![], vec![], String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c if c == between && !quoted => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    row.push(cell);
    rows.push(row);
    rows.retain(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;
    use crate::history::tests::game;

    fn rated() -> Config {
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
    fn no_damage_goes_unnoticed() {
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
        // Those from before there was a sum.
        let old = dir.file("old.json", br#"{"onlauncher":1,"made":1,"favourites":["a"]}"#);
        assert!(Backup::read(&old).is_ok_and(|backup| backup.favourites.contains("a")));
    }

    #[test]
    fn writes_a_table_and_reads_it_again() {
        let games = [
            Game { title: "Quail, Quest".into(), playtime: Some(90), ..game("a") },
            Game { title: "=cmd()".into(), ..game("b") },
        ];
        let config = rated();
        let text = table(&games, &config);
        let rows = rows(&text);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1][..6], ["Quail, Quest", "PC", "Emulated", "Finished", "4.5", "1.5"]);
        assert_eq!((rows[1][8].as_str(), rows[2][0].as_str()), ("Good, \"really\"\n=1+1", "'=cmd()"));
        let read = ratings(&text, &games, &Config::default()).unwrap();
        assert_eq!(read.new, [("a".into(), "Quail, Quest".into(), Rating::from_halves(9).unwrap())]);
        assert_eq!(ratings(&text, &games, &config).unwrap(), Ratings::default());
    }

    #[test]
    fn takes_ratings_from_elsewhere() {
        let games = ["Quail", "Zebra", "Twin", "Twin"].iter().zip(["a", "b", "c", "d"]);
        let games: Vec<Game> = games.map(|(title, id)| Game { title: title.to_string(), ..game(id) }).collect();
        let mut config = rated();
        let read = |text: &str| ratings(text, &games, &rated());
        let halves =
            |list: &[(String, String, Rating)]| list.iter().map(|(.., rating)| rating.halves()).collect::<Vec<_>>();
        let tens = read("\u{feff}Name;My Rating\nQUAIL™;4\nZebra;8,5\nTwin;3\nOther;9\n;1\nZebra;1\n").unwrap();
        assert_eq!((halves(&tens.different), halves(&tens.new)), (vec![4], vec![9]));
        assert_eq!(tens.unknown, ["Twin", "Other"]);
        assert_eq!(halves(&read("game,score\nZebra,80\nQuail,").unwrap().new), [8]);
        assert_eq!(halves(&read("game\tstars\nZebra\t★★★½").unwrap().new), [7]);
        assert_eq!(halves(&read("title,rating\nZebra,3/4").unwrap().new), [8]);
        for wrong in ["", "Zebra,5", "title,rating\nZebra,101"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
        assert_eq!((tens.apply(false, &mut config), config.rating("a")), (1, Rating::from_halves(9)));
        assert_eq!((tens.apply(true, &mut config), config.rating("a")), (2, Rating::from_halves(4)));
    }
}
