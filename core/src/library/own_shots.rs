//! The user's own pictures of a game: those taken with Steam, and those taken with onlauncher.
use crate::capture;
use crate::history::Date;
use crate::model::Game;
use std::path::{Path, PathBuf};

/// More than that is no gallery any more. The folder has them all.
const MOST: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct OwnShot {
    pub path: PathBuf,
    /// When it was taken, as its name says.
    pub day: Option<Date>,
}

/// The newest ones, and how many there are in all. Blocking.
pub fn own_shots(game: &Game) -> (Vec<OwnShot>, usize) {
    let steam = game.steam_appid.map(super::screenshots).unwrap_or_default();
    let own = capture::folder().map(|folder| taken_here(&folder, &[&game.title, game.original_title()]));
    newest(steam.into_iter().chain(own.unwrap_or_default()))
}

fn newest(paths: impl Iterator<Item = PathBuf>) -> (Vec<OwnShot>, usize) {
    let mut shots: Vec<_> = paths
        .map(|path| {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let end = stamp_at(&name).unwrap_or(0);
            (moment(&name[end..]), path)
        })
        .collect();
    shots.sort_by(|a, b| b.cmp(a));
    shots.dedup();
    let count = shots.len();
    shots.truncate(MOST);
    let shots = shots.into_iter().map(|(moment, path)| OwnShot { path, day: moment.and_then(day) });
    (shots.collect(), count)
}

/// What `capture` saved for a game with one of these names.
fn taken_here(folder: &Path, titles: &[&str]) -> Vec<PathBuf> {
    let names: Vec<_> = titles.iter().map(|title| capture::file_name(title)).collect();
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().take(20_000);
    entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "png"))
        .filter(|path| {
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else { return false };
            // The whole name has to fit, or "Portal" would have the pictures of "Portal 2".
            stamp_at(name).is_some_and(|at| names.iter().any(|title| name[..at].trim_end() == title))
        })
        .collect()
}

/// Where the time begins in a name such as "Portal 2 2026-12-27 18-20-00 (2)".
fn stamp_at(name: &str) -> Option<usize> {
    const STAMP: usize = "2026-12-27 18-20-00".len();
    let name = match name.rsplit_once(" (") {
        Some((before, count)) if count.strip_suffix(')').is_some_and(|n| n.parse::<u8>().is_ok()) => before,
        _ => name,
    };
    let at = name.len().checked_sub(STAMP).filter(|at| name.is_char_boundary(*at))?;
    let fits = name[at..].bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 | 13 | 16 => byte == b'-',
        10 => byte == b' ',
        _ => byte.is_ascii_digit(),
    });
    fits.then_some(at)
}

/// The time at the start of a name, as one number. Steam writes "20261227182000_1".
fn moment(name: &str) -> Option<u64> {
    let digits: String = name.chars().filter(|c| !matches!(c, '-' | ' ')).take(14).collect();
    digits.parse().ok().filter(|_| digits.len() == 14 && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

fn day(moment: u64) -> Option<Date> {
    let date = moment / 1_000_000;
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    let real = (1990..2200).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    real.then_some(Date { year: year as i32, month: month as u8, day: day as u8 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;

    #[test]
    fn finds_pictures_of_this_game_only() {
        let dir = TempDir::new("own-shots");
        for name in [
            "Portal 2026-12-01 10-00-00.png",
            "Portal 2026-12-03 10-00-00 (2).png",
            "Portal 2 2026-12-02 10-00-00.png",
            "Portal 2026-12-04 10-00-00.mp4",
            "Portal notes.png",
            "é 2026-12-04 10-00-00.png",
        ] {
            std::fs::write(dir.0.join(name), "").unwrap();
        }
        let names = |titles: &[&str]| {
            let (shots, count) = newest(taken_here(&dir.0, titles).into_iter());
            assert_eq!(shots.len(), count);
            shots
                .into_iter()
                .map(|shot| shot.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&["Portal"]), ["Portal 2026-12-03 10-00-00 (2).png", "Portal 2026-12-01 10-00-00.png"]);
        assert_eq!(names(&["My game", "Portal 2"]), ["Portal 2 2026-12-02 10-00-00.png"]);
        assert_eq!(names(&["é"]).len(), 1);
        assert!(names(&["Cake"]).is_empty());
    }

    #[test]
    fn both_kinds_are_sorted_by_when_they_were_taken() {
        let paths =
            ["/s/20261202100000_1.jpg", "/o/Portal 2026-12-03 10-00-00.png", "/s/20261204100000_1.jpg", "/s/odd.jpg"];
        let (shots, _) = newest(paths.iter().map(PathBuf::from));
        let days: Vec<_> = shots.iter().map(|shot| shot.day.map(|day| (day.month, day.day))).collect();
        assert_eq!(days, [Some((12, 4)), Some((12, 3)), Some((12, 2)), None]);
        assert_eq!(day(20_261_399_000_000), None);
        let (shots, count) = newest((0..300).map(|at| format!("/s/20261204100{at:03}_1.jpg").into()));
        assert_eq!((shots.len(), count), (MOST, 300));
    }
}
