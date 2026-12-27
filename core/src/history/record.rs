//! Measures how long a game is played, and writes it down while it runs.
use super::{Part, PlaySession, append, now, read_playing};
use crate::model::{Game, data_dir, saved};
use crate::play::{Stage, TOO_SHORT};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// The most that a crash or a power cut can cost.
const SAVE: Duration = Duration::from_secs(60);
/// A longer time between two looks means that the computer slept or its clock was changed.
const GAP: Duration = Duration::from_secs(90);
/// The start of 2020. A computer without a battery for its clock wakes up long before that.
const SANE: u64 = 1_577_836_800;

/// Writes down one game from its start to its end. Dropping it ends the session.
pub struct Recorder {
    journal: Arc<Journal>,
    id: String,
    title: String,
    meter: Meter,
    begun: Instant,
    saved: Option<Duration>,
    over: bool,
}

/// Starts a session for a game that was just launched. None if one is still being written for it.
pub fn record(game: &Game) -> Option<Recorder> {
    static JOURNAL: OnceLock<Arc<Journal>> = OnceLock::new();
    Recorder::new(JOURNAL.get_or_init(|| Arc::new(Journal::open(data_dir()))).clone(), game)
}

impl Recorder {
    fn new(journal: Arc<Journal>, game: &Game) -> Option<Self> {
        let (id, title) = (game.id.clone(), game.title.clone());
        let free = journal.enter(&id);
        free.then(|| Self {
            journal,
            id,
            title,
            meter: Meter::default(),
            begun: Instant::now(),
            saved: None,
            over: false,
        })
    }

    /// Takes in what [`Session::look`](crate::play::Session::look) said, right after it did. Everything
    /// is on disk once this returns from the last one.
    pub fn see(&mut self, stage: Stage) {
        self.see_at(stage, self.begun.elapsed(), now());
    }

    fn see_at(&mut self, stage: Stage, at: Duration, wall: u64) {
        match stage {
            Stage::Starting | Stage::Slow | Stage::Asking => {}
            Stage::Running => {
                self.meter.tick(at, wall);
                let due = self.saved.is_none_or(|saved| at.saturating_sub(saved) >= SAVE);
                if due && let Some(session) = self.session() {
                    self.saved = Some(at);
                    self.journal.keep(session);
                }
            }
            Stage::Ended(ran) => {
                // Waiting for a game to come back is no time played.
                self.meter.trim(ran);
                self.finish();
            }
            Stage::Missing | Stage::Unknown => self.finish(),
        }
    }

    /// None as long as it is too short to count.
    fn session(&self) -> Option<PlaySession> {
        let parts = self.meter.parts.iter().map(|(start, time)| Part { start: *start, seconds: time.as_secs() });
        (self.meter.total() >= TOO_SHORT).then(|| PlaySession {
            id: self.id.clone(),
            title: self.title.clone(),
            parts: parts.collect(),
        })
    }

    fn finish(&mut self) {
        if !std::mem::replace(&mut self.over, true) {
            self.journal.leave(&self.id, self.session());
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Counts with a clock that nobody can change, and only takes the starts from the one on the wall.
#[derive(Debug, Default)]
struct Meter {
    /// When each stretch without a break began, and how long it is.
    parts: Vec<(u64, Duration)>,
    last: Option<Duration>,
}

impl Meter {
    fn tick(&mut self, at: Duration, wall: u64) {
        let step = self.last.map_or(Duration::ZERO, |last| at.saturating_sub(last));
        self.last = Some(at);
        let before = self.parts.iter().rev().nth(1).map_or(0, |(start, time)| start + time.as_secs());
        let Some((start, time)) = self.parts.last_mut() else {
            self.parts.push((wall, Duration::ZERO));
            return;
        };
        if step <= GAP {
            *time += step;
        }
        let expected = *start + time.as_secs();
        if wall > expected + GAP.as_secs() && *start >= SANE {
            // It slept. The clock used here stands still meanwhile on some systems and not on others.
            self.parts.push((wall, Duration::ZERO));
        } else if wall.abs_diff(expected) > GAP.as_secs() {
            // The clock was wrong until now.
            *start = wall.saturating_sub(time.as_secs()).max(before);
        }
    }

    fn total(&self) -> Duration {
        self.parts.iter().map(|(_, time)| *time).sum()
    }

    fn trim(&mut self, most: Duration) {
        let mut extra = self.total().saturating_sub(most);
        for (_, time) in self.parts.iter_mut().rev() {
            let cut = extra.min(*time);
            *time -= cut;
            extra -= cut;
        }
    }
}

/// The two files that sessions are kept in.
struct Journal {
    dir: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Games that run, with their sessions once those are long enough.
    live: BTreeMap<String, Option<PlaySession>>,
    /// Ended, but not in the history yet.
    over: Vec<PlaySession>,
}

impl Journal {
    /// Sessions that a crash cut short are found here and go to the history with the next write.
    fn open(dir: PathBuf) -> Self {
        let over = read_playing(&dir);
        Self { dir, state: Mutex::new(State { over, ..State::default() }) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn enter(&self, id: &str) -> bool {
        let mut state = self.state();
        let free = !state.live.contains_key(id);
        if free {
            state.live.insert(id.to_owned(), None);
        }
        free
    }

    fn keep(&self, session: PlaySession) {
        let mut state = self.state();
        state.live.insert(session.id.clone(), Some(session));
        self.write(&mut state);
    }

    fn leave(&self, id: &str, session: Option<PlaySession>) {
        let mut state = self.state();
        let kept = state.live.remove(id).flatten().is_some();
        if kept || session.is_some() {
            state.over.extend(session);
            self.write(&mut state);
        }
    }

    /// What cannot be written now, such as on a full disk, is tried again the next time.
    fn write(&self, state: &mut State) {
        if fs::create_dir_all(&self.dir).is_ok() && append(&self.dir.join(super::HISTORY), &state.over).is_ok() {
            state.over.clear();
        }
        let path = self.dir.join(super::PLAYING);
        let unfinished: Vec<_> = state.live.values().flatten().chain(&state.over).collect();
        if unfinished.is_empty() {
            saved::remove(&path);
        } else if let Ok(list) = unfinished.into_iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>() {
            let _ = saved::save(&path, &list);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{HISTORY, History, PLAYING, tests::game};
    use super::*;
    use crate::emulators::host::TempDir;

    const NOON: u64 = 1_800_000_000;

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn parts(meter: &Meter) -> Vec<(u64, u64)> {
        meter.parts.iter().map(|(start, time)| (*start, time.as_secs())).collect()
    }

    fn play(recorder: &mut Recorder, from: u64, to: u64) {
        (from..=to).for_each(|second| recorder.see_at(Stage::Running, at(second), NOON + second));
    }

    #[test]
    fn sleep_is_not_played() {
        // On Linux the clock stops meanwhile, on Windows it goes on.
        for asleep in [0, 30_000] {
            let mut meter = Meter::default();
            (0..=100).for_each(|second| meter.tick(at(second), NOON + second));
            (101..=150).for_each(|second| meter.tick(at(second + asleep), NOON + second + 30_000));
            let (first, second) = (meter.parts[0], meter.parts[1]);
            assert_eq!((meter.parts.len(), first.0, second.0), (2, NOON, NOON + 30_101));
            assert!((149..=150).contains(&meter.total().as_secs()), "{meter:?}");
        }
    }

    #[test]
    fn a_changed_clock_changes_no_length() {
        // It woke up in 1970 and is set right a little later.
        let mut meter = Meter::default();
        (0..=100).for_each(|second| meter.tick(at(second), 50 + second));
        (101..=200).for_each(|second| meter.tick(at(second), NOON + second));
        assert_eq!(parts(&meter), [(NOON, 200)]);

        let mut meter = Meter::default();
        (0..=100).for_each(|second| meter.tick(at(second), NOON + 86_400 + second));
        (101..=200).for_each(|second| meter.tick(at(second), NOON + second));
        assert_eq!(parts(&meter), [(NOON, 200)]);

        // A year ahead for a moment. What was before that keeps its place.
        let mut meter = Meter::default();
        (0..=100).for_each(|second| meter.tick(at(second), NOON + second));
        (101..=110).for_each(|second| meter.tick(at(second), NOON + 31_536_000 + second));
        (111..=200).for_each(|second| meter.tick(at(second), NOON + second));
        assert_eq!(meter.parts[0].0, NOON);
        assert!(meter.parts[1].0.abs_diff(NOON + 100) <= 1 && (199..=200).contains(&meter.total().as_secs()));
    }

    #[test]
    fn writes_a_session_that_ended() {
        let dir = TempDir::new("record-ended");
        let journal = Arc::new(Journal::open(dir.0.clone()));
        let mut recorder = Recorder::new(journal.clone(), &game("rom:cake")).unwrap();
        assert!(Recorder::new(journal.clone(), &game("rom:cake")).is_none(), "it is recorded already");
        recorder.see_at(Stage::Starting, at(0), NOON - 9);
        play(&mut recorder, 0, 603);
        recorder.see_at(Stage::Ended(at(600)), at(603), NOON + 603);
        // On disk before anybody is told that the game is over.
        let history = History::load_from(&dir.0);
        assert_eq!(history.sessions("rom:cake").len(), 1);
        assert_eq!(history.sessions("rom:cake")[0].parts, [Part { start: NOON, seconds: 600 }]);
        assert!(!dir.0.join(PLAYING).exists());
        drop(recorder);
        assert_eq!(fs::read_to_string(dir.0.join(HISTORY)).unwrap().lines().count(), 1);
        assert!(Recorder::new(journal, &game("rom:cake")).is_some());
    }

    #[test]
    fn what_never_really_ran_does_not_count() {
        let dir = TempDir::new("record-short");
        let journal = Arc::new(Journal::open(dir.0.clone()));
        for end in [Stage::Missing, Stage::Unknown] {
            let mut recorder = Recorder::new(journal.clone(), &game("a")).unwrap();
            recorder.see_at(Stage::Slow, at(50), NOON);
            recorder.see_at(end, at(1200), NOON + 1200);
        }
        // Closed after five seconds, and noticed after another twelve.
        let mut recorder = Recorder::new(journal.clone(), &game("a")).unwrap();
        play(&mut recorder, 0, 17);
        recorder.see_at(Stage::Ended(at(5)), at(17), NOON + 17);
        assert!(History::load_from(&dir.0).is_empty());
        assert_eq!(dir.0.read_dir().unwrap().count(), 0);
    }

    #[test]
    fn a_crash_costs_a_minute_at_most() {
        let dir = TempDir::new("record-crash");
        let mut recorder = Recorder::new(Arc::new(Journal::open(dir.0.clone())), &game("a")).unwrap();
        play(&mut recorder, 0, 5000);
        // As if the power went out.
        std::mem::forget(recorder);
        let known =
            |dir: &TempDir| History::load_from(&dir.0).sessions("a").iter().map(|s| s.seconds()).collect::<Vec<_>>();
        let before = known(&dir);
        assert!(before.len() == 1 && before[0] > 4940, "{before:?}");

        let journal = Arc::new(Journal::open(dir.0.clone()));
        let mut other = Recorder::new(journal, &game("b")).unwrap();
        play(&mut other, 0, 20);
        assert_eq!(known(&dir), before);
        assert_eq!(History::load_from(&dir.0).sessions("b").len(), 1);
        drop(other);
        assert_eq!(fs::read_to_string(dir.0.join(HISTORY)).unwrap().lines().count(), 2);
    }

    #[test]
    fn two_games_at_once_keep_out_of_each_others_way() {
        let dir = TempDir::new("record-two");
        let journal = Arc::new(Journal::open(dir.0.clone()));
        let mut one = Recorder::new(journal.clone(), &game("a")).unwrap();
        let mut two = Recorder::new(journal, &game("b")).unwrap();
        play(&mut one, 0, 30);
        play(&mut two, 0, 40);
        drop(one);
        let history = History::load_from(&dir.0);
        assert_eq!((history.sessions("a")[0].seconds(), history.sessions("b").len()), (30, 1));
        assert!(dir.0.join(PLAYING).exists());
    }

    #[test]
    fn a_session_that_cannot_be_written_waits() {
        let dir = TempDir::new("record-full");
        // Nothing can be appended to a folder.
        fs::create_dir(dir.0.join(HISTORY)).unwrap();
        let journal = Arc::new(Journal::open(dir.0.clone()));
        play(&mut Recorder::new(journal.clone(), &game("a")).unwrap(), 0, 30);
        assert_eq!(History::load_from(&dir.0).sessions("a").len(), 1);
        fs::remove_dir(dir.0.join(HISTORY)).unwrap();
        play(&mut Recorder::new(journal, &game("b")).unwrap(), 0, 30);
        assert_eq!(fs::read_to_string(dir.0.join(HISTORY)).unwrap().lines().count(), 2);
        assert!(!dir.0.join(PLAYING).exists());
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = TempDir::new("record-damaged");
        dir.file(PLAYING, b"[{\"id\":");
        let journal = Arc::new(Journal::open(dir.0.clone()));
        play(&mut Recorder::new(journal, &game("a")).unwrap(), 0, 30);
        assert_eq!(fs::read(dir.0.join("playing.broken-1.json")).unwrap(), b"[{\"id\":");
        assert_eq!(History::load_from(&dir.0).sessions("a").len(), 1);
    }

    #[test]
    fn a_crash_and_damage_cost_no_more_than_a_minute() {
        let dir = TempDir::new("record-both");
        let journal = Journal::open(dir.0.clone());
        let session =
            |seconds| PlaySession { id: "a".into(), title: "A".into(), parts: vec![Part { start: NOON, seconds }] };
        journal.keep(session(600));
        journal.keep(session(660));
        fs::write(dir.0.join(PLAYING), "[{\"id\":").unwrap();
        // The next start.
        assert_eq!(Journal::open(dir.0.clone()).state().over, [session(600)]);
        assert_eq!(History::load_from(&dir.0).seconds("a"), 600);
    }
}
