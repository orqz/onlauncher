//! Lists of games for other programs, and ratings from elsewhere.
use super::backup::{read, save};
use crate::history::Date;
use crate::meta::match_key;
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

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
    use super::super::backup::tests::rated;
    use super::*;
    use crate::testing::game;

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
