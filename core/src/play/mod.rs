//! Follows a game from pressing Play until it closes.
#[cfg(target_os = "linux")]
mod desk;
#[cfg(target_os = "linux")]
mod follow;
mod heavy;
#[cfg(target_os = "linux")]
pub mod hyprland;
mod processes;
mod remind;
mod signs;
mod start;
#[cfg(target_os = "linux")]
mod steam;
mod stop;

use crate::library::stores::registry::{self, Hive};
use crate::model::*;
#[cfg(target_os = "linux")]
pub(crate) use heavy::system_memory;
pub use heavy::{Crowd, Heavy, close, crowd};
pub use processes::Process;
pub use remind::{Reminder, spoken};
use signs::*;
pub use start::{Start, Wait};
use std::collections::{HashMap, HashSet};
use std::process::Child;
use std::time::{Duration, Instant};
pub use stop::{PATIENCE, Stopper};

/// A game that stops for less than this is restarting or handing over to another program.
const GRACE: Duration = Duration::from_secs(3);
/// The same after an error or a closed window, which is hardly ever a restart.
const CLOSED_GRACE: Duration = Duration::from_secs(1);
/// Other stores run small helpers before the game itself, with a pause in between.
const EARLY_GRACE: Duration = Duration::from_secs(12);
/// A game that ran for less than this did not start properly.
pub const TOO_SHORT: Duration = Duration::from_secs(10);
/// A store that takes longer is probably updating the game.
const SLOW: Duration = Duration::from_secs(45);
/// Launchers hand over early on. After this, a full look at all programs is rarely needed.
const CALM: Duration = Duration::from_secs(30);
const FULL_LOOK: Duration = Duration::from_secs(10);
const GIVE_UP: Duration = Duration::from_secs(20 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Handed to the store, but the game is not there yet.
    Starting,
    /// The same, and it takes long.
    Slow,
    /// The same, and it is known what the store does.
    Waiting(Wait),
    /// It runs, but has no window yet. Some games take minutes, and some programs never open one.
    Opening,
    Running,
    /// Over, after running this long.
    Ended(Duration),
    /// It never started.
    Missing,
    /// This computer can't tell whether the game runs.
    Unknown,
}

impl Stage {
    /// Whether it can still change.
    pub fn is_final(self) -> bool {
        matches!(self, Stage::Ended(_) | Stage::Missing | Stage::Unknown)
    }
}

/// Decides what a game is doing from repeated looks at the running programs.
#[derive(Default)]
struct Watch {
    signs: Signs,
    /// Programs that were there before Play was pressed.
    before: HashSet<(u32, u64)>,
    /// The game was already running then.
    joined: bool,
    /// Programs that belong to the game, with their start times.
    ours: HashMap<u32, u64>,
    /// When the game was first and last seen, counted from pressing Play.
    seen: Option<(Duration, Duration)>,
    /// The programs of the game that were running at the last full look, and when that was.
    alive: Vec<(u32, u64)>,
    looked: Duration,
    /// The program onlauncher started ended with an error.
    failed: bool,
    /// A program with the sign of the game was there, besides the one that was started.
    signed: bool,
    /// As [`Start::window`].
    window: Option<bool>,
}

impl Watch {
    fn new(signs: Signs, before: &[Process]) -> Self {
        let joined = before.iter().any(|p| !is_bystander(p) && signs.fit(p, true));
        let before = before.iter().map(|p| (p.pid, p.started)).collect();
        // The started program did run, even if it ended before the first look.
        let seen = signs.child.as_ref().map(|_| (Duration::ZERO, Duration::ZERO));
        Self { signs, before, joined, seen, ..Self::default() }
    }

    /// While the same programs keep running, or its window is `open`, no full look is needed.
    fn unchanged(&mut self, now: Duration, open: bool, mut is_running: impl FnMut(u32, u64) -> bool) -> bool {
        let calm = self.seen.is_some_and(|(first, _)| now - first > CALM) && now - self.looked < FULL_LOOK;
        let mut run = || !self.alive.is_empty() && self.alive.iter().all(|&(pid, started)| is_running(pid, started));
        let same = calm && (open || run());
        if same && let Some((_, last)) = &mut self.seen {
            *last = now;
        }
        same
    }

    /// `known` is true when another source than the process list says that the game runs.
    fn look(&mut self, now: Duration, known: bool, processes: &[Process]) -> Stage {
        self.signs.see(processes);
        if !self.signs.any() && self.window != Some(false) && self.seen.is_none() && !known {
            return Stage::Unknown;
        }
        self.looked = now;
        if self.find(processes) || known {
            let first = self.seen.map_or(now, |(first, _)| first);
            self.seen = Some((first, now));
            return Stage::Running;
        }
        match self.seen {
            Some((first, last)) => {
                // It ran longer than was seen.
                let ran = if self.joined { (last - first).max(TOO_SHORT) } else { last - first };
                let grace = match &self.signs.child {
                    Some(_) if self.failed || self.window == Some(true) => CLOSED_GRACE,
                    // It may have handed the game to a program that ran already.
                    Some(_) if self.window == Some(false) && ran < TOO_SHORT => EARLY_GRACE,
                    None if ran < TOO_SHORT && !self.signs.is_exact() => EARLY_GRACE,
                    _ => GRACE,
                };
                if now - last < grace { Stage::Running } else { Stage::Ended(ran) }
            }
            None if now < SLOW => Stage::Starting,
            None if now < GIVE_UP => Stage::Slow,
            None => Stage::Missing,
        }
    }

    /// Whether any program of the game is running. What such a program starts belongs to the game too, also after it
    /// has closed.
    fn find(&mut self, processes: &[Process]) -> bool {
        // If a number now belongs to another program, it says nothing about its children.
        for process in processes {
            if self.ours.get(&process.pid).is_some_and(|started| *started != process.started) {
                self.ours.remove(&process.pid);
            }
        }
        // Programs left after one with an exact sign are only remains.
        let exact = self.signs.is_exact();
        let candidates: Vec<_> = processes.iter().filter(|p| !is_bystander(p)).collect();
        let is_old = |process: &Process| self.before.contains(&(process.pid, process.started));
        gather(&mut self.ours, &candidates, |process, heir| {
            let old = is_old(process);
            heir && !old && !exact || self.signs.fit(process, old)
        });
        self.signed |= candidates.iter().any(|process| self.signs.has_sign(process, is_old(process)));
        let alive = candidates.iter().filter(|p| self.ours.get(&p.pid) == Some(&p.started));
        self.alive = alive.map(|p| (p.pid, p.started)).collect();
        !self.alive.is_empty()
    }
}

/// A game that was just started.
pub struct Session {
    watch: Watch,
    child: Option<Child>,
    begun: Instant,
    list: processes::List,
    stopper: Stopper,
    note: Option<String>,
    start: Start,
}

/// The programs that ran before the game, to tell the two apart, and what its store does.
#[derive(Default)]
pub(crate) struct Before(processes::List, Vec<Process>, Start);

impl Before {
    /// Call this right before starting `game`.
    pub fn now(game: &Game) -> Self {
        let mut list = processes::List::default();
        let running = list.read();
        let start = Start::default();
        #[cfg(target_os = "linux")]
        follow::follow(Signs::of(game, None).steam, !steam::runs(&running), &start);
        #[cfg(not(target_os = "linux"))]
        let _ = game;
        Self(list, running, start)
    }

    /// The start failed.
    pub fn call_off(&self) {
        self.2.end();
    }
}

impl Session {
    pub(crate) fn new(game: &Game, child: Child, mut before: Before, note: Option<String>) -> Self {
        // The number can't be reused before the program was waited for.
        let starter = Starter::new(child.id(), before.0.started(child.id()));
        Self::of(Signs::of(game, Some(starter)), Some(child), before, note)
    }

    /// A session without a program, so nothing is watched or closed.
    pub(crate) fn pretend() -> Self {
        Self::of(Signs::default(), None, Before::default(), None)
    }

    fn of(signs: Signs, child: Option<Child>, Before(list, running, start): Before, note: Option<String>) -> Self {
        let watch = Watch::new(signs.clone(), &running);
        let stopper = Stopper::new(signs, watch.before.clone());
        #[cfg(target_os = "linux")]
        start.knows(stopper.clone());
        Self { watch, child, begun: Instant::now(), list, stopper, note, start }
    }

    #[cfg(test)]
    pub(crate) fn is_pretend(&self) -> bool {
        self.child.is_none()
    }

    /// Whether the game was already running before Play was pressed.
    pub fn was_running(&self) -> bool {
        self.watch.joined
    }

    /// What was left out at the start and why, as a sentence for the user.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// For ending the game when it hangs, from any thread.
    pub fn stopper(&self) -> Stopper {
        self.stopper.clone()
    }

    /// Progress of the store before the game runs, from any thread.
    pub fn start(&self) -> Start {
        self.start.clone()
    }

    /// Checks the running programs once. Call it about every [`Session::pace`].
    pub fn look(&mut self) -> Stage {
        // Also collects the program once it has ended.
        let ended = self.child.as_mut().and_then(|child| child.try_wait().transpose());
        if let Some(Ok(status)) = ended {
            self.watch.failed = !status.success();
            #[cfg(target_os = "linux")]
            if self.watch.failed && self.watch.signs.child.is_some() {
                self.start.fail();
            }
        }
        let alive = self.child.is_some() && ended.is_none();
        if !alive {
            self.child = None;
        }
        let now = self.begun.elapsed();
        let open = !self.watch.signed && self.start.is_open();
        self.watch.window = self.start.window();
        let asked = self.stopper.was_asked();
        if !asked && self.watch.unchanged(now, open, |pid, started| self.list.is_running(pid, started)) {
            return waits(Stage::Running, &self.start, !self.watch.joined);
        }
        let known =
            open || alive && self.watch.signs.child.is_some() || self.watch.signs.steam.is_some_and(steam_says_running);
        let processes = if self.watch.signs.any() { self.list.read() } else { Vec::new() };
        self.stopper.see(&processes);
        let mut stage = self.watch.look(now, known, &processes);
        if asked && !alive && self.stopper.is_done() && stage == Stage::Running {
            stage = Stage::Ended(self.watch.seen.map_or(Duration::ZERO, |(first, _)| now - first));
        }
        waits(stage, &self.start, !self.watch.joined)
    }

    /// Short while the user is waiting, also for the end of a game that seems to be gone. Otherwise as slow as possible
    /// without a noticeable delay when the game closes.
    pub fn pace(&self) -> Duration {
        let waited = self.begun.elapsed();
        let waiting = match self.watch.seen {
            _ if self.start.window() == Some(false) => true,
            None => waited < SLOW,
            Some((_, last)) => waited < TOO_SHORT || last < self.watch.looked,
        };
        Duration::from_millis(if waiting { 300 } else { 1000 })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.start.end();
        if let Some(child) = self.child.take() {
            collect(child);
        }
    }
}

/// Adds what the store reports to the stage. `is_new` is whether the game was not running before.
fn waits(stage: Stage, start: &Start, is_new: bool) -> Stage {
    match (stage, start.wait()) {
        (Stage::Starting | Stage::Slow, _) if start.has_failed() => Stage::Missing,
        // The store may work for as long as it needs.
        (Stage::Starting | Stage::Slow | Stage::Missing, wait @ (Wait::Update | Wait::Shaders(_) | Wait::Question)) => {
            Stage::Waiting(wait)
        }
        (Stage::Starting, Wait::Steam) => Stage::Waiting(Wait::Steam),
        (Stage::Running, _) if is_new && start.window() == Some(false) => Stage::Opening,
        (Stage::Ended(_), _) if is_new && start.window() == Some(false) => Stage::Missing,
        (stage, _) => stage,
    }
}

/// Whether Steam is open, also in the background.
#[cfg(target_os = "linux")]
pub(crate) fn steam_runs() -> bool {
    steam::runs(&processes::List::default().read())
}

/// Whether a game runs right now, whoever started it. Reads all running programs.
pub fn seems_running(game: &Game) -> bool {
    runs_among(game, &processes::List::default().read())
}

fn runs_among(game: &Game, processes: &[Process]) -> bool {
    let signs = Signs::of(game, None);
    // Programs added by hand are only recognised by their file.
    let program = match &game.launch {
        LaunchTarget::Exe { path, .. } => Some(plain(&path.to_string_lossy())),
        _ => None,
    };
    let is_program = |part: &String| {
        let part = plain(part);
        program.as_deref().is_some_and(|program| part.strip_prefix("z:").unwrap_or(&part) == program)
    };
    let mut others = processes.iter().filter(|process| !is_bystander(process));
    others.any(|process| signs.fit(process, true) || process.command.iter().take(2).any(is_program))
}

/// Waits for a program, or it stays behind as a zombie when it ends.
pub(crate) fn collect(mut child: Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = std::thread::Builder::new().name("game".into()).spawn(move || child.wait());
    }
}

/// Steam on Windows writes to the registry which games run.
fn steam_says_running(id: u32) -> bool {
    registry::number(Hive::CurrentUser, &format!(r"Software\Valve\Steam\Apps\{id}"), "Running") == Some(1)
}

#[cfg(test)]
mod tests;
