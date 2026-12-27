//! Ends a game that hangs. Only programs that belong to this one start are ever touched.
#[cfg(target_os = "linux")]
use super::hyprland;
use super::processes::{self, Process};
use super::{Signs, is_bystander};
use crate::emulators::host::name_of;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a game gets to save and close after it was asked to.
pub const PATIENCE: Duration = Duration::from_secs(8);

/// Knows the programs of one start for as long as the game runs. Copies share what they know.
#[derive(Clone)]
pub struct Stopper(Arc<Mutex<Known>>);

struct Known {
    signs: Signs,
    /// What ran before Play was pressed is not part of this start.
    before: HashSet<(u32, u64)>,
    /// Number and start time of each program.
    ours: HashMap<u32, u64>,
    /// Those among them that are not to be touched.
    spared: HashSet<u32>,
    asked: Option<Instant>,
}

impl Stopper {
    pub(super) fn new(signs: Signs, before: HashSet<(u32, u64)>) -> Self {
        Self(Arc::new(Mutex::new(Known { signs, before, ours: HashMap::new(), spared: HashSet::new(), asked: None })))
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub(super) fn see(&self, processes: &[Process]) {
        self.lock().see(processes);
    }

    /// Asks the game to close, as if its window was closed. Ask the user first. Returns how many programs were
    /// asked; the error is a sentence for the user.
    pub fn ask(&self) -> Result<usize, String> {
        let targets = self.targets()?;
        #[cfg(target_os = "linux")]
        let closed = hyprland::Hyprland::find().map_or(0, |desktop| {
            let programs: Vec<_> = targets.iter().map(|(pid, _)| *pid).collect();
            desktop.close_windows_of(&programs)
        });
        #[cfg(not(target_os = "linux"))]
        let closed = 0;
        // Ending the program itself gives most games no chance to save, so that is only for when its window is unknown.
        let sent = if closed > 0 { closed } else { send(&targets, system::ask)? };
        self.lock().asked = Some(Instant::now());
        Ok(sent)
    }

    /// Whether [`Stopper::force`] may be offered: the game was asked, and had time to answer.
    pub fn may_force(&self) -> bool {
        self.lock().asked.is_some_and(|asked| asked.elapsed() >= PATIENCE)
    }

    /// Ends the game at once. What was not saved is lost, so ask the user again first.
    pub fn force(&self) -> Result<usize, String> {
        if !self.may_force() {
            return Err("Give the game a moment to close by itself.".into());
        }
        send(&self.targets()?, system::force)
    }

    /// The programs of the game that run now.
    pub fn programs(&self) -> Vec<u32> {
        self.targets().unwrap_or_default().into_iter().map(|(pid, _)| pid).collect()
    }

    fn targets(&self) -> Result<Vec<(u32, u64)>, String> {
        let mut list = processes::List::default();
        let mut known = self.lock();
        known.see(&list.read());
        let targets = known.targets();
        match targets.is_empty() {
            true => Err("onlauncher does not know which programs belong to this game, so close it yourself.".into()),
            false => Ok(targets),
        }
    }
}

fn send(targets: &[(u32, u64)], signal: fn(u32, &dyn Fn() -> bool) -> bool) -> Result<usize, String> {
    let sent = targets.iter().filter(|(pid, started)| {
        // Numbers are used again, so the start time decides whether it is still the same program.
        let same = || processes::List::default().is_running(*pid, *started);
        signal(*pid, &same)
    });
    match sent.count() {
        0 => Err("The game could not be closed.".into()),
        sent => Ok(sent),
    }
}

impl Known {
    fn see(&mut self, processes: &[Process]) {
        let me = std::process::id();
        let now: HashMap<u32, u64> = processes.iter().map(|p| (p.pid, p.started)).collect();
        self.ours.retain(|pid, started| now.get(pid) == Some(started));
        // Steam's wrapper is never wrong, so a game that was already running can be closed as well.
        let exact = self.signs.is_exact();
        let new = processes.iter().filter(|p| p.pid > 1 && p.pid != me);
        let new: Vec<_> = new.filter(|p| exact || !self.before.contains(&(p.pid, p.started))).collect();
        loop {
            let count = self.ours.len();
            for process in &new {
                // Read as strictly as for programs that were there before: a file of the game that is open in an
                // editor does not make the editor part of the game.
                let heir = self.ours.get(&process.parent).is_some_and(|started| *started <= process.started);
                if heir || self.signs.fit(process, true) {
                    self.ours.insert(process.pid, process.started);
                }
            }
            if self.ours.len() == count {
                break;
            }
        }
        // They lead to the programs of the game, but are not part of it.
        let left_alone = new.iter().filter(|p| is_bystander(p) || is_reaper(p));
        self.spared = left_alone.map(|p| p.pid).collect();
    }

    fn targets(&self) -> Vec<(u32, u64)> {
        let mut targets: Vec<_> = self
            .ours
            .iter()
            .filter(|(pid, _)| !self.spared.contains(pid))
            .map(|(pid, started)| (*pid, *started))
            .collect();
        targets.sort_unstable();
        targets
    }
}

/// Steam's own program around each game. It ends by itself, and tells Steam that the game is over.
fn is_reaper(process: &Process) -> bool {
    process.command.first().is_some_and(|program| name_of(Path::new(program)) == "reaper")
}

#[cfg(target_os = "linux")]
mod system {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    pub fn ask(pid: u32, same: &dyn Fn() -> bool) -> bool {
        send(pid, libc::SIGTERM, same)
    }

    pub fn force(pid: u32, same: &dyn Fn() -> bool) -> bool {
        send(pid, libc::SIGKILL, same)
    }

    /// Holds on to the program before checking it, so that another one can't get its number in between.
    fn send(pid: u32, signal: i32, same: &dyn Fn() -> bool) -> bool {
        let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
        // SAFETY: both calls take plain numbers, and the descriptor is owned by nobody else.
        unsafe {
            let handle = libc::syscall(libc::SYS_pidfd_open, pid, 0);
            if handle < 0 {
                return false;
            }
            let handle = OwnedFd::from_raw_fd(handle as i32);
            let none = std::ptr::null::<libc::siginfo_t>();
            same() && libc::syscall(libc::SYS_pidfd_send_signal, handle.as_raw_fd(), signal, none, 0) == 0
        }
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
mod system {
    pub fn ask(pid: u32, same: &dyn Fn() -> bool) -> bool {
        send(pid, libc::SIGTERM, same)
    }

    pub fn force(pid: u32, same: &dyn Fn() -> bool) -> bool {
        send(pid, libc::SIGKILL, same)
    }

    fn send(pid: u32, signal: i32, same: &dyn Fn() -> bool) -> bool {
        let pid = libc::pid_t::try_from(pid).ok().filter(|pid| *pid > 1);
        // SAFETY: a plain system call on a positive number, so it never reaches a whole group.
        pid.is_some_and(|pid| same() && unsafe { libc::kill(pid, signal) } == 0)
    }
}

#[cfg(windows)]
mod system {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// Closes its windows the way the X in the corner does.
    pub fn ask(pid: u32, same: &dyn Fn() -> bool) -> bool {
        run(pid, false, same)
    }

    pub fn force(pid: u32, same: &dyn Fn() -> bool) -> bool {
        run(pid, true, same)
    }

    fn run(pid: u32, force: bool, same: &dyn Fn() -> bool) -> bool {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) else { return false };
        let mut command = Command::new(system.join("System32/taskkill.exe"));
        command.args(["/PID", &pid.to_string()]).args(force.then_some("/F"));
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
        same() && command.status().is_ok_and(|status| status.success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, command: &str) -> Process {
        let command = command.split('|').map(String::from).collect();
        Process { pid, parent, group: 0, started: u64::from(pid), command }
    }

    fn targets(signs: Signs, before: &[(u32, u64)], processes: &[Process]) -> Vec<u32> {
        let mut known = Known {
            signs,
            before: before.iter().copied().collect(),
            ours: HashMap::new(),
            spared: HashSet::new(),
            asked: None,
        };
        known.see(processes);
        known.targets().into_iter().map(|(pid, _)| pid).collect()
    }

    #[test]
    fn takes_everything_below_steams_wrapper_but_not_steam() {
        let running = [
            process(5, 1, "/steam/ubuntu12_32/steam"),
            process(10, 5, "/steam/reaper|SteamLaunch|AppId=10|--|proton"),
            process(11, 10, "python3|/proton|waitforexitandrun|cake.exe"),
            process(12, 11, "Z:\\games\\cake.exe"),
            process(13, 11, "C:\\windows\\system32\\services.exe"),
            process(20, 5, "/steam/reaper|SteamLaunch|AppId=20|--|other"),
            process(21, 20, "other"),
            process(30, 1, "bash"),
        ];
        let signs = Signs { steam: Some(10), ..Signs::default() };
        assert_eq!(targets(signs, &[], &running), [11, 12]);
    }

    #[test]
    fn leaves_what_was_there_before_and_what_only_looks_at_the_game() {
        let signs = Signs { folder: Some("/games/cake".into()), ..Signs::default() };
        let running = [
            process(10, 1, "/games/cake/cake"),
            process(11, 1, "/games/cake/old-server"),
            process(12, 1, "gedit|/games/cake/settings.ini"),
            process(13, 10, "/usr/bin/firefox|https://cake.example"),
            process(14, 10, "/usr/bin/helper"),
        ];
        assert_eq!(targets(signs, &[(11, 11)], &running), [10, 14]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn asks_first_and_forces_only_later() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        // Ignores the first request, like a game that hangs. The bystander is another start.
        let start =
            |script: &str| std::process::Command::new("sh").args(["-c", script]).process_group(0).spawn().unwrap();
        let mut stubborn = start("trap '' TERM; while :; do sleep 0.05; done");
        let mut bystander = start("exec sleep 20");
        let mut polite = start("exec sleep 20");
        std::thread::sleep(Duration::from_millis(200));
        let stopper = |pid| Stopper::new(Signs { child: Some(pid), ..Signs::default() }, HashSet::new());

        stopper(polite.id()).ask().unwrap();
        assert_eq!(polite.wait().unwrap().signal(), Some(libc::SIGTERM));

        let hung = stopper(stubborn.id());
        assert!(hung.force().is_err(), "never without asking first");
        hung.ask().unwrap();
        assert!(!hung.may_force() && hung.force().is_err());
        std::thread::sleep(Duration::from_millis(200));
        assert!(stubborn.try_wait().unwrap().is_none());
        hung.lock().asked = Instant::now().checked_sub(PATIENCE);
        hung.force().unwrap();
        assert_eq!(stubborn.wait().unwrap().signal(), Some(libc::SIGKILL));

        assert!(bystander.try_wait().unwrap().is_none());
        bystander.kill().unwrap();
        bystander.wait().unwrap();
        assert!(stopper(bystander.id()).ask().is_err());
    }
}
