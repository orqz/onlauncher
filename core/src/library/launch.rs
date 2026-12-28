use super::options;
use crate::emulators::host::{Host, Os, extension, may_run, name_of};
use crate::emulators::{Invocation, rom_command};
use crate::model::*;
use crate::overlay::anticheat;
use crate::play::{Before, Session, collect};
use crate::saves;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Store addresses that may be handed to the system. Anything else could start any program.
const SCHEMES: &[&str] =
    &["steam", "com.epicgames.launcher", "heroic", "lutris", "uplay", "goggalaxy", "itch", "amazon-games"];

/// Why a game was not started, in a sentence for the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// The user wants a copy of the saves before each start, and it could not be made.
    Saves(String),
    Failed(String),
}

impl From<String> for Refused {
    fn from(reason: String) -> Self {
        Refused::Failed(reason)
    }
}

/// Starts a game, and returns what is needed to follow it. With `anyway` it also starts without the copy of the saves
/// that the user wants.
pub fn launch(game: &Game, config: &Config, anyway: bool) -> Result<Session, Refused> {
    let host = Host::current();
    let plan = options::plan(game, config, &host, anticheat::check)?;
    let mut note = plan.note;
    if !anyway
        && config.starts.get(&game.id).is_some_and(|options| options.backup)
        && let Some(reason) = saves::before_start(game, config).map_err(Refused::Saves)?
    {
        note = Some(format!("The saves were not backed up. {reason}"));
    }
    if crate::desk::only_pretends() {
        return Ok(Session::pretend());
    }
    let before = Before::now(game);
    let child = start(plan.game, &plan.env).inspect_err(|_| before.call_off())?;
    if let Some(program) = plan.beside {
        match start(program, &plan.env) {
            Ok(child) => collect(child),
            Err(reason) => note = Some(reason),
        }
    }
    Ok(Session::new(game, child, before, note))
}

pub fn open_url(url: &str) -> Result<(), String> {
    open(web_command(url, &Host::current())?)
}

/// Opens Steam's own window with the options of a game. Nothing is changed.
pub fn open_steam_options(game: &Game) -> Result<(), String> {
    let id = game.steam_appid.filter(|_| game.source == Source::Steam).ok_or("This game is not from Steam.")?;
    open_store(&format!("steam://gameproperties/{id}"), &game.title)
}

pub fn open_folder(folder: &Path) -> Result<(), String> {
    let folder = folder.canonicalize().map_err(|_| missing(folder))?;
    if !folder.is_dir() {
        return Err(missing(&folder));
    }
    let host = Host::current();
    let folder = folder.to_string_lossy();
    if host.os == Os::Windows {
        // Explorer does not understand the form that resolved paths have on Windows.
        let folder = folder.strip_prefix(r"\\?\").unwrap_or(&folder);
        return open(Invocation { program: "explorer.exe".into(), args: vec![folder.into()], dir: None });
    }
    open(opener(&folder, &host)?)
}

/// Opens a store's page or dialog. Unlike [`launch`], this starts no game.
pub(crate) fn open_store(uri: &str, title: &str) -> Result<(), String> {
    open(store_command(uri, title, &Host::current())?)
}

/// Starts a launcher to show something, not a game.
pub(super) fn start_program(program: &Path, args: Vec<String>) -> Result<(), String> {
    let host = Host::current();
    let made = Invocation::program(&installed(program, &host)?, args.into_iter().map(OsString::from).collect(), &host)?;
    open(made)
}

fn store_command(uri: &str, title: &str, host: &Host) -> Result<Invocation, String> {
    let known = uri.split_once(':').is_some_and(|(scheme, _)| SCHEMES.iter().any(|s| s.eq_ignore_ascii_case(scheme)));
    if !known || !is_plain(uri) {
        return Err(format!("{title} has an address onlauncher does not trust."));
    }
    opener(uri, host)
}

pub(super) fn command_for(game: &Game, config: &Config, host: &Host) -> Result<Invocation, String> {
    match &game.launch {
        LaunchTarget::Uri(uri) => {
            let usual = store_command(uri, &game.title, host)?;
            Ok(start_steam_hidden(uri, host).unwrap_or(usual))
        }
        LaunchTarget::Exe { path, args } => {
            let args = args.iter().map(OsString::from).collect();
            let mut made = Invocation::program(&installed(path, host)?, args, host)?;
            // Shortcuts can name another folder than the program's own.
            let dir = match game.source {
                Source::Local => game.install_dir.clone(),
                Source::Gog => super::stores::gog_dir(&game.id),
                _ => None,
            };
            if let Some(dir) = dir.filter(|dir| dir.is_dir()) {
                made.dir = Some(dir);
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

/// Starts Steam in the background with this address, unless it is open already. Otherwise it would show its own window.
#[cfg(target_os = "linux")]
fn start_steam_hidden(uri: &str, host: &Host) -> Option<Invocation> {
    const FLATPAK: &str = "com.valvesoftware.Steam";
    if !uri.starts_with("steam://") {
        return None;
    }
    let (program, first) = match host.which("steam") {
        Some(steam) => (steam, vec![]),
        None if host.has_flatpak(FLATPAK) => (host.which("flatpak")?, vec!["run", FLATPAK]),
        None => return None,
    };
    let args = first.into_iter().chain(["-silent", uri]).map(OsString::from).collect();
    (!crate::play::steam_runs()).then_some(Invocation { program, args, dir: None })
}

#[cfg(not(target_os = "linux"))]
fn start_steam_hidden(_: &str, _: &Host) -> Option<Invocation> {
    None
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

/// Hands an address, or a folder except on Windows, to the system without a shell in between.
fn opener(address: &str, host: &Host) -> Result<Invocation, String> {
    let (program, first) = match host.os {
        Os::Linux => (host.which("xdg-open").ok_or("xdg-open is missing; install xdg-utils.")?, None),
        Os::Mac => ("/usr/bin/open".into(), None),
        Os::Windows => (PathBuf::from("rundll32.exe"), Some("url.dll,FileProtocolHandler")),
    };
    Ok(Invocation { program, args: first.into_iter().chain([address]).map(OsString::from).collect(), dir: None })
}

/// Bare names, as in shortcuts, are looked up in `PATH`.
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

fn open(invocation: Invocation) -> Result<(), String> {
    // Tests must not open the user's browser.
    if crate::desk::only_pretends() {
        return Ok(());
    }
    start(invocation, &[]).map(collect)
}

fn start(invocation: Invocation, env: &[(OsString, OsString)]) -> Result<Child, String> {
    let name = name_of(&invocation.program);
    let mut command = Command::new(&invocation.program);
    command.args(&invocation.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(dir) = &invocation.dir {
        command.current_dir(dir);
    }
    command.envs(env.iter().map(|(name, value)| (name, value)));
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
    use crate::emulators::host::test_host;
    use crate::testing::TempDir;

    fn game(launch: LaunchTarget) -> Game {
        Game::new("x", "Cake", Source::Local, launch)
    }

    fn command(launch: LaunchTarget, host: &Host) -> Result<Invocation, String> {
        command_for(&game(launch), &Config::default(), host)
    }

    #[test]
    fn a_failed_copy_of_the_saves_stops_the_start() {
        let dir = TempDir::new("launch-unsaved");
        let game = game(LaunchTarget::Exe { path: dir.program("cake"), args: vec![] });
        let mut config = Config::default();
        let options = StartOptions { backup: true, save_folder: Some(dir.0.join("gone")), ..Default::default() };
        config.set_start(&game.id, options);
        assert!(matches!(launch(&game, &config, false), Err(Refused::Saves(_))));
        // Having no saves yet is no reason to stop.
        std::fs::create_dir(dir.0.join("gone")).unwrap();
        assert_eq!(saves::before_start(&game, &config), Ok(None));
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
    fn tests_open_no_browser() {
        let missing = || Invocation { program: "/none/browser".into(), args: vec![], dir: None };
        assert!(start(missing(), &[]).is_err());
        assert_eq!(open(missing()), Ok(()));
    }

    #[cfg(unix)]
    #[test]
    fn no_library_can_make_a_test_start_a_real_program() {
        let dir = TempDir::new("no-start");
        let trace = dir.0.join("trace");
        let touch = Host::current().which("touch").unwrap();
        let exe = |path: PathBuf| LaunchTarget::Exe { path, args: vec![trace.to_string_lossy().into()] };
        let can_open = Host::current().os != Os::Linux || Host::current().which("xdg-open").is_some();
        let begin = |launch: LaunchTarget| super::launch(&game(launch), &Config::default(), true);
        assert!(begin(exe(touch)).unwrap().is_pretend());
        // Fails where nothing opens such addresses.
        for uri in ["steam://rungameid/10", "heroic://launch/cake", "com.epicgames.launcher://apps/cake?action=launch"]
        {
            assert!(begin(LaunchTarget::Uri(uri.into())).is_ok_and(|session| session.is_pretend()) == can_open);
        }
        assert!(!trace.exists());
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

    /// `true` is the only real program that is started here. It ends at once.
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
        start(Invocation { program: "true".into(), args: vec![], dir: None }, &[]).map(collect).unwrap();
        for _ in 0..100 {
            if children() == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the finished program was never collected");
    }
}
