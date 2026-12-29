//! Helpers for several tests.
use crate::model::*;
use crate::play::Process;
use std::path::PathBuf;

/// A new empty folder, removed when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("onlauncher-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn file(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name).components().collect::<PathBuf>();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    /// A program file that is never started.
    pub fn program(&self, name: &str) -> PathBuf {
        let path = self.file(name, b"\x7fELF");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn game(id: &str) -> Game {
    Game::new(id, id.to_uppercase(), Source::Emulated, LaunchTarget::Uri(String::new()))
}

pub fn titled(title: &str, source: Source, platform: &str, steam_appid: Option<u32>) -> Game {
    let game = Game::new("test", title, source, LaunchTarget::Uri(String::new()));
    Game { platform: platform.into(), steam_appid, ..game }
}

/// `command` has its arguments behind `|`.
pub fn process(pid: u32, parent: u32, command: &str) -> Process {
    let command = command.split('|').map(String::from).collect();
    Process { pid, parent, group: 0, started: u64::from(pid), command, file: String::new() }
}
