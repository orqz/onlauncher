//! Starts games and opens web pages.
use crate::emulators::host::{Host, Os, extension, may_run, name_of};
use crate::emulators::{Invocation, rom_command};
use crate::model::*;
use crate::overlay;
use crate::play::{Before, Session, collect};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Store addresses that may be handed to the system. Anything else could start any program.
const SCHEMES: &[&str] = &["steam", "com.epicgames.launcher", "heroic", "lutris", "uplay", "goggalaxy"];

/// Starts a game, and returns what is needed to follow it. The error is a sentence that can be
/// shown to the user.
pub fn launch(game: &Game, config: &Config) -> Result<Session, String> {
    let host = Host::current();
    let mut command = command_for(game, config, &host)?;
    let hud = overlay::prepare(game, config, &host, &mut command);
    let before = Before::now();
    Ok(Session::new(game, start(command, hud)?, before))
}

/// Opens an https address in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    start(web_command(url, &Host::current())?, None).map(collect)
}

/// Opens a store's page or dialog. Unlike [`launch`], this starts no game.
pub(super) fn open_store(uri: &str, title: &str) -> Result<(), String> {
    start(store_command(uri, title, &Host::current())?, None).map(collect)
}

fn store_command(uri: &str, title: &str, host: &Host) -> Result<Invocation, String> {
    let known = uri.split_once(':').is_some_and(|(scheme, _)| SCHEMES.iter().any(|s| s.eq_ignore_ascii_case(scheme)));
    if !known || !is_plain(uri) {
        return Err(format!("{title} has an address onlauncher does not trust."));
    }
    opener(uri, host)
}

fn command_for(game: &Game, config: &Config, host: &Host) -> Result<Invocation, String> {
    match &game.launch {
        LaunchTarget::Uri(uri) => store_command(uri, &game.title, host),
        LaunchTarget::Exe { path, args } => {
            let args = args.iter().map(OsString::from).collect();
            let mut made = Invocation::program(&installed(path, host)?, args, host)?;
            // Shortcuts can name another folder than the program's own.
            if game.source == Source::Local
                && let Some(dir) = game.install_dir.as_ref().filter(|dir| dir.is_dir())
            {
                made.dir = Some(dir.clone());
            }
            Ok(made)
        }
        LaunchTarget::Rom { path, system } => {
            if !path.exists() {
                return Err(missing(path));
            }
            rom_command(path, system, config, host)
        }
    }
}

fn web_command(url: &str, host: &Host) -> Result<Invocation, String> {
    let address = url.get(..8).filter(|start| start.eq_ignore_ascii_case("https://")).map(|_| &url[8..]);
    if !address.is_some_and(|a| a.starts_with(|c: char| c.is_ascii_alphanumeric())) || !is_plain(url) {
        return Err("Only secure web pages can be opened.".into());
    }
    opener(url, host)
}

/// Real addresses have everything else percent-encoded.
fn is_plain(address: &str) -> bool {
    address.chars().all(|c| c.is_ascii_graphic() && !"\"'`<>\\^{}|".contains(c))
}

/// Hands an address to the system without a shell in between.
fn opener(address: &str, host: &Host) -> Result<Invocation, String> {
    let (program, first) = match host.os {
        Os::Linux => {
            (host.which("xdg-open").ok_or("xdg-open is missing, so links cannot be opened; install xdg-utils.")?, None)
        }
        Os::Mac => ("/usr/bin/open".into(), None),
        Os::Windows => (PathBuf::from("rundll32.exe"), Some("url.dll,FileProtocolHandler")),
    };
    Ok(Invocation { program, args: first.into_iter().chain([address]).map(OsString::from).collect(), dir: None })
}

/// Checks that a program is there and may run. Bare names, as in shortcuts, are looked up in `PATH`.
fn installed(path: &Path, host: &Host) -> Result<PathBuf, String> {
    if path.components().count() == 1 && !path.exists() {
        return host.which(&path.to_string_lossy()).ok_or_else(|| format!("{} is not installed.", name_of(path)));
    }
    if !path.exists() {
        return Err(missing(path));
    }
    if extension(path) != "exe" && !may_run(path) {
        return Err(format!("{} is not allowed to run yet, so mark it as executable first.", name_of(path)));
    }
    Ok(path.to_owned())
}

fn missing(path: &Path) -> String {
    format!("{} is no longer there; it may have been moved or its drive is not connected.", name_of(path))
}

/// `hud` holds the settings for the overlay, when the program shows one.
fn start(invocation: Invocation, hud: Option<PathBuf>) -> Result<Child, String> {
    let name = name_of(&invocation.program);
    let mut command = Command::new(&invocation.program);
    command.args(&invocation.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(dir) = &invocation.dir {
        command.current_dir(dir);
    }
    if let Some(hud) = hud {
        command.env("MANGOHUD_CONFIGFILE", hud);
    }
    // Its own group, so stopping onlauncher from a terminal leaves the game running.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NEW_PROCESS_GROUP);
    }
    command.spawn().map_err(|error| explain(&error, &name))
}

fn explain(error: &std::io::Error, name: &str) -> String {
    const NEEDS_ADMIN: i32 = 740;
    if cfg!(windows) && error.raw_os_error() == Some(NEEDS_ADMIN) {
        return format!("{name} needs administrator rights, so start it from Windows instead.");
    }
    match error.kind() {
        std::io::ErrorKind::NotFound => format!("{name} could not be found."),
        std::io::ErrorKind::PermissionDenied => {
            format!("{name} is not allowed to run on this computer.")
        }
        _ => format!("{name} could not be started."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::{TempDir, test_host};

    fn game(launch: LaunchTarget) -> Game {
        Game {
            id: "x".into(),
            title: "Cake".into(),
            source: Source::Local,
            platform: "PC".into(),
            launch,
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
        }
    }

    fn command(launch: LaunchTarget, host: &Host) -> Result<Invocation, String> {
        command_for(&game(launch), &Config::default(), host)
    }

    #[test]
    fn opens_only_known_addresses() {
        let dir = TempDir::new("uri");
        let opener = dir.program("bin/xdg-open");
        let host = test_host(&dir.0);
        let uri = |text: &str| command(LaunchTarget::Uri(text.into()), &host);
        let epic = "com.epicgames.launcher://apps/a%3Ab?action=launch&silent=true";
        assert_eq!(uri(epic).unwrap(), Invocation { program: opener, args: vec![epic.into()], dir: None });
        assert!(uri("steam://rungameid/10").is_ok());
        for bad in ["file:///etc/passwd", "https://example.com", "steam", "steam://a b", "steam://\"x\"", "-steam://x"]
        {
            assert!(uri(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn web_pages_must_be_secure() {
        let dir = TempDir::new("web");
        dir.program("bin/xdg-open");
        let host = test_host(&dir.0);
        assert!(web_command("https://example.com/watch?v=1&t=2", &host).is_ok());
        for bad in ["http://example.com", "https://", "https:///x", "https://a b", "javascript:alert(1)", "é"] {
            assert!(web_command(bad, &host).is_err(), "{bad}");
        }
        let windows = Host { os: Os::Windows, ..host };
        assert_eq!(web_command("https://example.com", &windows).unwrap().args[0], "url.dll,FileProtocolHandler");
    }

    #[test]
    fn programs_start_in_their_folder() {
        let dir = TempDir::new("exe");
        let host = test_host(&dir.0);
        let path = dir.program("games/cake");
        let made = command(LaunchTarget::Exe { path: path.clone(), args: vec!["a b".into()] }, &host).unwrap();
        assert_eq!(made, Invocation { program: path, args: vec!["a b".into()], dir: Some(dir.0.join("games")) });
        assert!(
            command(LaunchTarget::Exe { path: dir.0.join("gone"), args: vec![] }, &host)
                .unwrap_err()
                .contains("no longer")
        );
        assert!(
            command(LaunchTarget::Exe { path: "nope".into(), args: vec![] }, &host)
                .unwrap_err()
                .contains("not installed")
        );
    }

    #[test]
    fn shortcuts_choose_their_folder() {
        let dir = TempDir::new("start-in");
        let host = test_host(&dir.0);
        dir.program("bin/wine");
        let folder = dir.0.join("games");
        std::fs::create_dir_all(&folder).unwrap();
        let launch = LaunchTarget::Exe { path: "wine".into(), args: vec!["cake.exe".into()] };
        let mut shortcut = game(launch);
        let start_in = |game: &Game| command_for(game, &Config::default(), &host).unwrap().dir;
        shortcut.install_dir = Some(folder.clone());
        assert_eq!(start_in(&shortcut), Some(folder));
        shortcut.install_dir = Some(dir.0.join("gone"));
        assert_eq!(start_in(&shortcut), Some(dir.0.join("bin")));
    }

    #[test]
    fn windows_programs_prefer_proton() {
        let dir = TempDir::new("proton");
        let host = test_host(&dir.0);
        let exe = dir.file("games/cake.exe", b"MZ");
        let launch = || LaunchTarget::Exe { path: exe.clone(), args: vec![] };
        assert!(command(launch(), &host).unwrap_err().contains("Wine or Proton"));
        let wine = dir.program("bin/wine");
        assert_eq!(command(launch(), &host).unwrap().program, wine);
        let umu = dir.program("bin/umu-run");
        let made = command(launch(), &host).unwrap();
        assert_eq!(made, Invocation { program: umu, args: vec![exe.clone().into()], dir: Some(dir.0.join("games")) });
        let windows = Host { os: Os::Windows, ..host };
        assert_eq!(command(launch(), &windows).unwrap().program, exe);
    }

    /// `true` is the one real program here: it ends at once and shows nothing.
    #[cfg(target_os = "linux")]
    #[test]
    fn leaves_no_zombies() {
        let children = || {
            let me = std::process::id().to_string();
            let stats = Path::new("/proc")
                .read_dir()
                .unwrap()
                .flatten()
                .filter_map(|p| std::fs::read_to_string(p.path().join("stat")).ok());
            stats
                .filter(|s| {
                    s.contains("(true)") && s.rsplit(')').next().unwrap().split_whitespace().nth(1) == Some(&me)
                })
                .count()
        };
        start(Invocation { program: "true".into(), args: vec![], dir: None }, None).map(collect).unwrap();
        for _ in 0..100 {
            if children() == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the finished program was never collected");
    }
}
