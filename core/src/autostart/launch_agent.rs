//! A LaunchAgent of the current macOS user.
//!
//! The file is only written, never loaded: loading it would start a second onlauncher at once, and unloading it
//! would close the one it started. macOS picks the change up at the next login.
use super::FLAG;
use std::io;

const LABEL: &str = "io.github.orqz.onlauncher";

#[cfg(target_os = "macos")]
pub use agent::{note, program, read, remove, write};

#[cfg(target_os = "macos")]
mod agent {
    use std::io;
    use std::path::PathBuf;

    pub fn program() -> io::Result<String> {
        let path = super::super::text(&std::env::current_exe()?)?;
        if super::is_translocated(&path) {
            return Err(super::super::unsupported(
                "Move onlauncher to the Applications folder first, then open it again.",
            ));
        }
        Ok(path)
    }

    /// macOS gives no way to read its own switch, so the user has to know about it.
    pub fn note(_: &str) -> Option<String> {
        Some("If onlauncher does not start, check that it is allowed under Login Items in System Settings.".into())
    }

    pub fn read() -> io::Result<Option<String>> {
        super::super::read_file(&file()?)?.map_or(Ok(None), |content| super::parse(&content))
    }

    pub fn write(program: &str) -> io::Result<()> {
        crate::files::write_atomic(&file()?, super::plist(program).as_bytes())
    }

    pub fn remove() -> io::Result<()> {
        super::super::remove_file(&file()?)
    }

    fn file() -> io::Result<PathBuf> {
        std::env::home_dir()
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(format!("Library/LaunchAgents/{}.plist", super::LABEL)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "The home folder is unknown."))
    }
}

/// macOS runs a freshly downloaded app from a random folder that is gone after a restart.
fn is_translocated(path: &str) -> bool {
    path.contains("/AppTranslocation/")
}

fn plist(program: &str) -> String {
    let program = program.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // Interactive, because macOS slows other agents down.
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
		<string>{FLAG}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#
    )
}

/// The program an agent starts at login, or `None` when it is switched off.
fn parse(content: &[u8]) -> io::Result<Option<String>> {
    if content.starts_with(b"bplist") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "it was changed to a binary file by another program"));
    }
    let content = String::from_utf8_lossy(content);
    let is_true = |key| value(&content, key).is_some_and(|value| value.starts_with("<true/>"));
    if is_true("Disabled") || !is_true("RunAtLoad") {
        return Ok(None);
    }
    let program = value(&content, "ProgramArguments")
        .and_then(|value| value.strip_prefix("<array>"))
        .and_then(|value| value.trim_start().strip_prefix("<string>"))
        .and_then(|value| value.split_once("</string>"));
    Ok(program.map(|(program, _)| {
        let program = program.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
        program.replace("&amp;", "&")
    }))
}

/// Everything after a key, starting with its value.
fn value<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    content.split_once(&format!("<key>{key}</key>")).map(|(_, rest)| rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = r#"/Applications/<R&D> "it's" &lt; $x/onlauncher.app/Contents/MacOS/onlauncher"#;

    #[test]
    fn reads_back_what_it_writes() {
        let plist = plist(PROGRAM);
        assert!(plist.contains("/&lt;R&amp;D&gt; "));
        assert_eq!(parse(plist.as_bytes()).unwrap().as_deref(), Some(PROGRAM));
    }

    #[test]
    fn an_agent_can_be_switched_off_without_being_deleted() {
        let on = plist(PROGRAM);
        let disabled = on.replace("<dict>", "<dict><key>Disabled</key> <true/>");
        let idle = on.replace("<true/>", "<false/>");
        assert_eq!(parse(disabled.as_bytes()).unwrap(), None);
        assert_eq!(parse(idle.as_bytes()).unwrap(), None);
        assert_eq!(parse(b"").unwrap(), None);
    }

    #[test]
    fn does_not_guess_at_a_binary_file() {
        assert!(parse(b"bplist00...").is_err());
    }

    #[test]
    fn knows_a_temporary_copy() {
        assert!(is_translocated(
            "/private/var/folders/x/T/AppTranslocation/1/d/onlauncher.app/Contents/MacOS/onlauncher"
        ));
        assert!(!is_translocated(PROGRAM));
    }
}
