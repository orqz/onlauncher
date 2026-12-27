//! Talks to Hyprland the way `hyprctl` does.
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

pub struct Hyprland {
    folder: PathBuf,
}

impl Hyprland {
    /// None on every other desktop.
    pub fn find() -> Option<Self> {
        // A mistake in a test must not move the windows of whoever runs it.
        if cfg!(any(test, feature = "throwaway-home")) {
            return None;
        }
        let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let folder = run.join("hypr").join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?);
        folder.join(".socket2.sock").exists().then_some(Self { folder })
    }

    /// Tells everything that happens, one line each.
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

    /// Does the first of these that this version understands. The second is for one without Lua.
    pub fn dispatch(&self, modern: &str, classic: &str) -> bool {
        [modern, classic].iter().any(|command| self.say(&format!("/dispatch {command}")).as_deref() == Some("ok"))
    }

    pub fn windows(&self) -> Vec<Value> {
        let answer = self.say("j/clients").and_then(|answer| serde_json::from_str(&answer).ok());
        answer.unwrap_or_default()
    }

    /// Closes the windows of these programs the way Alt+F4 does, so they can still ask or save something.
    /// Returns how many there were.
    pub fn close_windows_of(&self, programs: &[u32]) -> usize {
        let windows = self.windows();
        let theirs = windows.iter().filter(|window| {
            window["pid"].as_u64().is_some_and(|pid| programs.iter().any(|program| u64::from(*program) == pid))
        });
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

/// Addresses go into commands, so nothing else may pass for one.
pub fn is_address(text: &str) -> bool {
    !text.is_empty() && text.len() <= 16 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}
