//! A desktop file in the XDG autostart folder.
//!
//! Desktops start these files themselves. Bare compositors such as Hyprland, Sway or i3 do not, unless a session
//! manager such as uwsm starts systemd's `xdg-desktop-autostart.target` for them.
use super::{FLAG, unsupported};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

const FILE: &str = "autostart/onlauncher.desktop";
const WHAT: &str = "Start onlauncher with the PC";

/// Desktops that start XDG autostart files, as named in `XDG_CURRENT_DESKTOP`.
const DESKTOPS: [&str; 13] = [
    "budgie",
    "cinnamon",
    "dde",
    "deepin",
    "gnome",
    "kde",
    "lxde",
    "lxqt",
    "mate",
    "pantheon",
    "unity",
    "x-cinnamon",
    "xfce",
];

pub fn program() -> io::Result<String> {
    if Path::new("/.flatpak-info").exists() {
        return Err(unsupported(
            "The Flatpak version cannot do this yet: a sandboxed app has to ask the desktop's Background portal.",
        ));
    }
    let path = locate(std::env::current_exe()?, |name| std::env::var_os(name));
    check(super::text(&path)?)
}

/// Both characters can be written by the rules, but GLib and systemd then fail to find a program with `%` in its
/// path, and systemd one with `\`.
fn check(path: String) -> io::Result<String> {
    if path.contains(['%', '\\']) {
        return Err(unsupported(
            "Linux desktops cannot start a program with % or \\ in its path. Move onlauncher to another folder.",
        ));
    }
    Ok(path)
}

/// The file to start next time, which is not always the running one.
fn locate(exe: PathBuf, var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    // An AppImage runs from a mount that is gone after it closes. The variables are inherited by everything an
    // AppImage starts, so they only count when this program lies inside that mount.
    if let (Some(image), Some(mount)) = (var("APPIMAGE").map(PathBuf::from), var("APPDIR"))
        && !mount.is_empty()
        && image.is_absolute()
        && exe.starts_with(&mount)
    {
        return image;
    }
    // Linux adds this when the file was replaced by an update while running.
    match exe.to_str().and_then(|path| path.strip_suffix(" (deleted)")) {
        Some(path) if !exe.exists() => path.into(),
        _ => exe,
    }
}

pub fn read() -> io::Result<Option<String>> {
    read_from(FILE)
}

/// The same for another entry of onlauncher, by its place in the folder for settings.
pub fn read_from(entry: &str) -> io::Result<Option<String>> {
    Ok(super::read_file(&file(entry)?)?.and_then(|content| parse(&String::from_utf8_lossy(&content))))
}

pub fn write(program: &str) -> io::Result<()> {
    super::write_file(&file(FILE)?, &entry(program, WHAT, FLAG))
}

pub fn remove() -> io::Result<()> {
    super::remove_file(&file(FILE)?)
}

/// Says so when nothing on this desktop seems to start the entry.
pub fn note(program: &str) -> Option<String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if starts_entries(&desktop) || target_is_active() {
        return None;
    }
    let desktop = desktop.split(':').find(|name| !name.is_empty()).unwrap_or("This desktop");
    Some(format!(
        "{desktop} does not seem to run startup entries by itself. If onlauncher does not start, add this command to \
         its own startup settings: {}",
        shell_command(program)
    ))
}

fn starts_entries(desktops: &str) -> bool {
    desktops.split(':').any(|name| DESKTOPS.contains(&name.to_lowercase().as_str()))
}

fn target_is_active() -> bool {
    use std::process::{Command, Stdio};
    Command::new("systemctl")
        .args(["--user", "--quiet", "is-active", "xdg-desktop-autostart.target"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub fn shell_command(program: &str) -> String {
    format!("'{}' {FLAG}", program.replace('\'', r"'\''"))
}

pub fn file(entry: &str) -> io::Result<PathBuf> {
    file_in(entry, std::env::var_os("XDG_CONFIG_HOME"), std::env::home_dir())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "The home folder is unknown."))
}

fn file_in(entry: &str, config: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    // The specification says to ignore a relative path.
    let config = config.map(PathBuf::from).filter(|dir| dir.is_absolute());
    let config = config.or_else(|| home.filter(|dir| dir.is_absolute()).map(|dir| dir.join(".config")))?;
    Some(config.join(entry))
}

pub fn entry(program: &str, what: &str, flag: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=onlauncher\nComment={what}\nExec={} {flag}\n\
         Terminal=false\n",
        quote(program)
    )
}

/// Quotes one argument of `Exec`, then escapes the result the way every value of a desktop file is.
pub fn quote(argument: &str) -> String {
    let mut quoted = String::from("\"");
    for c in argument.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted.replace('\\', r"\\")
}

/// The program an entry starts, or `None` when the entry is switched off.
fn parse(content: &str) -> Option<String> {
    let lines = content.lines().map(str::trim).skip_while(|line| *line != "[Desktop Entry]").skip(1);
    let mut exec = None;
    for (key, value) in lines.take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once('=')) {
        match (key.trim_end(), value.trim_start()) {
            // Desktop settings switch an entry off with one of these instead of deleting it.
            ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false") => return None,
            ("Exec", value) => exec = first_argument(&unescape(value)),
            _ => {}
        }
    }
    exec
}

fn unescape(value: &str) -> String {
    let mut text = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('\\') | None => text.push('\\'),
            Some(other) => text.extend(['\\', other]),
        }
    }
    text
}

fn first_argument(command: &str) -> Option<String> {
    let mut argument = String::new();
    let mut quoted = false;
    let mut chars = command.trim_start().chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' => argument.extend(chars.next()),
            c if c.is_whitespace() && !quoted => break,
            c => argument.push(c),
        }
    }
    Some(argument.replace("%%", "%")).filter(|argument| !argument.is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    const ODD: &str = r#"/my games/100% "fun" $HOME `x` \n back\slash 'ö'/onlauncher"#;

    #[test]
    fn quotes_by_the_desktop_entry_rules() {
        assert_eq!(quote("/my games/onlauncher"), r#""/my games/onlauncher""#);
        assert_eq!(quote(r"/a$b\c%d"), r#""/a\\$b\\\\c%%d""#);
    }

    #[test]
    fn reads_back_what_it_writes() {
        for program in ["/usr/bin/onlauncher", "/my games/onlauncher", ODD] {
            assert_eq!(parse(&entry(program, WHAT, FLAG)).as_deref(), Some(program));
        }
    }

    #[test]
    fn refuses_what_desktops_cannot_start() {
        assert!(check("/100%/onlauncher".into()).is_err());
        assert!(check(r"/back\slash/onlauncher".into()).is_err());
        assert!(check(r#"/a=b "c" $d/onlauncher"#.into()).is_ok());
    }

    #[test]
    fn an_entry_can_be_switched_off_without_being_deleted() {
        let on = entry("/usr/bin/onlauncher", WHAT, FLAG);
        assert_eq!(parse(&format!("{on}Hidden=true\n")), None);
        assert_eq!(parse(&format!("{on}X-GNOME-Autostart-enabled = false\n")), None);
        assert!(parse(&format!("{on}Hidden=false\n")).is_some());
        assert!(parse(&format!("{on}[Desktop Action x]\nHidden=true\n")).is_some());
    }

    #[test]
    fn reads_entries_written_by_hand() {
        assert_eq!(parse("# mine\n[Desktop Entry]\nExec = /opt/onlauncher --windowed").unwrap(), "/opt/onlauncher");
        assert_eq!(parse("[Desktop Entry]\nName=onlauncher"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn finds_the_autostart_folder() {
        let home = || Some(PathBuf::from("/home/me"));
        let default = Some(PathBuf::from("/home/me/.config/autostart/onlauncher.desktop"));
        assert_eq!(file_in(FILE, Some("/cfg".into()), home()), Some("/cfg/autostart/onlauncher.desktop".into()));
        assert_eq!(file_in(FILE, None, home()), default);
        assert_eq!(file_in(FILE, Some("".into()), home()), default);
        assert_eq!(file_in(FILE, Some("relative".into()), home()), default);
        assert_eq!(file_in(FILE, None, None), None);
    }

    #[test]
    fn starts_the_appimage_and_not_its_mount() {
        let vars = |name: &str| match name {
            "APPIMAGE" => Some("/apps/onlauncher.AppImage".into()),
            "APPDIR" => Some("/tmp/.mount_onl".into()),
            _ => None,
        };
        assert_eq!(locate("/tmp/.mount_onl/usr/bin/onlauncher".into(), vars), Path::new("/apps/onlauncher.AppImage"));
        assert_eq!(locate("/usr/bin/onlauncher".into(), vars), Path::new("/usr/bin/onlauncher"));
    }

    #[test]
    fn sees_through_a_replaced_program() {
        let dir = TempDir::new("replaced");
        let gone = dir.0.join("onlauncher (deleted)");
        assert_eq!(locate(gone.clone(), |_| None), dir.0.join("onlauncher"));
        std::fs::write(&gone, "").unwrap();
        assert_eq!(locate(gone.clone(), |_| None), gone);
    }

    #[test]
    fn knows_which_desktops_start_entries() {
        for desktop in ["KDE", "ubuntu:GNOME", "X-Cinnamon"] {
            assert!(starts_entries(desktop), "{desktop}");
        }
        for desktop in ["Hyprland", "sway", "niri", "i3", ""] {
            assert!(!starts_entries(desktop), "{desktop}");
        }
    }

    #[test]
    fn the_suggested_command_is_safe_to_paste() {
        assert_eq!(shell_command("/it's $me/onlauncher"), r"'/it'\''s $me/onlauncher' --autostart");
    }
}
