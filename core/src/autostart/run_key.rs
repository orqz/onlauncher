//! The per-user Run key of Windows.
use super::FLAG;
use std::io;

/// Windows ignores longer commands in the Run key.
const LONGEST: usize = 260;

#[cfg(windows)]
pub use registry::{read, remove, write};

#[cfg(windows)]
pub fn program() -> io::Result<String> {
    super::text(&std::env::current_exe()?)
}

#[cfg(windows)]
pub fn note(_: &str) -> Option<String> {
    None
}

#[cfg(windows)]
mod registry {
    use std::io;
    use windows_registry::CURRENT_USER;

    const NAME: &str = "onlauncher";
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where Task Manager and Settings remember which entries were switched off.
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    pub fn read() -> io::Result<Option<String>> {
        let Some(command) = found(CURRENT_USER.open(RUN).and_then(|key| key.get_string(NAME)))? else {
            return Ok(None);
        };
        let approval = found(CURRENT_USER.open(APPROVED).and_then(|key| key.get_bytes(NAME)))?;
        Ok(super::parse(&command).filter(|_| !super::switched_off(approval.as_deref())))
    }

    pub fn write(program: &str) -> io::Result<()> {
        let command = super::command(program)?;
        CURRENT_USER.create(RUN)?.set_string(NAME, command)?;
        // Without this, an entry once switched off in Task Manager would stay off.
        forget(APPROVED)
    }

    pub fn remove() -> io::Result<()> {
        forget(RUN)?;
        forget(APPROVED)
    }

    fn forget(path: &str) -> io::Result<()> {
        let key = CURRENT_USER.options().read().write().open(path);
        found(key.and_then(|key| key.remove_value(NAME))).map(|_| ())
    }

    fn found<T>(result: windows_registry::Result<T>) -> io::Result<Option<T>> {
        match result.map_err(io::Error::from) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// A Windows path never holds a quotation mark, so quotes around it are enough.
fn command(program: &str) -> io::Result<String> {
    let command = format!("\"{program}\" {FLAG}");
    if command.encode_utf16().count() > LONGEST {
        return Err(super::unsupported("The path of onlauncher is too long for Windows to start it by itself."));
    }
    Ok(command)
}

fn parse(command: &str) -> Option<String> {
    let command = command.trim_start();
    let program = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next(),
        None => command.split_whitespace().next(),
    };
    program.filter(|program| !program.is_empty()).map(str::to_owned)
}

/// An odd first byte means off. Windows does not document this, but Task Manager has always written it that way.
fn switched_off(approval: Option<&[u8]>) -> bool {
    approval.and_then(<[u8]>::first).is_some_and(|flags| flags & 1 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_writes() {
        let program = r"C:\Program Files\100% on & off\onlauncher.exe";
        let command = command(program).unwrap();
        assert_eq!(command, r#""C:\Program Files\100% on & off\onlauncher.exe" --autostart"#);
        assert_eq!(parse(&command).as_deref(), Some(program));
    }

    #[test]
    fn reads_entries_written_by_hand() {
        assert_eq!(parse(r"C:\onlauncher.exe --windowed").as_deref(), Some(r"C:\onlauncher.exe"));
        assert_eq!(parse("  "), None);
        assert_eq!(parse("\"\""), None);
    }

    #[test]
    fn refuses_a_command_windows_would_ignore() {
        assert!(command(&"a".repeat(LONGEST)).is_err());
    }

    #[test]
    fn respects_task_manager() {
        assert!(switched_off(Some(&[3, 0, 0, 0])));
        assert!(!switched_off(Some(&[2, 0, 0, 0])));
        assert!(!switched_off(Some(&[])));
        assert!(!switched_off(None));
    }
}
