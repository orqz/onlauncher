//! Other programs that take much memory, to suggest closing them for a game. Only closes what the user chose.
#[cfg(target_os = "linux")]
use super::hyprland::Hyprland;
use super::processes::{List, Process};
use super::{is_bystander, stop};
use crate::emulators::host::name_of;
use std::collections::HashMap;
use std::path::Path;

const MUCH: u64 = 1 << 30;
const MOST: usize = 5;
/// With this much memory left there is nothing to suggest.
const ENOUGH: u64 = 8 << 30;

/// There is little memory left, and these take much of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Crowd {
    /// Bytes that are left.
    pub free: u64,
    pub programs: Vec<Heavy>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heavy {
    pub name: String,
    /// Bytes of memory, of all its parts together.
    pub memory: u64,
}

/// None when there is enough memory, or nothing to close. Also where it is not known, which is everywhere but on Linux.
pub fn crowd() -> Option<Crowd> {
    let free = system_memory("MemAvailable:").filter(|free| *free < ENOUGH)?;
    let programs = group(&others(), memory);
    (!programs.is_empty()).then_some(Crowd { free, programs })
}

fn others() -> Vec<Process> {
    let me = std::process::id();
    let mut processes = List::default().read();
    processes.retain(|process| process.pid != me);
    processes
}

/// Bytes, by the name of a line in what Linux says about memory.
pub(crate) fn system_memory(name: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    kilobytes(text.lines().find_map(|line| line.strip_prefix(name))?)
}

/// Asks a program from [`crowd`] to close, as if its window was closed. Ask the user first: some programs lose what was
/// not saved. The error is a sentence for the user.
pub fn close(name: &str) -> Result<(), String> {
    let processes = others();
    let parts: Vec<_> = processes.iter().filter(|process| name_in_list(process).as_deref() == Some(name)).collect();
    #[cfg(target_os = "linux")]
    if let Some(desktop) = Hyprland::find() {
        let pids: Vec<_> = parts.iter().map(|process| process.pid).collect();
        if desktop.close_windows_of(&pids) > 0 {
            return Ok(());
        }
    }
    let first = first_ones(&parts);
    stop::send(&first, stop::system::ask).map(drop).map_err(|_| "The program could not be closed.".into())
}

/// Those that started the others, which end by themselves then.
fn first_ones(parts: &[&Process]) -> Vec<(u32, u64)> {
    let below = |process: &Process| parts.iter().any(|other| other.pid == process.parent);
    parts.iter().filter(|process| !below(process)).map(|process| (process.pid, process.started)).collect()
}

/// What a program is called in the list. None for those that have no business there.
fn name_in_list(process: &Process) -> Option<String> {
    // Without these there is no desktop to come back to.
    const NEEDED: [&str; 14] = [
        "systemd",
        "Xorg",
        "Xwayland",
        "Hyprland",
        "gnome-shell",
        "kwin_wayland",
        "kwin_x11",
        "plasmashell",
        "sway",
        "gamescope",
        "quickshell",
        "pipewire",
        "wireplumber",
        "qs",
    ];
    // Several programs can run in one of these, and their name does not tell which.
    const SHARED: [&str; 9] = ["electron", "java", "python", "node", "ruby", "perl", "mono", "bwrap", "wine"];
    let program = process.command.first()?;
    // Some write their arguments into their name.
    let name = name_of(Path::new(program.split(" --").next().unwrap_or(program)));
    let plain = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let stays = name.eq_ignore_ascii_case("steam")
        || name == "steamwebhelper"
        || NEEDED.contains(&name.as_str())
        || SHARED.contains(&plain)
        // Most likely another game.
        || name.to_ascii_lowercase().ends_with(".exe")
        || name.is_empty()
        || name.chars().count() > 40
        || name.contains(char::is_control);
    (!stays && (!is_bystander(process) || is_app(&name))).then_some(name)
}

fn group(processes: &[Process], memory: impl Fn(u32) -> u64) -> Vec<Heavy> {
    let mut sums: HashMap<String, u64> = HashMap::new();
    for process in processes {
        if let Some(name) = name_in_list(process) {
            *sums.entry(name).or_default() += memory(process.pid);
        }
    }
    let mut heavy: Vec<_> =
        sums.into_iter().filter(|(_, memory)| *memory >= MUCH).map(|(name, memory)| Heavy { name, memory }).collect();
    heavy.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    heavy.truncate(MOST);
    heavy
}

/// Those that never belong to a game, but do take memory.
fn is_app(name: &str) -> bool {
    const APPS: [&str; 16] = [
        "firefox",
        "firefox-bin",
        "zen",
        "zen-bin",
        "librewolf",
        "chrome",
        "chromium",
        "brave",
        "msedge",
        "opera",
        "vivaldi",
        "vivaldi-bin",
        "slack",
        "spotify",
        "telegram-desktop",
        "signal-desktop",
    ];
    APPS.contains(&name)
}

fn kilobytes(text: &str) -> Option<u64> {
    text.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?.checked_mul(1024)
}

/// Memory shared between the parts of a program counts once per part in most numbers, so only its own is read.
#[cfg(target_os = "linux")]
fn memory(pid: u32) -> u64 {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let line = text.lines().find_map(|line| line.strip_prefix("RssAnon:"));
    line.and_then(kilobytes).unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn memory(_: u32) -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_the_parts_of_a_program() {
        let process = |pid, command: &str| Process { pid, command: vec![command.into()], ..Default::default() };
        let running = [
            process(1, "/usr/lib/firefox/firefox"),
            process(2, "/usr/lib/firefox/firefox --type=tab"),
            process(3, "/usr/bin/Hyprland"),
            process(4, "/opt/editor/code"),
            process(5, "steamwebhelper"),
            process(6, "bash"),
        ];
        let memory = |pid| if pid == 6 { 5 } else { 700 << 20 };
        assert_eq!(group(&running, memory), [Heavy { name: "firefox".into(), memory: 1400 << 20 }]);
        assert_eq!(group(&running, |_| 2 << 30).len(), 3);
    }

    #[test]
    fn leaves_out_what_the_name_does_not_tell() {
        let named = |command: &str| name_in_list(&Process { command: vec![command.into()], ..Default::default() });
        for no in [
            "/usr/lib/electron39/electron",
            "java",
            "/usr/bin/python3.14",
            "Z:\\games\\cake.exe",
            "/usr/bin/plasmashell",
            "discord",
            "",
        ] {
            assert_eq!(named(no), None, "{no}");
        }
        assert_eq!(named("/opt/zen/zen-bin").as_deref(), Some("zen-bin"));
        assert_eq!(kilobytes("  2048 kB"), Some(2 << 20));
        assert_eq!(kilobytes("lots"), None);
    }

    #[test]
    fn only_the_first_one_is_asked() {
        let process = |pid, parent| Process { pid, parent, started: 7, ..Default::default() };
        let (first, second, third) = (process(10, 1), process(11, 10), process(12, 11));
        assert_eq!(first_ones(&[&second, &first, &third]), [(10, 7)]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn closes_the_chosen_program_and_no_other() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let start = |name: String| std::process::Command::new("sleep").arg0(name).arg("20").spawn().unwrap();
        let name = |word: &str| format!("onlauncher-{word}-{}", std::process::id());
        let (mut chosen, mut other) = (start(name("cake")), start(name("pie")));
        std::thread::sleep(std::time::Duration::from_millis(100));
        close(&name("cake")).unwrap();
        assert_eq!(chosen.wait().unwrap().signal(), Some(libc::SIGTERM));
        assert!(other.try_wait().unwrap().is_none());
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(close(&name("cake")).is_err());
    }
}
