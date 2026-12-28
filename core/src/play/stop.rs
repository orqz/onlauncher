//! Ends a game that hangs. Only touches programs that belong to this start.
#[cfg(target_os = "linux")]
use super::hyprland;
use super::processes::{self, Process};
use super::signs::{Signs, gather};
#[cfg(target_os = "linux")]
use super::signs::{is_bystander, is_store};
use crate::emulators::host::name_of;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Time for a game to save and close after it was asked to.
pub const PATIENCE: Duration = Duration::from_secs(8);

/// The programs of one start, for as long as the game runs. Copies share their data.
#[derive(Clone)]
pub struct Stopper(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    signs: Signs,
    /// Programs that ran before Play was pressed are not part of this start.
    before: HashSet<(u32, u64)>,
    /// Number and start time of each program.
    ours: HashMap<u32, u64>,
    /// Programs among them that must not be closed.
    spared: HashSet<u32>,
    /// The game runs in a sandbox, where the owner of a window can be unknown.
    sandboxed: bool,
    asked: Option<Instant>,
}

impl Stopper {
    pub(super) fn new(signs: Signs, before: HashSet<(u32, u64)>) -> Self {
        Self(Arc::new(Mutex::new(Known::new(signs, before))))
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub(super) fn see(&self, processes: &[Process]) {
        self.lock().see(processes);
    }

    /// Whether a program with a window belongs to this start, stores included. None if that is unknown: the start was
    /// handed to a program that may have run already, or the game is in a sandbox. `is_new` is whether the window just
    /// opened.
    #[cfg(target_os = "linux")]
    pub(super) fn owns(&self, program: u64, is_new: bool) -> Option<bool> {
        let processes = processes::List::default().read();
        let mut known = self.lock();
        known.see(&processes);
        known.owns(processes.iter().find(|process| u64::from(process.pid) == program)?, is_new)
    }

    /// Asks the game to close, like closing its window. Ask the user first. Returns how many programs were asked. The
    /// error is a sentence for the user.
    pub fn ask(&self) -> Result<usize, String> {
        let targets = self.targets()?;
        #[cfg(target_os = "linux")]
        let closed = hyprland::Hyprland::find().map_or(0, |desktop| {
            let programs: Vec<_> = targets.iter().map(|(pid, _)| *pid).collect();
            desktop.close_windows_of(&programs)
        });
        #[cfg(not(target_os = "linux"))]
        let closed = 0;
        // Ending the program itself gives most games no chance to save, so only do that when its window is unknown.
        let sent = if closed > 0 { closed } else { send(&targets, system::ask)? };
        self.lock().asked = Some(Instant::now());
        Ok(sent)
    }

    pub(super) fn was_asked(&self) -> bool {
        self.lock().asked.is_some()
    }

    /// Whether nothing of the game was left at the last look. Something it started may go on, such as a script's timer.
    pub(super) fn is_done(&self) -> bool {
        self.lock().targets().is_empty()
    }

    /// Whether [`Stopper::force`] may be offered: the game was asked, and had time to answer.
    pub fn may_force(&self) -> bool {
        self.lock().asked.is_some_and(|asked| asked.elapsed() >= PATIENCE)
    }

    /// Ends the game at once. Unsaved progress is lost, so ask the user again first.
    pub fn force(&self) -> Result<usize, String> {
        if !self.may_force() {
            return Err("Give the game a moment to close by itself.".into());
        }
        send(&self.targets()?, system::force)
    }

    /// The monitor that the game is on. Uses only what is known already, so it is quick.
    #[cfg(target_os = "linux")]
    pub fn screen(&self) -> Option<String> {
        let programs: Vec<_> = self.lock().targets().into_iter().map(|(pid, _)| pid).collect();
        hyprland::Hyprland::find()?.screen_of(&programs)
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

pub(super) fn send(targets: &[(u32, u64)], signal: fn(u32, &dyn Fn() -> bool) -> bool) -> Result<usize, String> {
    let sent = targets.iter().filter(|(pid, started)| {
        // Numbers are reused, so the start time tells whether it is still the same program.
        let same = || processes::List::default().is_running(*pid, *started);
        signal(*pid, &same)
    });
    match sent.count() {
        0 => Err("The game could not be closed.".into()),
        sent => Ok(sent),
    }
}

impl Known {
    fn new(signs: Signs, before: HashSet<(u32, u64)>) -> Self {
        Self { signs, before, ..Self::default() }
    }

    fn see(&mut self, processes: &[Process]) {
        let me = std::process::id();
        let now: HashMap<u32, u64> = processes.iter().map(|p| (p.pid, p.started)).collect();
        self.ours.retain(|pid, started| now.get(pid) == Some(started));
        self.signs.see(processes);
        // Steam's wrapper is exact, so a game that was already running can be closed as well.
        let exact = self.signs.is_exact();
        let new = processes.iter().filter(|p| p.pid > 1 && p.pid != me);
        let new: Vec<_> = new.filter(|p| exact || !self.before.contains(&(p.pid, p.started))).collect();
        // As strict as for programs that were there before: an editor with a file of the game open is not part of the
        // game.
        gather(&mut self.ours, &new, |process, heir| heir || self.signs.fit(process, true));
        // They start the programs of the game or were started by them, but are not part of it.
        let around = self.signs.around(processes);
        let left_alone = new.iter().filter(|p| is_reaper(p) || !self.signs.owns(p, &around));
        self.spared = left_alone.map(|p| p.pid).collect();
        self.sandboxed = around.sandboxed;
    }

    #[cfg(target_os = "linux")]
    fn owns(&self, process: &Process, is_new: bool) -> Option<bool> {
        if self.ours.contains_key(&process.pid) {
            return Some(true);
        }
        let started = self.signs.child.is_some();
        let is_known = self.signs.is_exact() || started && !self.sandboxed && !self.ours.is_empty();
        // Many programs ask for attention, such as a terminal.
        let is_likely = is_new || started || is_store(process);
        let is_other = is_bystander(process) && !is_store(process);
        if is_known || !is_likely || is_other { Some(false) } else { None }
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

/// Steam's wrapper around each game. It ends by itself, and tells Steam that the game is over.
fn is_reaper(process: &Process) -> bool {
    process.command.first().is_some_and(|program| name_of(Path::new(program)) == "reaper")
}

#[cfg(target_os = "linux")]
pub(super) mod system {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    pub fn ask(pid: u32, same: &dyn Fn() -> bool) -> bool {
        send(pid, libc::SIGTERM, same)
    }

    pub fn force(pid: u32, same: &dyn Fn() -> bool) -> bool {
        send(pid, libc::SIGKILL, same)
    }

    /// Holds on to the program before checking it, so that no other one can get its number in between.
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
pub(super) mod system {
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
pub(super) mod system {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// Closes its windows like the X in the corner does.
    pub fn ask(pid: u32, same: &dyn Fn() -> bool) -> bool {
        run(pid, false, same)
    }

    pub fn force(pid: u32, same: &dyn Fn() -> bool) -> bool {
        run(pid, true, same)
    }

    fn run(pid: u32, force: bool, same: &dyn Fn() -> bool) -> bool {
        let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) else { return false };
        let mut command = Command::new(system.join("System32/taskkill.exe"));
        command.args(["/PID", &pid.to_string()]).args(force.then_some("/F"));
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::desk::without_window(&mut command);
        same() && command.status().is_ok_and(|status| status.success())
    }
}

#[cfg(test)]
mod tests {
    use super::super::signs::Starter;
    use super::*;
    use crate::testing::process;

    fn targets(signs: Signs, before: &[(u32, u64)], processes: &[Process]) -> Vec<u32> {
        let mut known = Known::new(signs, before.iter().copied().collect());
        known.see(processes);
        known.targets().into_iter().map(|(pid, _)| pid).collect()
    }

    #[cfg(target_os = "linux")]
    fn starter(pid: u32) -> Starter {
        Starter::new(pid, processes::List::default().started(pid))
    }

    #[test]
    fn takes_everything_below_steams_wrapper_but_not_steam() {
        let running = [
            process(5, 1, "/steam/ubuntu12_32/steam"),
            process(10, 5, "/steam/reaper|SteamLaunch|AppId=10|--|gamescope|--|/proton|waitforexitandrun|cake.exe"),
            process(11, 10, "python3|/proton|waitforexitandrun|cake.exe"),
            process(12, 11, "Z:\\games\\cake.exe"),
            process(13, 11, "C:\\windows\\system32\\services.exe"),
            process(14, 11, "gamescope|--|/proton"),
            process(20, 5, "/steam/reaper|SteamLaunch|AppId=20|--|other"),
            process(21, 20, "other"),
            process(30, 1, "bash"),
        ];
        let signs = Signs { steam: Some(10), home: Some("/games".into()), ..Signs::default() };
        assert_eq!(targets(signs, &[], &running), [11, 12, 14]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn knows_whose_window_it_is() {
        let own = Signs { child: Some(Starter::new(10, Some(10))), ..Signs::default() };
        let (chat, notes) = (process(5, 1, "/opt/discord/Discord"), process(6, 1, "notes"));
        let mut known = Known::new(own, HashSet::from([(5, 5), (6, 6)]));
        let launcher = process(10, 1, "/usr/bin/lutris");
        known.see(&[launcher.clone(), process(11, 10, "cake"), chat.clone(), notes.clone()]);
        assert_eq!(known.owns(&launcher, true), Some(true), "it may want something");
        assert_eq!(known.owns(&process(11, 10, "cake"), true), Some(true));
        assert_eq!(known.owns(&notes, true), Some(false));
        // Nothing of it is left, so the game may be in any other program.
        known.see(&[chat.clone(), notes.clone()]);
        assert_eq!((known.owns(&notes, true), known.owns(&chat, true)), (None, Some(false)));

        let heroic = process(7, 1, "/opt/Heroic/heroic");
        let mut store = Known::new(Signs::default(), HashSet::new());
        store.see(&[heroic.clone(), notes.clone()]);
        assert_eq!((store.owns(&heroic, false), store.owns(&notes, true)), (None, None));
        assert_eq!(store.owns(&notes, false), Some(false), "it only asks for attention");
        let steam = Known::new(Signs { steam: Some(10), ..Signs::default() }, HashSet::new());
        assert_eq!(steam.owns(&notes, true), Some(false));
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
            process(15, 10, "/games/cake/helper"),
        ];
        assert_eq!(targets(signs, &[(11, 11)], &running), [10, 15]);
    }

    #[test]
    fn leaves_what_the_game_only_opened() {
        let file = |file: &str, process: Process| Process { file: file.into(), ..process };
        let opened = |parent: u32| {
            [
                process(50, parent, "/opt/zen-browser/zen-bin|https://cake.example"),
                process(51, parent, "/usr/lib/librewolf/librewolf|https://cake.example"),
                process(52, parent, "/usr/bin/floorp"),
                process(53, parent, "/opt/discord/Discord"),
                // Not on any list.
                process(54, parent, "/opt/unheard-of/browser|https://cake.example"),
                process(55, 54, "/opt/unheard-of/browser|--type=renderer"),
                process(56, parent, "/bin/sh|/usr/bin/some-chat|--open"),
                process(57, parent, "sh|-c|some-chat"),
                process(58, parent, "gedit|/games/cake/readme.txt"),
            ]
        };
        let home = Some("/games/cake".to_owned());
        let steam = Signs { steam: Some(10), home: home.clone(), ..Signs::default() };
        let mut running = vec![
            process(10, 1, "/steam/reaper|SteamLaunch|AppId=10|--|/elsewhere/run|/games/cake/run.sh"),
            process(11, 10, "/bin/sh|/games/cake/run.sh"),
            file("/games/cake/cake.x86_64", process(12, 11, "./cake.x86_64")),
            process(13, 11, "Z:\\games\\cake\\cake.exe"),
            process(14, 11, "C:\\windows\\system32\\explorer.exe"),
            process(15, 11, "/elsewhere/run"),
        ];
        running.extend(opened(12));
        assert_eq!(targets(steam, &[], &running), [11, 12, 13, 15]);

        // The whole group of a program that was added by hand has its number.
        let starter = Starter::new(10, Some(10));
        let own = Signs { child: Some(starter), home, ..Signs::default() };
        let mut running = vec![process(10, 1, "/games/cake/start"), process(11, 10, "java|-jar|cake.jar")];
        running.extend(opened(10));
        running.iter_mut().for_each(|process| process.group = 10);
        assert_eq!(targets(own.clone(), &[], &running), [10, 11]);

        // Browsers are outside of the sandbox, and were not started from inside it.
        let boxed =
            [process(10, 1, "/usr/bin/flatpak|run|org.cake"), process(11, 10, "bwrap"), process(12, 11, "cake")];
        assert_eq!(targets(Signs { home: None, ..own }, &[], &boxed), [10, 11, 12]);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_still_the_game() {
        let dir = crate::testing::TempDir::new("stop-linked");
        let real = dir.program("disk/cake/run.sh").canonicalize().unwrap();
        std::os::unix::fs::symlink(real.parent().unwrap().parent().unwrap(), dir.0.join("link")).unwrap();
        let link = dir.0.join("link/cake");
        let home = real.parent().unwrap();
        let running = [
            process(10, 1, &format!("/steam/reaper|SteamLaunch|AppId=10|--|{}/run.sh", link.display())),
            process(11, 10, &format!("/bin/sh|{}/run.sh", link.display())),
            process(12, 11, &format!("/bin/sh|{}/bin/start.sh", link.display())),
            Process { file: home.join("cake.x86_64").to_string_lossy().into(), ..process(13, 12, "./cake.x86_64") },
            process(14, 12, "/usr/bin/some-chat|--open"),
        ];
        // Works with either of the two names.
        for known in [home, &link] {
            let launch = crate::model::LaunchTarget::Uri("steam://rungameid/10".into());
            let mut game = crate::testing::game("a");
            (game.source, game.launch, game.install_dir) =
                (crate::model::Source::Steam, launch, Some(known.to_owned()));
            let signs = Signs { steam: Some(10), folder: None, ..Signs::of(&game, None) };
            assert_eq!(targets(signs, &[], &running), [11, 12, 13], "{}", known.display());
        }
    }

    #[test]
    fn a_number_that_was_given_away_is_left_alone() {
        let starter = Starter::new(10, Some(10));
        let signs = Signs { child: Some(starter), home: Some("/games/cake".into()), ..Signs::default() };
        let mut known = Known::new(signs, HashSet::new());
        known.see(&[process(10, 1, "/games/cake/cake")]);
        assert_eq!(known.targets(), [(10, 10)]);
        // The same number, but later.
        let other = Process { started: 500, group: 10, ..process(10, 1, "/games/cake/cake") };
        known.see(std::slice::from_ref(&other));
        assert_eq!(known.targets(), []);
        // Also when the first unrelated program was never seen.
        let mut known = Known { asked: None, ours: HashMap::new(), ..known };
        known.signs.child = Some(Starter::new(10, Some(10)));
        (0..3).for_each(|_| known.see(&[]));
        known.see(&[Process { group: 10, ..process(600, 1, "/games/cake/cake") }]);
        assert_eq!(known.targets(), []);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn asks_first_and_forces_only_later() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        // Ignores the first request, like a game that hangs. The other program is not part of the start.
        let start =
            |script: &str| std::process::Command::new("sh").args(["-c", script]).process_group(0).spawn().unwrap();
        let mut stubborn = start("trap '' TERM; while :; do sleep 0.05; done");
        let mut bystander = start("exec sleep 20");
        let mut polite = start("exec sleep 20");
        std::thread::sleep(Duration::from_millis(200));
        let stopper = |pid| Stopper::new(Signs { child: Some(starter(pid)), ..Signs::default() }, HashSet::new());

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
