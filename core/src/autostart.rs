//! Starting onlauncher together with the PC. Off until somebody turns it on.
//!
//! The system's own entry is the only record of the choice, so it is read again every time. Only onlauncher's
//! entry is ever written or removed:
//! - Linux: `onlauncher.desktop` in the XDG autostart folder
//! - Windows: the `onlauncher` value of the user's Run key
//! - macOS: a LaunchAgent, which takes effect at the next login
#[cfg(any(target_os = "macos", test))]
mod launch_agent;
#[cfg(any(windows, test))]
mod run_key;
pub mod watcher;
#[cfg(any(not(any(windows, target_os = "macos")), test))]
mod xdg;

use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use launch_agent as system;
#[cfg(windows)]
use run_key as system;
#[cfg(not(any(windows, target_os = "macos")))]
use xdg as system;

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) use xdg::{program, quote as desktop_quote};
/// Other systems have no desktop files.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn program() -> io::Result<String> {
    Err(unsupported("Shortcuts only work on Linux so far."))
}
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn desktop_quote(argument: &str) -> String {
    argument.to_owned()
}

/// Passed to onlauncher when the system starts it, so that it can tell this from being opened by hand.
pub const FLAG: &str = "--autostart";

/// Whether this run was started by the system at login.
pub fn started_with_pc() -> bool {
    std::env::args_os().any(|arg| arg == FLAG)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// On, but for another copy, for example because onlauncher was moved. Turning it on again corrects this.
    OtherProgram(PathBuf),
    /// It cannot be read or cannot work here, and why.
    Unavailable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// Something the user should know even though the entry itself is fine.
    pub note: Option<String>,
}

/// The current state, read from the system. On Linux this may run `systemctl`, so call it from a worker.
pub fn status() -> Status {
    let state = state();
    let note = match state {
        State::Unavailable(_) => None,
        _ => system::program().ok().and_then(|program| system::note(&program)),
    };
    Status { state, note }
}

/// What to add to a desktop's own startup settings when it ignores the entry.
pub fn command() -> Option<String> {
    #[cfg(not(any(windows, target_os = "macos")))]
    return xdg::program().ok().map(|program| xdg::shell_command(&program));
    #[cfg(any(windows, target_os = "macos"))]
    None
}

/// Turns starting with the PC on or off. Turning it on always points the entry at the running program.
pub fn set(on: bool) -> io::Result<()> {
    if on { system::write(&system::program()?) } else { system::remove() }
}

/// Points the entry at the running program when the one it names is gone, for example because onlauncher was moved.
/// Never turns anything on that was off. The program may be on a drive that is slow to answer.
pub fn repair() -> io::Result<()> {
    // The entry on this PC is none of the business of a test copy.
    if crate::desk::only_pretends() {
        return Ok(());
    }
    correct(system::read()?, &system::program()?, system::write)
}

/// `found` is the program named by an active entry.
fn correct(found: Option<String>, program: &str, write: impl FnOnce(&str) -> io::Result<()>) -> io::Result<()> {
    match compare(Ok(found), program) {
        State::OtherProgram(old) if is_gone(&old) => write(program),
        _ => Ok(()),
    }
}

fn state() -> State {
    match system::program() {
        Ok(program) => compare(system::read(), &program),
        Err(why) => State::Unavailable(why.to_string()),
    }
}

/// `found` is the program named by an active entry.
fn compare(found: io::Result<Option<String>>, program: &str) -> State {
    match found {
        Ok(None) => State::Off,
        Ok(Some(found)) if same_file(&found, program) => State::On,
        Ok(Some(found)) => State::OtherProgram(found.into()),
        Err(why) => State::Unavailable(format!("The startup entry could not be read: {why}")),
    }
}

fn same_file(a: &str, b: &str) -> bool {
    if a == b || (cfg!(windows) && a.to_lowercase() == b.to_lowercase()) {
        return true;
    }
    matches!((Path::new(a).canonicalize(), Path::new(b).canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// A bare command name is looked up by the system, so only a full path can be known to be gone.
fn is_gone(program: &Path) -> bool {
    program.is_absolute() && !program.try_exists().unwrap_or(true)
}

/// The path as text. None of the formats can hold control characters, or paths that are not Unicode.
fn text(path: &Path) -> io::Result<String> {
    path.to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| unsupported("The path of onlauncher has characters that a startup entry cannot hold."))
}

fn unsupported(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, why)
}

/// Reads an entry kept in a file; `None` when there is none.
#[cfg(any(not(windows), test))]
fn read_file(file: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(file) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(any(not(windows), test))]
fn remove_file(file: &Path) -> io::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::write_atomic;
    use crate::testing::TempDir;

    #[test]
    fn compares_the_entry_with_the_running_program() {
        assert_eq!(compare(Ok(None), "/a"), State::Off);
        assert_eq!(compare(Ok(Some("/a".into())), "/a"), State::On);
        assert_eq!(compare(Ok(Some("/old/a".into())), "/a"), State::OtherProgram("/old/a".into()));
        assert!(matches!(compare(Err(io::Error::other("no")), "/a"), State::Unavailable(_)));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_the_program_is_the_same_program() {
        let dir = TempDir::new("link");
        let (program, link) = (dir.0.join("onlauncher"), dir.0.join("link"));
        std::fs::write(&program, "").unwrap();
        std::os::unix::fs::symlink(&program, &link).unwrap();
        assert_eq!(compare(Ok(Some(text(&link).unwrap())), &text(&program).unwrap()), State::On);
    }

    #[test]
    fn only_a_missing_full_path_is_gone() {
        let dir = TempDir::new("gone");
        assert!(is_gone(&dir.0.join("onlauncher")));
        assert!(!is_gone(&dir.0));
        assert!(!is_gone(Path::new("onlauncher")));
    }

    #[test]
    fn follows_a_program_that_was_moved() {
        let dir = TempDir::new("moved");
        let entry = dir.0.join("onlauncher.desktop");
        let other = text(&dir.program("other/onlauncher")).unwrap();
        let new = text(&dir.program("new/onlauncher")).unwrap();
        let gone = text(&dir.0.join("old/onlauncher")).unwrap();
        let after = |written: Option<String>| {
            let _ = remove_file(&entry);
            if let Some(written) = written {
                write_atomic(&entry, written.as_bytes()).unwrap();
            }
            let read =
                || Ok::<_, io::Error>(read_file(&entry)?.and_then(|text| xdg::parse(&String::from_utf8_lossy(&text))));
            let write = |program: &str| write_atomic(&entry, xdg::entry(program, "", FLAG).as_bytes());
            correct(read().unwrap(), &new, write).unwrap();
            read().unwrap()
        };
        let names = |program: &str| xdg::entry(program, "", FLAG);
        assert_eq!(after(Some(names(&gone))), Some(new.clone()));
        assert_eq!(after(Some(names(&other))), Some(other.clone()));
        assert_eq!(after(Some(names("onlauncher"))), Some("onlauncher".into()));
        // Off stays off.
        assert_eq!(after(Some(names(&gone) + "Hidden=true\n")), None);
        assert_eq!(after(None), None);
        assert!(!entry.exists());
    }

    #[test]
    fn refuses_paths_no_entry_can_hold() {
        assert!(text(Path::new("/games/on\nlauncher")).is_err());
        assert_eq!(text(Path::new("/my games/ö")).unwrap(), "/my games/ö");
    }

    #[test]
    fn files_are_replaced_and_removed_without_leftovers() {
        let dir = TempDir::new("files");
        let file = dir.0.join("new folder/entry.desktop");
        assert_eq!(read_file(&file).unwrap(), None);
        remove_file(&file).unwrap();
        write_atomic(&file, b"one").unwrap();
        write_atomic(&file, b"two").unwrap();
        assert_eq!(read_file(&file).unwrap().unwrap(), b"two");
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        remove_file(&file).unwrap();
        assert_eq!(read_file(&file).unwrap(), None);
    }
}
