//! Talks to Hyprland the way `hyprctl` does.
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub address: String,
    pub class: String,
    pub title: String,
    pub pid: u64,
    /// By name, as special ones have no number.
    pub workspace: String,
    /// 0 for not at all, 1 for a large window, 2 for the whole screen.
    pub fullscreen: u64,
    pub floating: bool,
    /// Its place in the order of the last focus. 0 has it now.
    pub rank: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    /// The visible workspace.
    pub workspace: String,
    /// The visible special workspace, without its prefix.
    pub special: Option<String>,
}

pub struct Hyprland {
    folder: PathBuf,
}

impl Hyprland {
    /// None on every other desktop.
    pub fn find() -> Option<Self> {
        // A mistake in a test must not move the windows of the user.
        if cfg!(any(test, feature = "throwaway-home")) {
            return None;
        }
        let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let folder = run.join("hypr").join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?);
        folder.join(".socket2.sock").exists().then_some(Self { folder })
    }

    /// Reports every event, one per line.
    pub fn listen(&self) -> Option<UnixStream> {
        UnixStream::connect(self.folder.join(".socket2.sock")).ok()
    }

    pub fn say(&self, command: &str) -> Option<String> {
        const MOST: u64 = 8 << 20;
        let mut stream = UnixStream::connect(self.folder.join(".socket.sock")).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
        stream.write_all(command.as_bytes()).ok()?;
        let mut answer = Vec::new();
        stream.take(MOST).read_to_end(&mut answer).ok()?;
        String::from_utf8(answer).ok()
    }

    /// Runs the first command, or the second on a version without Lua.
    pub fn dispatch(&self, modern: &str, classic: &str) -> bool {
        [modern, classic].iter().any(|command| self.say(&format!("/dispatch {command}")).as_deref() == Some("ok"))
    }

    pub fn windows(&self) -> Vec<Value> {
        let answer = self.say("j/clients").and_then(|answer| serde_json::from_str(&answer).ok());
        answer.unwrap_or_default()
    }

    pub fn known_windows(&self) -> Vec<Window> {
        let known = |window: Value| {
            let address = window["address"].as_str()?.strip_prefix("0x").filter(|address| is_address(address))?;
            Some(Window {
                address: address.into(),
                class: window["class"].as_str()?.into(),
                title: window["title"].as_str()?.into(),
                pid: window["pid"].as_u64()?,
                workspace: window["workspace"]["name"].as_str()?.into(),
                fullscreen: window["fullscreen"].as_u64().unwrap_or(0),
                floating: window["floating"] == true,
                rank: window["focusHistoryID"].as_u64()?,
            })
        };
        self.windows().into_iter().filter_map(known).collect()
    }

    /// The workspace on the screen with the focus.
    pub fn active_workspace(&self) -> Option<String> {
        let screens = self.monitors();
        let screen = screens.iter().find(|screen| screen["focused"] == true)?;
        screen["activeWorkspace"]["name"].as_str().filter(|name| is_plain(name)).map(str::to_owned)
    }

    pub fn focus(&self, address: &str) -> bool {
        is_address(address)
            && self.dispatch(
                &format!("hl.dsp.focus({{ window = 'address:0x{address}' }})"),
                &format!("focuswindow address:0x{address}"),
            )
    }

    /// As in `Window::fullscreen`. The window must have the focus.
    pub fn set_fullscreen(&self, address: &str, how: u64) -> bool {
        is_address(address)
            && self.dispatch(
                &format!(
                    "hl.dsp.window.fullscreen_state({{ internal = {how}, client = {how}, action = 'set', \
                     window = 'address:0x{address}' }})"
                ),
                &format!("fullscreenstate {how} {how}"),
            )
    }

    /// Different for every session of the desktop, as addresses are only valid within one.
    pub fn session(&self) -> String {
        self.folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn monitors(&self) -> Vec<Value> {
        self.say("j/monitors").and_then(|answer| serde_json::from_str(&answer).ok()).unwrap_or_default()
    }

    pub fn screens(&self) -> Vec<Screen> {
        let known = |screen: Value| {
            Some(Screen {
                name: screen["name"].as_str().filter(|name| is_plain(name))?.into(),
                workspace: screen["activeWorkspace"]["name"].as_str().filter(|name| is_plain(name))?.into(),
                special: screen["specialWorkspace"]["name"].as_str().and_then(special),
            })
        };
        self.monitors().into_iter().filter_map(known).collect()
    }

    /// The monitor with a window of these programs.
    pub fn screen_of(&self, programs: &[u32]) -> Option<String> {
        let windows = self.windows();
        let theirs = windows.iter().filter(|window| belongs(window, programs));
        let window = theirs.min_by_key(|window| (window["fullscreen"] == 0, window["focusHistoryID"].as_u64()))?;
        let monitors = self.monitors();
        let screen = monitors.iter().find(|screen| screen["id"] == window["monitor"])?;
        Some(screen["name"].as_str()?.to_owned())
    }

    /// Shows a workspace on this monitor, which then has the focus.
    pub fn show_workspace(&self, screen: &Screen) {
        let Screen { name, workspace, .. } = screen;
        let workspace = selector(workspace);
        // One without windows was forgotten when it was left, and comes back on the monitor with the focus.
        self.dispatch(&format!("hl.dsp.focus({{ monitor = '{name}' }})"), &format!("focusmonitor {name}"));
        self.dispatch(&format!("hl.dsp.focus({{ workspace = '{workspace}' }})"), &format!("workspace {workspace}"));
    }

    pub fn toggle_special(&self, name: &str) -> bool {
        self.dispatch(&format!("hl.dsp.workspace.toggle_special('{name}')"), &format!("togglespecialworkspace {name}"))
    }

    /// Closes the windows of these programs like Alt+F4 does, so they can still ask or save something. Returns how many
    /// there were.
    pub fn close_windows_of(&self, programs: &[u32]) -> usize {
        let windows = self.windows();
        let theirs = windows.iter().filter(|window| belongs(window, programs));
        let addresses = theirs.filter_map(|window| window["address"].as_str()?.strip_prefix("0x"));
        let closed = addresses.filter(|address| is_address(address)).filter(|address| {
            self.dispatch(
                &format!("hl.dsp.window.close({{ window = 'address:0x{address}' }})"),
                &format!("closewindow address:0x{address}"),
            )
        });
        closed.count()
    }
}

fn belongs(window: &Value, programs: &[u32]) -> bool {
    window["pid"].as_u64().is_some_and(|pid| programs.iter().any(|program| u64::from(*program) == pid))
}

/// Commands name workspaces by number, or by name with a prefix.
pub fn selector(name: &str) -> String {
    let known = name.starts_with("special") || name.parse::<i32>().is_ok();
    if known { name.to_owned() } else { format!("name:{name}") }
}

/// Names of workspaces go into commands, so only plain ones are allowed.
pub fn is_plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || " _-:.".contains(c))
}

/// The name after "special:". Only plain ones, as it goes into commands.
fn special(workspace: &str) -> Option<String> {
    let name = workspace.strip_prefix("special:")?;
    let plain = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte));
    plain.then(|| name.to_owned())
}

/// Addresses go into commands, so nothing else may pass for one.
pub fn is_address(text: &str) -> bool {
    !text.is_empty() && text.len() <= 16 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}
