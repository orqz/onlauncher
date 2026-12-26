//! Other programs that take much memory, to suggest closing before a game starts. Never closes anything.
use super::is_bystander;
use super::processes::{List, Process};
use crate::emulators::host::name_of;
use std::collections::HashMap;
use std::path::Path;

const MUCH: u64 = 1 << 30;
const MOST: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Heavy {
    pub name: String,
    /// Bytes of memory, of all its parts together.
    pub memory: u64,
}

/// Biggest first. Empty where it is not known, which is everywhere but on Linux.
pub fn heavy() -> Vec<Heavy> {
    let me = std::process::id();
    let mut processes = List::default().read();
    processes.retain(|process| process.pid != me);
    group(&processes, memory)
}

fn group(processes: &[Process], memory: impl Fn(u32) -> u64) -> Vec<Heavy> {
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
    let mut sums: HashMap<String, u64> = HashMap::new();
    for process in processes {
        let Some(program) = process.command.first() else { continue };
        // Some write their arguments into their name.
        let name = name_of(Path::new(program.split(" --").next().unwrap_or(program)));
        let stays = name.eq_ignore_ascii_case("steam") || name == "steamwebhelper" || NEEDED.contains(&name.as_str());
        if !stays && (!is_bystander(process) || is_browser(&name)) {
            *sums.entry(name).or_default() += memory(process.pid);
        }
    }
    let mut heavy: Vec<_> =
        sums.into_iter().filter(|(_, memory)| *memory >= MUCH).map(|(name, memory)| Heavy { name, memory }).collect();
    heavy.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    heavy.truncate(MOST);
    heavy
}

fn is_browser(name: &str) -> bool {
    ["firefox", "chrome", "chromium", "brave", "msedge", "opera", "vivaldi"].contains(&name)
}

/// Memory shared between the parts of a program counts once per part in most numbers, so only its own is read.
#[cfg(target_os = "linux")]
fn memory(pid: u32) -> u64 {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let line = text.lines().find_map(|line| line.strip_prefix("RssAnon:"));
    let kilobytes = line.and_then(|line| line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok());
    kilobytes.unwrap_or(0) * 1024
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
}
