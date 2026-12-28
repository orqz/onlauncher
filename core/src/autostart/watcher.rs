//! The entry that starts the small copy of onlauncher which waits for the buttons of a controller.
//!
//! Only on Linux: other systems tell about controllers only while the window that asks is in front.
use std::io;

pub const FLAG: &str = "--watch-controller";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// Something else on this PC opens onlauncher with the same buttons.
    Taken,
    /// It cannot work here, and why.
    Unavailable(String),
}

#[cfg(any(windows, target_os = "macos"))]
mod here {
    use super::*;

    pub fn state() -> State {
        State::Unavailable("This only works on Linux so far".into())
    }

    pub fn set(_: bool) -> io::Result<()> {
        Err(super::super::unsupported("This only works on Linux so far."))
    }

    pub fn open() -> io::Result<()> {
        Ok(())
    }

    pub fn repair(_: &str) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod here {
    use super::{
        super::{correct, read_file, remove_file, xdg},
        *,
    };
    use crate::files::write_atomic;
    use std::{
        path::Path,
        process::{Command, Stdio},
    };

    const FILE: &str = "autostart/onlauncher-watch.desktop";
    /// Scripts that some people use for the same thing.
    const OTHERS: [&str; 2] =
        [".local/bin/onlauncher-controller", ".config/systemd/user/onlauncher-controller.service"];

    pub fn state() -> State {
        if std::env::home_dir().is_some_and(|home| is_taken(&home)) {
            return State::Taken;
        }
        match (xdg::program(), xdg::read_from(FILE)) {
            (Err(why), _) | (_, Err(why)) => State::Unavailable(why.to_string()),
            (_, Ok(None)) => State::Off,
            (_, Ok(Some(_))) => State::On,
        }
    }

    pub(super) fn is_taken(home: &Path) -> bool {
        OTHERS.iter().any(|other| home.join(other).exists())
    }

    pub fn set(on: bool) -> io::Result<()> {
        if !on {
            return remove_file(&xdg::file(FILE)?);
        }
        let program = xdg::program()?;
        write(&program, &xdg::file(FILE)?)?;
        start(&program, Some(FLAG))
    }

    fn write(program: &str, entry: &Path) -> io::Result<()> {
        write_atomic(entry, xdg::entry(program, "Open onlauncher with a controller", FLAG).as_bytes())
    }

    /// The new copy only starts at the next login.
    pub fn repair(program: &str) -> io::Result<()> {
        let home = std::env::home_dir().unwrap_or_default();
        repair_entry(program, &xdg::file(FILE)?, &home)
    }

    pub(super) fn repair_entry(program: &str, entry: &Path, home: &Path) -> io::Result<()> {
        if is_taken(home) {
            return Ok(());
        }
        let found = read_file(entry)?.and_then(|content| xdg::parse(&String::from_utf8_lossy(&content)));
        correct(found, program, |program| write(program, entry))
    }

    pub fn open() -> io::Result<()> {
        start(&xdg::program()?, None)
    }

    fn start(program: &str, flag: Option<&str>) -> io::Result<()> {
        let mut child = Command::new(program)
            .args(flag)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

pub(super) use here::repair;
pub use here::{open, state};

pub fn is_wanted() -> bool {
    state() == State::On
}

/// Turns it on or off. It starts at once, and ends by itself after the switch is off.
pub fn set(on: bool) -> io::Result<()> {
    if on && state() == State::Taken {
        return Err(super::unsupported("Something else on this PC already does this."));
    }
    here::set(on)
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use crate::testing::TempDir;

    #[test]
    fn notices_a_helper_that_does_the_same() {
        let home = TempDir::new("taken");
        assert!(!super::here::is_taken(&home.0));
        std::fs::create_dir_all(home.0.join(".local/bin")).unwrap();
        std::fs::write(home.0.join(".local/bin/onlauncher-controller"), "").unwrap();
        assert!(super::here::is_taken(&home.0));
    }

    #[test]
    fn follows_onlauncher_when_it_was_moved() {
        let home = TempDir::new("watch-moved");
        let new = home.program("new/onlauncher").to_string_lossy().into_owned();
        let other = home.program("other/onlauncher").to_string_lossy().into_owned();
        let gone = home.0.join("old/onlauncher").to_string_lossy().into_owned();
        let entry = home.0.join("autostart/onlauncher-watch.desktop");
        let after = |written: String| {
            crate::files::write_atomic(&entry, written.as_bytes()).unwrap();
            super::here::repair_entry(&new, &entry, &home.0).unwrap();
            std::fs::read_to_string(&entry).unwrap()
        };
        let names = |program: &str| super::super::xdg::entry(program, "", super::FLAG);
        let repaired = after(names(&gone));
        assert!(repaired.contains(&new) && repaired.contains(super::FLAG));
        assert_eq!(after(names(&other)), names(&other));
        assert_eq!(after(names(&gone) + "Hidden=true\n"), names(&gone) + "Hidden=true\n");
        home.file(".local/bin/onlauncher-controller", "");
        assert_eq!(after(names(&gone)), names(&gone));
        std::fs::remove_file(home.0.join(".local/bin/onlauncher-controller")).unwrap();
        std::fs::remove_file(&entry).unwrap();
        super::here::repair_entry(&new, &entry, &home.0).unwrap();
        assert!(!entry.exists());
    }
}
