//! The entry that starts the small copy of onlauncher which waits for the buttons of a controller.
//!
//! Only on Linux: other systems tell about controllers only while the window that asks is in front.
use std::io;

pub const FLAG: &str = "--watch-controller";

/// What the settings show.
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
}

#[cfg(not(any(windows, target_os = "macos")))]
mod here {
    use super::{
        super::{remove_file, xdg},
        *,
    };
    use crate::files::write_atomic;
    use std::{
        path::Path,
        process::{Command, Stdio},
    };

    const FILE: &str = "autostart/onlauncher-watch.desktop";
    /// A helper that some have from before this was built in.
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
        write_atomic(&xdg::file(FILE)?, xdg::entry(&program, "Open onlauncher with a controller", FLAG).as_bytes())?;
        start(&program, Some(FLAG))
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
        // Nothing of it stays behind when it ends first.
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

pub use here::{open, state};

pub fn is_wanted() -> bool {
    state() == State::On
}

/// Turns it on or off. It starts at once and not only at the next login, and ends by itself.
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
}
