//! Follows a start on Linux from Play until the game has a window, with the progress that Steam reports.
use super::desk::Desk;
use super::hyprland::Hyprland;
use super::start::{Start, Wait};
use super::steam::{Logs, Progress, Step};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const LOOK: Duration = Duration::from_millis(100);
/// Steam closes its small window by itself about this long after the game was started.
const LINGER: Duration = Duration::from_secs(10);
/// Windows that Steam still shows this long after the game appeared belong to the user.
const ENOUGH: Duration = Duration::from_secs(60);
/// After this long without news from Steam the start is no longer followed, unless Steam said that it works.
const SILENCE: Duration = Duration::from_secs(20 * 60);
/// Counts the starts, as only the latest one is followed.
static LATEST: AtomicU32 = AtomicU32::new(0);

/// Call this right before the game is started. `steam` is its number there, and `cold` is whether Steam still has to
/// start.
pub fn follow(steam: Option<u32>, cold: bool, start: &Start) {
    let turn = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
    let steam = steam.and_then(|id| Steam::new(id, cold));
    // Listening has to start before a window can open.
    let desk = Hyprland::find().and_then(|desktop| Desk::new(desktop, steam.as_ref().map(|it| it.id), start.clone()));
    if steam.is_none() && desk.is_none() {
        return;
    }
    start.follow(steam.is_some(), desk.is_some());
    let start = start.clone();
    let follower = std::thread::Builder::new().name("start".into());
    let _ = follower.spawn(move || {
        watch(turn, desk, steam, &start);
        start.stop_looking();
    });
}

fn watch(turn: u32, mut desk: Option<Desk>, mut steam: Option<Steam>, start: &Start) {
    let begun = Instant::now();
    let mut ended = None;
    loop {
        // The next start takes over the windows that are hidden now.
        if LATEST.load(Ordering::Relaxed) != turn {
            if let Some(desk) = desk {
                desk.release();
            }
            return;
        }
        let now = begun.elapsed();
        if let Some(steam) = &mut steam {
            steam.look(now, desk.as_mut(), start);
        }
        match &mut desk {
            Some(desk) => {
                if !desk.look(now) {
                    return;
                }
            }
            None => std::thread::sleep(LOOK),
        }
        let started = steam.as_ref().and_then(|steam| steam.progress.started(now));
        let handed_over = match &desk {
            Some(desk) => {
                started.is_none_or(|ago| ago >= LINGER) && desk.is_settled(now)
                    || desk.given(now).is_some_and(|ago| ago >= ENOUGH)
            }
            None => started.is_some_and(|ago| ago >= LINGER),
        };
        if start.is_over() {
            ended.get_or_insert(now);
        }
        // After a short game Steam's small window is still open, and would be visible before onlauncher is back.
        let is_over = ended.is_some_and(|ended| now - ended >= LINGER || !desk.as_ref().is_some_and(Desk::has_popup));
        let is_lost = steam.as_mut().is_some_and(|steam| steam.is_lost(now));
        if !desk.as_ref().is_some_and(Desk::is_shown) && (is_over || handed_over || is_lost) {
            break;
        }
    }
    start.tell(Wait::Unknown);
    if let Some(desk) = desk {
        desk.leave();
    }
}

struct Steam {
    id: u32,
    logs: Logs,
    progress: Progress,
    heard: Duration,
    asked: bool,
    failed: bool,
}

impl Steam {
    fn new(id: u32, cold: bool) -> Option<Self> {
        let (logs, progress) = (Logs::open(id)?, Progress::new(cold));
        Some(Self { id, logs, progress, heard: Duration::ZERO, asked: false, failed: false })
    }

    fn look(&mut self, now: Duration, mut desk: Option<&mut Desk>, start: &Start) {
        for step in self.logs.read() {
            self.progress.step(now, step);
            self.heard = now;
            if let Some(desk) = desk.as_mut().filter(|_| !matches!(step, Step::Percent(_))) {
                desk.cover(now);
            }
        }
        start.tell(self.progress.wait(now));
        let (asks, fails) = (self.progress.asks(now), self.progress.has_failed());
        if fails {
            start.fail();
        }
        let wanted = start.wants_store() || asks && !self.asked || fails && !self.failed;
        (self.asked, self.failed) = (asks, fails);
        // Signing in has a window of its own, and Steam shows nothing else before it.
        if wanted && desk.is_none_or(|desk| !desk.show(now)) {
            // The same page as the button in Steam's own small window.
            let _ = crate::library::launch::open_store(&format!("steam://open/library/details/{}", self.id), "Steam");
        }
    }

    /// Whether nothing more will come.
    fn is_lost(&mut self, now: Duration) -> bool {
        if self.progress.has_failed() {
            return true;
        }
        // Steam reports nothing more about a game that runs.
        if now - self.heard <= SILENCE || self.progress.started(now).is_some() {
            return false;
        }
        let works = matches!(self.progress.wait(now), Wait::Shaders(_) | Wait::Update | Wait::Question);
        self.heard = now;
        !works || !super::steam_runs()
    }
}
