//! What was played through onlauncher and when.
//!
//! `history.jsonl` in [`data_dir`] has one session per line and only ever grows, so nothing that is
//! in it can get lost by writing to it. `playing.json` has the sessions that are still going on.
use crate::model::saved;
use crate::model::{Config, Game, Shelf, Source, data_dir};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

mod calendar;
mod record;
mod summary;
mod year;
pub use calendar::{Date, Period, time_of_day};
pub use record::{Recorder, record};
pub use summary::Summary;
pub use year::{Sitting, Year, keep_picture};

const HISTORY: &str = "history.jsonl";
const PLAYING: &str = "playing.json";

/// No computer runs one game for longer without a break, so anything above is damage.
const LONGEST: u64 = 31 * 24 * 60 * 60;
/// The year 5138.
const LATEST: u64 = 100_000_000_000;

/// Unix seconds.
pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// One time playing a game, from its start until it closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaySession {
    /// The game's id, which outlives the game in the library.
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// In order, and never empty. More than one if the computer slept in between.
    pub parts: Vec<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Unix seconds.
    pub start: u64,
    pub seconds: u64,
}

impl PlaySession {
    /// Unix seconds.
    pub fn start(&self) -> u64 {
        self.parts.first().map_or(0, |part| part.start)
    }

    /// Unix seconds.
    pub fn end(&self) -> u64 {
        self.parts.last().map_or(0, |part| part.start + part.seconds)
    }

    /// Time played, without the time the computer slept.
    pub fn seconds(&self) -> u64 {
        self.parts.iter().map(|part| part.seconds).sum()
    }

    fn makes_sense(&self) -> bool {
        !self.id.is_empty()
            && !self.parts.is_empty()
            && self.parts.iter().all(|part| part.start < LATEST && part.seconds <= LONGEST)
    }
}

/// Time played in one day, week, month or year.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Played {
    /// The first day of it.
    pub from: Date,
    pub seconds: u64,
}

/// Time spent with one game.
#[derive(Clone, Debug, PartialEq)]
pub struct Total {
    pub id: String,
    pub title: String,
    pub seconds: u64,
}

/// Everything played through onlauncher. Holds nothing about time spent in games started elsewhere.
#[derive(Clone, Debug, Default)]
pub struct History {
    /// Oldest first.
    sessions: Vec<PlaySession>,
    /// Day, place in `sessions`, and the seconds of that session on that day. Oldest first. Days start at 05:00.
    days: Vec<(i64, usize, u64)>,
}

impl History {
    /// Reads the files, including the games that run right now. Lines that make no sense are skipped.
    pub fn load() -> Self {
        Self::load_from(&data_dir())
    }

    pub(crate) fn load_from(dir: &Path) -> Self {
        // In this order, a session that moves from one file to the other meanwhile is not missed.
        let playing = read_playing(dir);
        let done = fs::read(dir.join(HISTORY)).unwrap_or_default();
        let done = done.split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice(line).ok());
        Self::of(done.chain(playing))
    }

    /// Made of these sessions, for tests and for showing examples.
    pub fn of(sessions: impl IntoIterator<Item = PlaySession>) -> Self {
        Self::new(sessions, calendar::evening)
    }

    fn new(sessions: impl IntoIterator<Item = PlaySession>, clock: calendar::Clock) -> Self {
        // After a crash the same session can be there twice, once cut short.
        let mut different: BTreeMap<(u64, String), PlaySession> = BTreeMap::new();
        for session in sessions.into_iter().filter(PlaySession::makes_sense) {
            let known = different.entry((session.start(), session.id.clone())).or_insert_with(|| session.clone());
            if session.seconds() > known.seconds() {
                *known = session;
            }
        }
        let sessions: Vec<_> = different.into_values().collect();
        let mut days = vec![];
        for (at, session) in sessions.iter().enumerate() {
            for part in &session.parts {
                let parts = calendar::by_day(part.start, part.seconds, clock);
                days.extend(parts.into_iter().map(|(day, seconds)| (day, at, seconds)));
            }
        }
        days.sort_unstable();
        Self { sessions, days }
    }

    /// The same history with the sessions of these games counted for others, by id. For copies of one game that
    /// are shown together; the files stay as they are.
    pub fn under(&self, ids: &HashMap<String, String>) -> Self {
        let mut history = self.clone();
        for session in &mut history.sessions {
            if let Some(id) = ids.get(&session.id) {
                session.id.clone_from(id);
            }
        }
        history
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// The first day on which anything was played.
    pub fn first_day(&self) -> Option<Date> {
        self.days.first().map(|(day, ..)| Date::from_number(*day))
    }

    // ---- One game ----

    /// Newest first.
    pub fn sessions(&self, id: &str) -> Vec<&PlaySession> {
        self.sessions.iter().rev().filter(|session| session.id == id).collect()
    }

    /// Seconds played through onlauncher. To show how long a game was played, use
    /// [`Game::playtime`], which prefers what the store knows.
    pub fn seconds(&self, id: &str) -> u64 {
        self.sessions(id).iter().map(|session| session.seconds()).sum()
    }

    /// Unix seconds.
    pub fn last_played(&self, id: &str) -> Option<u64> {
        self.sessions(id).iter().map(|session| session.end()).max()
    }

    /// Gives playtime and last played to games whose store does not know them. What a store counted
    /// includes these sessions already, so the two are never added together.
    pub fn fill(&self, games: &mut [Game]) {
        let mut known: HashMap<&str, (u64, u64)> = HashMap::new();
        for session in &self.sessions {
            let (seconds, last) = known.entry(&session.id).or_default();
            *seconds += session.seconds();
            *last = session.end().max(*last);
        }
        for game in games {
            let Some(&(seconds, last)) = known.get(game.id.as_str()) else { continue };
            let steam = game.source == Source::Steam;
            // Other launchers write 0 for games they do not count.
            if game.playtime.is_none() || game.playtime == Some(0) && !steam {
                game.playtime = Some((seconds / 60).try_into().unwrap_or(u32::MAX));
            }
            if game.last_played.is_none() || !steam {
                game.last_played = game.last_played.max(Some(last));
            }
        }
    }

    // ---- All games ----

    /// Time played in each of the last `count` periods, oldest first. The last one contains `today`.
    /// Periods without any play are there too.
    pub fn per(&self, period: Period, count: usize, today: Date) -> Vec<Played> {
        let mut from = today.start_of(period);
        let mut until = today;
        let mut played = Vec::with_capacity(count);
        for _ in 0..count {
            let seconds = self.between(from, until).iter().map(|(_, _, seconds)| seconds).sum();
            played.push(Played { from, seconds });
            until = from.plus(-1);
            from = from.period_before(period);
        }
        played.reverse();
        played
    }

    /// Time per game from one day to another, both included. Longest first.
    pub fn most_played(&self, from: Date, to: Date) -> Vec<Total> {
        let mut totals: BTreeMap<&str, Total> = BTreeMap::new();
        for &(_, at, seconds) in self.between(from, to) {
            let PlaySession { id, title, .. } = &self.sessions[at];
            let total = totals.entry(id).or_insert_with(|| Total { id: id.clone(), title: String::new(), seconds: 0 });
            total.seconds += seconds;
            // The newest title, should it have changed.
            total.title.clone_from(title);
        }
        let mut totals: Vec<_> = totals.into_values().collect();
        totals.sort_by_key(|total| Reverse(total.seconds));
        totals
    }

    pub fn longest(&self) -> Option<&PlaySession> {
        self.sessions.iter().max_by_key(|session| session.seconds())
    }

    fn between(&self, from: Date, to: Date) -> &[(i64, usize, u64)] {
        let start = self.days.partition_point(|(day, ..)| *day < from.number());
        let end = self.days.partition_point(|(day, ..)| *day <= to.number());
        self.days.get(start..end).unwrap_or_default()
    }
}

/// How many of these games are on each shelf.
pub fn shelf_counts(games: &[Game], config: &Config) -> [(Shelf, usize); 4] {
    [Shelf::None, Shelf::Backlog, Shelf::Playing, Shelf::Finished].map(|shelf| {
        let on = |game: &&Game| config.shelves.get(&game.id).copied().unwrap_or_default() == shelf;
        (shelf, games.iter().filter(on).count())
    })
}

fn read_playing(dir: &Path) -> Vec<PlaySession> {
    let list: Vec<Value> = saved::load(&dir.join(PLAYING), None);
    list.into_iter().filter_map(|session| serde_json::from_value(session).ok()).collect()
}

fn append(path: &Path, sessions: &[PlaySession]) -> std::io::Result<()> {
    if sessions.is_empty() {
        return Ok(());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    let mut lines = vec![];
    // Half a line, left behind by a power cut, must not take the next one with it.
    if file.metadata()?.len() > 0 {
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            lines.push(b'\n');
        }
    }
    for session in sessions {
        serde_json::to_writer(&mut lines, session)?;
        lines.push(b'\n');
    }
    file.write_all(&lines)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, game};

    const DAY: u64 = 86_400;
    /// A Wednesday, 6 January 2027.
    const TODAY: Date = Date { year: 2027, month: 1, day: 6 };

    /// Starts so many days before today, at this hour.
    fn session(id: &str, ago: u64, hour: u64, minutes: u64) -> PlaySession {
        let start = (TODAY.number() as u64 - ago) * DAY + hour * 3600;
        PlaySession { id: id.into(), title: id.to_uppercase(), parts: vec![Part { start, seconds: minutes * 60 }] }
    }

    fn history(sessions: &[PlaySession]) -> History {
        History::new(sessions.iter().cloned(), |time| time as i64)
    }

    #[test]
    fn a_damaged_line_costs_only_itself() {
        let dir = TempDir::new("history-damaged");
        let path = dir.0.join(HISTORY);
        append(&path, &[session("a", 3, 1, 10)]).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend(b"\xff\0\0 nonsense\n{\"id\":\"b\",\"parts\":[]}\n");
        bytes.extend(b"{\"id\":\"c\",\"parts\":[{\"start\":1,\"seconds\":99999999999}]}\n{\"id\":\"d\",\"par");
        fs::write(&path, &bytes).unwrap();
        append(&path, &[session("e", 1, 1, 10)]).unwrap();
        let ids: Vec<_> = History::load_from(&dir.0).sessions.into_iter().map(|session| session.id).collect();
        assert_eq!(ids, ["a", "e"]);
        assert!(fs::read(&path).unwrap().starts_with(&bytes), "nothing is ever taken out");
        assert!(History::load_from(&dir.0.join("missing")).is_empty());
    }

    #[test]
    fn knows_one_game() {
        let short = session("a", 2, 20, 30);
        let history = history(&[session("a", 1, 10, 60), session("b", 1, 12, 5), session("a", 2, 20, 45), short]);
        let starts: Vec<_> = history.sessions("a").iter().map(|session| session.seconds() / 60).collect();
        assert_eq!(starts, [60, 45], "newest first, and the one cut short is the same one");
        assert_eq!(history.seconds("a"), 105 * 60);
        assert_eq!(history.last_played("a"), Some(session("a", 1, 10, 60).end()));
        assert_eq!(history.seconds("c"), 0);
        assert_eq!(history.longest().map(|session| session.seconds()), Some(3600));
    }

    #[test]
    fn counts_copies_for_their_entry() {
        let history = history(&[session("a", 1, 10, 60), session("b", 1, 12, 5)]);
        let both = history.under(&[("b".into(), "a".into())].into());
        assert_eq!((both.seconds("a"), both.seconds("b"), history.seconds("b")), (65 * 60, 0, 300));
    }

    #[test]
    fn counts_every_period() {
        // Half of the first is on Sunday, and half of the second in the year before.
        let history = history(&[session("a", 3, 23, 120), session("b", 6, 23, 120), session("a", 0, 1, 30)]);
        let minutes = |period, count| -> Vec<_> {
            history.per(period, count, TODAY).iter().map(|played| played.seconds / 60).collect()
        };
        assert_eq!(minutes(Period::Day, 7), [60, 60, 0, 60, 60, 0, 30]);
        assert_eq!(minutes(Period::Week, 3), [0, 180, 90]);
        assert_eq!(minutes(Period::Month, 2), [60, 210]);
        assert_eq!(minutes(Period::Year, 2), [60, 210]);
        assert_eq!(history.per(Period::Week, 1, TODAY)[0].from, TODAY.plus(-2));
        assert!(history.per(Period::Day, 0, TODAY).is_empty());
    }

    #[test]
    fn finds_the_most_played() {
        let history = history(&[session("a", 40, 1, 500), session("a", 1, 1, 10), session("b", 1, 3, 20)]);
        let ids = |from: i64| -> Vec<_> {
            history
                .most_played(TODAY.plus(-from), TODAY)
                .into_iter()
                .map(|total| (total.title, total.seconds / 60))
                .collect()
        };
        assert_eq!(ids(6), [("B".into(), 20), ("A".into(), 10)]);
        assert_eq!(ids(60), [("A".into(), 510), ("B".into(), 20)]);
        assert!(history.most_played(TODAY, TODAY.plus(-9)).is_empty());
        assert_eq!((history.first_day(), History::default().first_day()), (Some(TODAY.plus(-40)), None));
    }

    #[test]
    fn never_adds_to_what_a_store_counted() {
        let history = history(&["a", "b", "c", "d", "e"].map(|id| session(id, 1, 1, 90)));
        let last = history.last_played("a");
        let mut games = ["a", "b", "c", "d", "e", "f"].map(game);
        (games[1].source, games[1].playtime, games[1].last_played) = (Source::Steam, Some(700), Some(5));
        (games[2].source, games[2].playtime) = (Source::Steam, Some(0));
        (games[3].source, games[3].playtime, games[3].last_played) = (Source::Epic, Some(20), Some(5));
        (games[4].source, games[4].playtime) = (Source::Lutris, Some(0));
        for _ in 0..2 {
            history.fill(&mut games);
            let known: Vec<_> = games.iter().map(|game| (game.playtime, game.last_played)).collect();
            assert_eq!(known[0], (Some(90), last));
            assert_eq!(known[1], (Some(700), Some(5)));
            assert_eq!(known[2], (Some(0), last));
            assert_eq!(known[3], (Some(20), last));
            assert_eq!(known[4], (Some(90), last));
            assert_eq!(known[5], (None, None));
        }
    }

    #[test]
    fn counts_shelves() {
        let mut config = Config::default();
        for (id, shelf) in
            [("a", Shelf::Finished), ("b", Shelf::Finished), ("gone", Shelf::Finished), ("c", Shelf::Backlog)]
        {
            config.put_on(id, shelf, 1);
        }
        let counts = shelf_counts(&["a", "b", "c", "d"].map(game), &config);
        assert_eq!(counts.map(|(_, count)| count), [1, 1, 0, 2]);
    }
}
