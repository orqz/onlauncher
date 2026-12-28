//! Who is online and what they play, from services that officially allow it.
//!
//! Every service is a [`Source`] and ends up in the same list of [`Friend`]s.
use crate::meta::{download_to, prune, saved_image, touch};
use crate::model::{Check, Config, data_dir};
use crate::steam_web::Trouble;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

mod discord;
mod steam;

pub use discord::{RichPresence, Shown, check_discord, discord_preview, discord_ready};

/// Room for several thousand pictures.
const DISK_LIMIT: u64 = 64 << 20;
/// Pictures fetched after one answer. The rest follow with the next ones.
const NEW_FACES: usize = 48;
const FACES_AT_ONCE: usize = 6;
const LONGEST_PAUSE: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Service {
    Steam,
}

impl Service {
    pub fn label(self) -> &'static str {
        match self {
            Service::Steam => "Steam",
        }
    }
}

/// In the order friends are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Online,
    Away,
    Busy,
    /// Also when the friend keeps it private.
    #[default]
    Offline,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Online => "Online",
            Status::Away => "Away",
            Status::Busy => "Busy",
            Status::Offline => "Offline",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub title: String,
    /// None for games Steam does not know, such as shortcuts.
    pub steam_appid: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Friend {
    /// Stable between updates, e.g. `steam:123`.
    pub id: String,
    pub name: String,
    pub avatar: Option<PathBuf>,
    pub status: Status,
    pub playing: Option<Playing>,
    /// Where the status and the game come from.
    pub service: Service,
    /// Filled in as `avatar` once downloaded.
    pub avatar_url: String,
}

/// The whole list, replacing the one before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    /// People in a game first, then by status and name.
    pub friends: Vec<Friend>,
    /// One sentence to show when a service has trouble.
    pub problem: Option<String>,
}

trait Source: Send {
    fn poll(&mut self) -> Result<Vec<Friend>, Trouble>;
    fn pause(&self) -> Duration;
}

/// Asks Steam whether it accepts the key and shows the friends of the profile. Blocking.
pub fn check_steam(config: &Config) -> Check {
    steam::check(config)
}

/// Asks the services regularly, on a thread of its own.
pub struct Watcher {
    control: Arc<Control>,
    updates: Mutex<mpsc::Receiver<Update>>,
}

impl Watcher {
    /// None until at least one service is set up. Starts out paused.
    /// Make a new one when the settings change.
    pub fn new(config: &Config) -> Option<Self> {
        let steam = steam::Steam::new(config).map(|steam| Box::new(steam) as Box<dyn Source>);
        let sources: Vec<_> = steam.into_iter().map(Schedule::new).collect();
        if sources.is_empty() {
            return None;
        }
        let control = Arc::new(Control::default());
        let (tx, rx) = mpsc::channel();
        let theirs = control.clone();
        thread::spawn(move || watch(sources, &theirs, &tx));
        Some(Self { control, updates: Mutex::new(rx) })
    }

    /// Only pass true while the window is focused and no game runs.
    /// Coming back refreshes the list at once if it is due.
    pub fn set_active(&self, active: bool) {
        self.control.lock().active = active;
        self.control.changed.notify_one();
    }

    /// The latest list if there is a new one. Never blocks.
    pub fn take(&self) -> Option<Update> {
        self.updates.lock().ok()?.try_iter().last()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.control.lock().closed = true;
        self.control.changed.notify_one();
    }
}

#[derive(Default)]
struct Control {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    active: bool,
    closed: bool,
}

impl Control {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn is_active(&self) -> bool {
        let state = self.lock();
        state.active && !state.closed
    }

    /// Returns true once `due` has come and polling is allowed, false when closed. Without `due` it waits for the end.
    fn wait(&self, due: Option<Instant>) -> bool {
        let mut state = self.lock();
        loop {
            if state.closed {
                return false;
            }
            let left = due.map(|due| due.saturating_duration_since(Instant::now()));
            state = match left.filter(|_| state.active) {
                Some(left) if left.is_zero() => return true,
                Some(left) => match self.changed.wait_timeout(state, left) {
                    Ok((state, _)) => state,
                    Err(broken) => broken.into_inner().0,
                },
                None => self.changed.wait(state).unwrap_or_else(|broken| broken.into_inner()),
            };
        }
    }
}

struct Schedule {
    source: Box<dyn Source>,
    /// None after lasting trouble.
    due: Option<Instant>,
    failures: u32,
    friends: Vec<Friend>,
    problem: Option<String>,
}

impl Schedule {
    fn new(source: Box<dyn Source>) -> Self {
        Self { source, due: Some(Instant::now()), failures: 0, friends: Vec::new(), problem: None }
    }

    fn poll(&mut self) {
        match self.source.poll() {
            Ok(friends) => {
                self.friends = friends;
                self.problem = None;
                self.failures = 0;
            }
            Err(Trouble::Passing(problem)) => {
                self.problem = Some(problem);
                self.failures += 1;
                // One lost answer is not worth a message.
                if self.failures > 2 {
                    self.friends.clear();
                }
            }
            Err(Trouble::Lasting(problem)) => {
                self.problem = Some(problem);
                self.friends.clear();
                self.due = None;
                return;
            }
        }
        self.due = Some(Instant::now() + backed_off(self.source.pause(), self.failures));
    }
}

/// Doubles the pause with every failure in a row.
fn backed_off(pause: Duration, failures: u32) -> Duration {
    let longer = pause.saturating_mul(2u32.saturating_pow(failures));
    longer.min(LONGEST_PAUSE.max(pause))
}

fn sort(friends: &mut [Friend]) {
    friends.sort_by_cached_key(|f| (f.playing.is_none(), f.status, f.name.to_lowercase(), f.id.clone()));
}

fn watch(mut sources: Vec<Schedule>, control: &Control, updates: &mpsc::Sender<Update>) {
    loop {
        let due = sources.iter().filter_map(|source| source.due).min();
        if !control.wait(due) {
            return;
        }
        let now = Instant::now();
        for source in sources.iter_mut().filter(|s| s.due.is_some_and(|due| due <= now)) {
            source.poll();
        }
        let mut friends: Vec<_> = sources.iter().flat_map(|source| source.friends.clone()).collect();
        sort(&mut friends);
        let mut update = Update { friends, problem: sources.iter().find_map(|source| source.problem.clone()) };
        let missing = saved_faces(&mut update.friends);
        if updates.send(update.clone()).is_err() {
            return;
        }
        if fetch_faces(&missing, control) {
            saved_faces(&mut update.friends);
            if updates.send(update).is_err() {
                return;
            }
        }
    }
}

fn faces_dir() -> PathBuf {
    data_dir().join("cache/faces")
}

/// Fills in the pictures already on disk and returns the addresses of the others.
fn saved_faces(friends: &mut [Friend]) -> Vec<String> {
    let dir = faces_dir();
    let mut missing = Vec::new();
    for friend in friends {
        friend.avatar = saved_image(&dir, &friend.avatar_url);
        match &friend.avatar {
            Some(path) => touch(path),
            None if friend.avatar_url.is_empty() => {}
            None => missing.push(friend.avatar_url.clone()),
        }
    }
    missing
}

fn fetch_faces(urls: &[String], control: &Control) -> bool {
    let mut any = false;
    for some in urls[..urls.len().min(NEW_FACES)].chunks(FACES_AT_ONCE) {
        if !control.is_active() {
            break;
        }
        let wanted: Vec<_> = some.iter().map(|url| vec![url.clone()]).collect();
        any |= download_to(&faces_dir(), &wanted).iter().any(Option::is_some);
    }
    if any {
        prune(&faces_dir(), DISK_LIMIT);
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    fn friend(id: &str, name: &str, status: Status, game: Option<&str>) -> Friend {
        Friend {
            id: id.into(),
            name: name.into(),
            avatar: None,
            status,
            playing: game.map(|title| Playing { title: title.into(), steam_appid: None }),
            service: Service::Steam,
            avatar_url: String::new(),
        }
    }

    #[test]
    fn people_in_a_game_come_first() {
        let mut friends = vec![
            friend("steam:1", "zoe", Status::Offline, None),
            friend("steam:2", "Bo", Status::Online, None),
            friend("steam:3", "ada", Status::Online, None),
            friend("steam:4", "Max", Status::Away, Some("Chess")),
        ];
        sort(&mut friends);
        let names: Vec<_> = friends.into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Max", "ada", "Bo", "zoe"]);
    }

    #[test]
    fn pauses_grow_with_failures() {
        let minute = Duration::from_secs(60);
        assert_eq!(backed_off(minute, 0), minute);
        assert_eq!(backed_off(minute, 2), 4 * minute);
        assert_eq!(backed_off(minute, 99), LONGEST_PAUSE);
    }

    struct Script(Vec<Result<Vec<Friend>, Trouble>>);

    impl Source for Script {
        fn poll(&mut self) -> Result<Vec<Friend>, Trouble> {
            self.0.remove(0)
        }

        fn pause(&self) -> Duration {
            Duration::from_secs(60)
        }
    }

    #[test]
    fn trouble_keeps_the_list_for_a_while() {
        let passing = || Err(Trouble::Passing("Busy.".into()));
        let list = vec![friend("steam:1", "Ada", Status::Online, None)];
        let lasting = Err(Trouble::Lasting("Wrong key.".into()));
        let script = Script(vec![Ok(list), passing(), passing(), passing(), lasting]);
        let mut schedule = Schedule::new(Box::new(script));
        let mut seen = Vec::new();
        for _ in 0..5 {
            schedule.poll();
            seen.push((schedule.friends.len(), schedule.problem.is_some(), schedule.due.is_some()));
        }
        let [good, late, gone, off] = [(1, false, true), (1, true, true), (0, true, true), (0, true, false)];
        assert_eq!(seen, [good, late, late, gone, off]);
    }

    #[test]
    fn nothing_is_asked_while_paused() {
        let control = Arc::new(Control::default());
        let (tx, rx) = mpsc::channel();
        let theirs = control.clone();
        let waiting = thread::spawn(move || {
            while theirs.wait(Some(Instant::now())) {
                theirs.lock().active = false;
                let _ = tx.send(());
            }
        });
        let short = Duration::from_millis(50);
        assert!(rx.recv_timeout(short).is_err());
        control.lock().active = true;
        control.changed.notify_one();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(rx.recv_timeout(short).is_err());
        control.lock().closed = true;
        control.changed.notify_one();
        waiting.join().unwrap();
    }
}
