//! Numbers such as the frame rate on top of a running game.
//!
//! MangoHud measures and draws, inside the game's own picture, so the screen
//! still gets that picture directly. What is ours is the look and the way in:
//!
//! - Programs onlauncher starts itself run through the `mangohud` command.
//! - Steam and Heroic start games themselves and pass nothing on from us. They
//!   do tell every game its own number in an environment variable, and Vulkan
//!   can load a layer for one value of one variable. So a small layer of our own
//!   is registered for just the game being started; see `layer.c`.
//!
//! Games with anti-cheat are left alone, and so is everything not started here.
pub(crate) mod anticheat;
mod hud;

use crate::emulators::Invocation;
use crate::emulators::host::{Host, Os, name_of};
use crate::library;
use crate::model::*;
use anticheat::Verdict;
pub use hud::HOTKEY;
use std::io;
use std::path::{Path, PathBuf};

/// Whether the overlay will show in a game, and if not, why.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Off,
    Ready,
    /// Ready, unless the game draws with OpenGL. Then it needs [`steam_launch_option`].
    ReadyForVulkan,
    /// The reason, as a sentence for the user.
    Not(String),
}

#[cfg(target_os = "linux")]
static LAYERS: [(&str, &[u8]); 2] = [
    ("x86_64", include_bytes!(concat!(env!("OUT_DIR"), "/layer64.so"))),
    ("x86", include_bytes!(concat!(env!("OUT_DIR"), "/layer32.so"))),
];
#[cfg(not(target_os = "linux"))]
static LAYERS: [(&str, &[u8]); 0] = [];

/// Reads the game's folder and may go online, so call it from a background thread.
pub fn status(game: &Game, config: &Config) -> Status {
    status_on(game, config, &Host::current(), anticheat::check)
}

fn status_on(game: &Game, config: &Config, host: &Host, check: fn(&Game) -> Verdict) -> Status {
    let no = |reason: &str| Status::Not(reason.into());
    if !wanted(game, config) {
        return Status::Off;
    }
    if let Err(reason) = available_on(host) {
        return Status::Not(reason);
    }
    let way_in = match &game.launch {
        LaunchTarget::Uri(uri) => {
            if marker(game).is_none() {
                return no(if uri.starts_with("lutris:") {
                    "Lutris has its own switch for this, called FPS counter (MangoHud)."
                } else {
                    "The overlay does not work with this launcher."
                });
            }
            if game.install_dir.as_deref().is_some_and(in_sandbox) {
                return no("The overlay does not work with the Flatpak or Snap version of this launcher.");
            }
            Status::ReadyForVulkan
        }
        _ if library::way(game) == library::Way::Store => return no("The overlay does not work with this launcher."),
        _ => Status::Ready,
    };
    match check(game) {
        Verdict::Clear => way_in,
        Verdict::Protected(name) => Status::Not(format!("The overlay stays out of this game because it uses {name}.")),
        Verdict::Unknown => no("The overlay stays out of this game because it could not be checked for anti-cheat."),
    }
}

/// The choice for this game, or else for all games.
fn wanted(game: &Game, config: &Config) -> bool {
    config.starts.get(&game.id).and_then(|start| start.overlay).unwrap_or(config.overlay.on)
}

/// Whether this computer can show the overlay at all, and if not, why.
pub fn available() -> Result<(), String> {
    available_on(&Host::current())
}

fn available_on(host: &Host) -> Result<(), String> {
    if host.os != Os::Linux {
        return Err("The overlay only works on Linux so far.".into());
    }
    if host.which("mangohud").is_none() {
        return Err("The overlay needs MangoHud, which is not installed.".into());
    }
    Ok(())
}

/// For games from Steam that draw with OpenGL: what to paste into the game's launch options.
pub fn steam_launch_option() -> String {
    format!("MANGOHUD_CONFIGFILE=\"{}\" mangohud %command%", settings_file().display())
}

/// Brings the files on disk in line with the settings. A running game follows within a second.
pub fn apply(config: &Config) -> io::Result<()> {
    if !config.overlay.on {
        leave(&layer_dir())?;
        if !settings_file().exists() {
            return Ok(());
        }
    }
    // These are the settings to keep from now on.
    let _ = std::fs::remove_file(changed());
    write_settings(&config.overlay)
}

/// Shows or hides the numbers in the game that runs, if it was started with them. The settings stay as they are.
pub fn show(config: &Config, shown: bool) -> io::Result<()> {
    std::fs::create_dir_all(folder())?;
    keep(&settings_file(), &changed())?;
    write_settings(&Overlay { on: shown, ..config.overlay.clone() })
}

/// Undoes [`show`]. For when the game is over, and for the start of the app, as the one before may have crashed.
pub fn tidy() {
    let _ = put_back(&settings_file(), &changed());
}

/// Copies the settings as they are before the first change.
fn keep(settings: &Path, copy: &Path) -> io::Result<()> {
    if copy.exists() {
        return Ok(());
    }
    match std::fs::read(settings) {
        Ok(text) => replace(copy, &text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn put_back(settings: &Path, copy: &Path) -> io::Result<()> {
    let text = match std::fs::read(copy) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        text => text?,
    };
    // Written in place, because running games watch this very file.
    std::fs::write(settings, text)?;
    std::fs::remove_file(copy)
}

fn changed() -> PathBuf {
    folder().join("before.conf")
}

/// Whether the numbers in the game are visible, as far as the settings say.
pub fn is_shown() -> bool {
    std::fs::read_to_string(settings_file()).is_ok_and(|text| !text.lines().any(|line| line == "no_display=1"))
}

/// Whether one of these programs shows our numbers, so that [`show`] does something. A game that was started without
/// them can't get them later.
#[cfg(target_os = "linux")]
pub fn is_in(programs: &[u32]) -> bool {
    let read = |pid: &u32, what: &str| std::fs::read(format!("/proc/{pid}/{what}")).unwrap_or_default();
    let ours = folder().join("layer.");
    let told = format!("MANGOHUD_CONFIGFILE={}", settings_file().display());
    programs.iter().any(|pid| {
        let files = read(pid, "maps");
        let files = String::from_utf8_lossy(&files);
        files.contains("libMangoHud")
            && (files.contains(&*ours.to_string_lossy())
                || read(pid, "environ").split(|byte| *byte == 0).any(|variable| variable == told.as_bytes()))
    })
}

/// Forgets the last game, so that it has no overlay when started from elsewhere.
pub fn forget() -> io::Result<()> {
    leave(&layer_dir())
}

/// Gets the overlay ready for a game about to start. Returns the settings file when the program
/// has to be told about it. Whatever goes wrong here, the game still starts. Gamescope brings its own
/// overlay, so with `in_gamescope` the program itself stays as it is.
pub(crate) fn prepare(
    game: &Game,
    config: &Config,
    host: &Host,
    start: &mut Invocation,
    in_gamescope: bool,
) -> Option<PathBuf> {
    let _ = forget();
    if !matches!(status_on(game, config, host, anticheat::check), Status::Ready | Status::ReadyForVulkan) {
        return None;
    }
    let _ = std::fs::remove_file(changed());
    write_settings(&Overlay { on: true, ..config.overlay.clone() }).ok()?;
    if let Some((variable, value)) = marker(game) {
        let _ = enter(&layer_dir(), &folder(), variable, value);
        return None;
    }
    if !in_gamescope {
        wrap(start, host)?;
    }
    Some(settings_file())
}

/// Runs the program through `mangohud`. Flatpaks can't see it.
fn wrap(start: &mut Invocation, host: &Host) -> Option<()> {
    if name_of(&start.program) == "flatpak" {
        return None;
    }
    let program = std::mem::replace(&mut start.program, host.which("mangohud")?);
    start.args.insert(0, program.into());
    Some(())
}

/// The variable, and its value, that a launcher sets for this game and no other.
fn marker(game: &Game) -> Option<(&'static str, &str)> {
    let LaunchTarget::Uri(uri) = &game.launch else { return None };
    if let Some(id) = uri.strip_prefix("steam://rungameid/") {
        return Some(("SteamGameId", id));
    }
    let (_, app) = game.id.split_once(':')?;
    uri.starts_with("heroic://").then_some(("HEROIC_APP_NAME", app))
}

fn in_sandbox(dir: &Path) -> bool {
    let dir = dir.to_string_lossy();
    dir.contains("/.var/app/") || dir.contains("/snap/")
}

/// `layer.c` looks for the settings in here too.
fn folder() -> PathBuf {
    data_dir().join("overlay")
}

fn settings_file() -> PathBuf {
    folder().join("hud.conf")
}

/// Where Vulkan looks for layers added by this user, as Steam's own overlay does.
fn layer_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| Host::current().home.join(".local/share"), PathBuf::from)
        .join("vulkan/implicit_layer.d")
}

fn manifest(dir: &Path, width: &str) -> PathBuf {
    dir.join(format!("onlauncher_overlay.{width}.json"))
}

/// Registers the layer for one game.
fn enter(layers: &Path, folder: &Path, variable: &str, value: &str) -> io::Result<()> {
    std::fs::create_dir_all(layers)?;
    for (width, library) in LAYERS.iter().filter(|(_, library)| !library.is_empty()) {
        let path = folder.join(format!("layer.{width}.so"));
        replace(&path, library)?;
        let text = serde_json::json!({
            "file_format_version": "1.0.0",
            "layer": {
                "name": format!("VK_LAYER_ONLAUNCHER_overlay_{width}"),
                "description": "onlauncher in-game overlay",
                "type": "GLOBAL",
                "api_version": "1.3.0",
                "implementation_version": "1",
                "library_path": path,
                "functions": {
                    "vkNegotiateLoaderLayerInterfaceVersion": "vkNegotiateLoaderLayerInterfaceVersion"
                },
                "enable_environment": { variable: value },
                // Set by the user's own MangoHud, which would otherwise be drawn twice.
                "disable_environment": { "MANGOHUD": "1" }
            }
        });
        replace(&manifest(layers, width), &serde_json::to_vec_pretty(&text)?)?;
    }
    Ok(())
}

fn leave(layers: &Path) -> io::Result<()> {
    for width in ["x86_64", "x86"] {
        match std::fs::remove_file(manifest(layers, width)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// Swaps the whole file at once: a running game may have the old one open.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    if std::fs::read(path).is_ok_and(|old| old == contents) {
        return Ok(());
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, contents)?;
    std::fs::rename(temporary, path)
}

fn write_settings(overlay: &Overlay) -> io::Result<()> {
    std::fs::create_dir_all(folder())?;
    let text = hud::settings(overlay, font(&folder()).as_deref());
    if std::fs::read_to_string(settings_file()).is_ok_and(|old| old == text) {
        return Ok(());
    }
    // Written in place, because running games watch this very file.
    std::fs::write(settings_file(), text)
}

/// A copy of the system's interface font. Games in Steam's container can't open the original.
fn font(folder: &Path) -> Option<PathBuf> {
    let copy = folder.join("font.ttf");
    if copy.is_file() {
        return Some(copy);
    }
    let found = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "Inter,Adwaita Sans,Cantarell,Noto Sans,sans:weight=medium"])
        .output()
        .ok()?;
    let original = PathBuf::from(String::from_utf8(found.stdout).ok()?);
    if original.extension()? != "ttf" {
        return None;
    }
    std::fs::copy(original, &copy).ok()?;
    Some(copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::{TempDir, test_host};

    fn game(launch: LaunchTarget, dir: &Path) -> Game {
        Game {
            id: "epic:a b".into(),
            title: "Cake".into(),
            source: Source::Local,
            platform: "PC".into(),
            launch,
            install_dir: Some(dir.into()),
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    fn uri(text: &str) -> LaunchTarget {
        LaunchTarget::Uri(text.into())
    }

    #[test]
    fn says_why_it_stays_out() {
        let dir = TempDir::new("overlay-status");
        dir.file("game/cake", b"");
        let host = test_host(&dir.0);
        let folder = dir.0.join("game");
        let mut config = Config::default();
        let steam = game(uri("steam://rungameid/10"), &folder);
        let check = |game: &Game| anticheat::search(game.install_dir.as_deref().unwrap(), 100);
        assert_eq!(status_on(&steam, &config, &host, check), Status::Off);
        config.overlay.on = true;
        let reason = |game: &Game| match status_on(game, &config, &host, check) {
            Status::Not(reason) => reason,
            other => format!("{other:?}"),
        };
        assert!(reason(&steam).contains("not installed"));
        dir.program("bin/mangohud");
        assert_eq!(reason(&steam), "ReadyForVulkan");
        let local = game(LaunchTarget::Exe { path: folder.join("cake"), args: vec![] }, &folder);
        assert_eq!(reason(&local), "Ready");
        assert!(reason(&game(uri("lutris:rungameid/1"), &folder)).contains("Lutris"));
        dir.file("game/BattlEye/BEClient_x64.dll", b"");
        assert!(reason(&steam).contains("BattlEye"));
        assert!(reason(&local).contains("BattlEye"));
    }

    #[test]
    fn numbers_go_back_to_what_they_were() {
        let dir = TempDir::new("overlay-tidy");
        let (settings, copy) = (dir.0.join("hud.conf"), dir.0.join("before.conf"));
        put_back(&settings, &copy).unwrap();
        assert!(!settings.exists());
        for before in ["no_display=1", "fps"] {
            std::fs::write(&settings, before).unwrap();
            // Pressed more than once.
            for pressed in ["shown", "hidden", "shown"] {
                keep(&settings, &copy).unwrap();
                std::fs::write(&settings, pressed).unwrap();
            }
            put_back(&settings, &copy).unwrap();
            assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
            assert!(!copy.exists());
        }
    }

    #[test]
    fn knows_a_game_by_its_launchers_mark() {
        let mark = |text: &str| marker(&game(uri(text), Path::new("/"))).map(|(name, value)| (name, value.to_owned()));
        assert_eq!(mark("steam://rungameid/10"), Some(("SteamGameId", "10".into())));
        assert_eq!(mark("heroic://launch/legendary/a%20b"), Some(("HEROIC_APP_NAME", "a b".into())));
        assert_eq!(mark("uplay://launch/1/0"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn registers_for_one_game_and_leaves_again() {
        let dir = TempDir::new("overlay-layer");
        let layers = dir.0.join("implicit_layer.d");
        enter(&layers, &dir.0, "SteamGameId", "10").unwrap();
        let text = std::fs::read(manifest(&layers, "x86_64")).unwrap();
        let text: serde_json::Value = serde_json::from_slice(&text).unwrap();
        assert_eq!(text["layer"]["enable_environment"], serde_json::json!({ "SteamGameId": "10" }));
        assert!(Path::new(text["layer"]["library_path"].as_str().unwrap()).is_file());
        leave(&layers).unwrap();
        leave(&layers).unwrap();
        assert_eq!(layers.read_dir().unwrap().count(), 0);
    }

    #[test]
    fn programs_run_through_mangohud() {
        let dir = TempDir::new("overlay-wrap");
        let mangohud = dir.program("bin/mangohud");
        let host = test_host(&dir.0);
        let run = |program: &str| Invocation { program: program.into(), args: vec!["x".into()], dir: None };
        let mut start = run("/games/cake");
        wrap(&mut start, &host).unwrap();
        assert_eq!(start, Invocation { program: mangohud, args: vec!["/games/cake".into(), "x".into()], dir: None });
        let mut start = run("/usr/bin/flatpak");
        assert!(wrap(&mut start, &host).is_none());
        assert_eq!(start, run("/usr/bin/flatpak"));
    }
}
