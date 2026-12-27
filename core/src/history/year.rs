//! What a year of playing comes to. It only knows days that onlauncher counted itself, and says from when that is.
use super::{Date, History, Total};
use crate::{
    library::places,
    model::{Config, Rating, Shelf},
};
use std::{
    cmp::Reverse,
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

/// Less than this is no story yet.
const ENOUGH: (u64, usize) = (5 * 60 * 60, 3);

#[derive(Clone, Debug, PartialEq)]
pub struct Sitting {
    pub id: String,
    pub title: String,
    /// Both in Unix seconds.
    pub start: u64,
    pub end: u64,
    /// Without the time the computer slept.
    pub seconds: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Year {
    pub year: i32,
    /// The first day that was counted, if that is not the first of the year.
    pub since: Option<Date>,
    /// The year goes on.
    pub so_far: bool,
    pub seconds: u64,
    /// On how many days anything was played.
    pub days: usize,
    /// Longest first.
    pub games: Vec<Total>,
    /// How many times the first of them was played.
    pub sessions: usize,
    pub longest: Option<Sitting>,
    /// Newest first, by id.
    pub finished: Vec<(String, Date)>,
    /// Ratings have no date, so these are of games played or finished in this year. Best first.
    pub rated: Vec<(String, Rating)>,
}

impl Year {
    /// The year that is looked back on around New Year.
    pub fn due(today: Date) -> Option<i32> {
        match today.month {
            12 => Some(today.year),
            1 => Some(today.year - 1),
            _ => None,
        }
    }

    pub fn new(history: &History, config: &Config, year: i32, today: Date) -> Self {
        let from = Date { year, month: 1, day: 1 };
        let last = Date { year, month: 12, day: 31 };
        let to = last.min(today);
        let games = history.most_played(from, to);
        let days: BTreeSet<i64> = history.between(from, to).iter().map(|(day, ..)| *day).collect();
        let within = |start: u64| (from..=to).contains(&Date::of_play(start));
        let sessions = || history.sessions.iter().filter(|session| within(session.start()));
        // The first one, should there be two.
        let longest = sessions().min_by_key(|session| Reverse(session.seconds())).map(|session| Sitting {
            id: session.id.clone(),
            title: session.title.clone(),
            start: session.start(),
            end: session.end(),
            seconds: session.seconds(),
        });
        let mut finished: Vec<_> =
            config.finished.iter().filter(|(id, _)| config.shelves.get(*id) == Some(&Shelf::Finished)).collect();
        finished.sort_by_key(|(_, time)| Reverse(**time));
        let finished: Vec<_> = finished
            .into_iter()
            .map(|(id, time)| (id.clone(), Date::of(*time)))
            .filter(|(_, day)| day.year == year)
            .collect();
        // Those played longest come first among equals.
        let mut ids: Vec<&String> = games.iter().map(|total| &total.id).collect();
        ids.extend(finished.iter().map(|(id, _)| id).filter(|id| games.iter().all(|total| total.id != **id)));
        let mut rated: Vec<_> = ids.into_iter().filter_map(|id| Some((id.clone(), config.rating(id)?))).collect();
        rated.sort_by_key(|(_, rating)| Reverse(*rating));
        Self {
            year,
            since: history.first_day().filter(|first| (from.plus(1)..=to).contains(first)),
            so_far: today <= last,
            seconds: games.iter().map(|total| total.seconds).sum(),
            days: days.len(),
            sessions: games.first().map_or(0, |most| sessions().filter(|session| session.id == most.id).count()),
            games,
            longest,
            finished,
            rated,
        }
    }

    pub fn is_enough(&self) -> bool {
        self.seconds >= ENOUGH.0 && self.days >= ENOUGH.1
    }
}

/// Saves the picture of a year where the user keeps pictures. It goes nowhere else.
pub fn keep_picture(year: i32, png: &[u8]) -> Result<PathBuf, String> {
    keep(&places::own_pictures(), year, png)
}

fn keep(folder: &Path, year: i32, png: &[u8]) -> Result<PathBuf, String> {
    let wrong = |_| format!("{} can't be written to.", folder.display());
    fs::create_dir_all(folder).map_err(wrong)?;
    for count in 1..100 {
        let name =
            if count == 1 { format!("onlauncher {year}.png") } else { format!("onlauncher {year} ({count}).png") };
        let path = folder.join(name);
        // Never over a file that is there already.
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                return file.write_all(png).map(|()| path.clone()).map_err(|error| {
                    let _ = fs::remove_file(&path);
                    wrong(error)
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(wrong(error)),
        }
    }
    Err("There is no free name for this file.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{Part, PlaySession};

    const DAY: u64 = 24 * 60 * 60;
    /// The first of January 2026 at noon, in UTC.
    const NEW_YEAR: u64 = 1_767_268_800;

    fn session(id: &str, day: i64, minutes: u64) -> PlaySession {
        let start = NEW_YEAR.saturating_add_signed(day * DAY as i64);
        PlaySession { id: id.into(), title: id.into(), parts: vec![Part { start, seconds: minutes * 60 }] }
    }

    fn day(year: i32, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn a_year_holds_only_its_own_days() {
        let history = History::of([
            session("old", -30, 900),
            session("a", 5, 100),
            session("b", 6, 200),
            session("a", 7, 150),
            session("later", 370, 999),
        ]);
        let mut config = Config::default();
        config.put_on("b", Shelf::Finished, NEW_YEAR + 9 * DAY);
        config.put_on("old", Shelf::Finished, NEW_YEAR - 9 * DAY);
        config.rate("a", Rating::from_halves(7));
        config.rate("b", Rating::from_halves(9));
        config.rate("old", Rating::from_halves(10));
        let year = Year::new(&history, &config, 2026, day(2027, 1, 20));
        assert_eq!((year.seconds, year.days, year.sessions, year.since, year.so_far), (450 * 60, 3, 2, None, false));
        assert_eq!(year.games.iter().map(|total| total.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(year.longest.as_ref().map(|one| (one.id.as_str(), one.seconds)), Some(("b", 200 * 60)));
        assert_eq!(year.finished, [("b".to_owned(), day(2026, 1, 10))]);
        assert_eq!(year.rated.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert!(year.is_enough());
    }

    #[test]
    fn it_says_since_when_it_was_counted() {
        let history = History::of([session("a", 360, 100)]);
        let year = Year::new(&history, &Config::default(), 2026, day(2026, 12, 28));
        assert_eq!((year.since, year.so_far, year.is_enough()), (Some(day(2026, 12, 27)), true, false));
        let nothing = Year::new(&History::default(), &Config::default(), 2026, day(2026, 12, 28));
        assert!(nothing.longest.is_none() && nothing.since.is_none() && !nothing.is_enough());
    }

    #[test]
    fn it_is_only_told_around_new_year() {
        assert_eq!(
            [day(2026, 11, 30), day(2026, 12, 1), day(2027, 1, 31), day(2027, 2, 1)].map(Year::due),
            [None, Some(2026), Some(2026), None]
        );
    }

    #[test]
    fn pictures_never_replace_each_other() {
        let folder = std::env::temp_dir().join(format!("onlauncher-year-{}", std::process::id()));
        let (first, second) = (keep(&folder, 2026, b"1").unwrap(), keep(&folder, 2026, b"2").unwrap());
        assert_eq!((fs::read(&first).unwrap(), fs::read(&second).unwrap()), (b"1".to_vec(), b"2".to_vec()));
        assert!(second.ends_with("onlauncher 2026 (2).png"));
        fs::remove_dir_all(folder).unwrap();
    }
}
