//! Games that Linux knows as programs: from packages, from Flathub, and Roblox through Sober.
use super::{env_dir, home};
use crate::emulators::host::{Host, name_of};
use crate::emulators::programs;
use crate::library::local::{Shortcut, desktop_value};
use crate::model::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const SOBER: &str = "org.vinegarhq.Sober";
/// Launchers and helpers that call themselves games, by program or by the last part of their id. Their games are found
/// elsewhere.
const NO_GAMES: &[&str] = &[
    "steam",
    "steam-native",
    "steam-runtime",
    "steamlink",
    "lutris",
    "heroic",
    "heroic-games-launcher",
    "hgl",
    "prismlauncher",
    "polymc",
    "multimc",
    "faugus",
    "faugus-launcher",
    "faugus-run",
    "bottles",
    "bottles-cli",
    "itch",
    "minigalaxy",
    "gamehub",
    "cartridges",
    "vinegar",
    "protonup",
    "protonup-qt",
    "pupgui2",
    "protonplus",
    "protontricks",
    "protontricks-launch",
    "goverlay",
    "mangohud",
    "playonlinux",
    "playonlinux4",
    "onlauncher",
    "retroarch",
    "emulationstation",
    "emulationstation-de",
    "es-de",
    "org.es_de.frontend",
    "gamemode",
    "gamemoderun",
    "gamescope",
    "winetricks",
];

pub fn scan() -> Vec<Game> {
    find(&folders(), &Host::current())
}

/// Where such programs are described. The user's own come first and replace others of the same name.
pub fn folders() -> Vec<PathBuf> {
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let shared = if shared.is_empty() { "/usr/local/share:/usr/share".into() } else { shared };
    [env_dir("XDG_DATA_HOME", home().join(".local/share")), home().join(".local/share/flatpak/exports/share")]
        .into_iter()
        .chain(shared.split(':').map(PathBuf::from))
        .chain(["/var/lib/flatpak/exports/share".into()])
        .map(|dir| dir.join("applications"))
        .collect()
}

fn find(folders: &[PathBuf], host: &Host) -> Vec<Game> {
    let mut seen = HashSet::new();
    let mut games = vec![];
    for folder in folders {
        let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
        let mut files: Vec<_> =
            files.filter(|path| path.extension().is_some_and(|ending| ending == "desktop")).collect();
        files.sort();
        for path in files.into_iter().filter(|path| path.is_file()) {
            if let Some(name) = path.file_stem().and_then(|name| name.to_str())
                && seen.insert(name.to_owned())
                && let Ok(text) = fs::read_to_string(&path)
            {
                games.extend(game(name, &text, host));
            }
        }
    }
    games
}

fn game(name: &str, text: &str, host: &Host) -> Option<Game> {
    let value = |key: &str| desktop_value(text, key);
    let is = |key: &str| value(key).is_some_and(|value| value == "true");
    let sober = name == SOBER;
    let shortcut = Shortcut::parse(text)?;
    let categories = value("Categories").unwrap_or_default();
    let has = |wanted: &str| categories.split(';').any(|category| category == wanted);
    let other = ["Emulator", "PackageManager", "Settings", "Utility", "Development"].iter().any(|wanted| has(wanted));
    if is("Hidden") || is("NoDisplay") || is("Terminal") || !has("Game") || other {
        return None;
    }
    let program = name_of(&shortcut.program).to_lowercase();
    // Shortcuts that other launchers put there for their own games.
    let through_store = shortcut
        .args
        .iter()
        .any(|arg| ["steam:", "heroic:", "lutris:", "com.epicgames"].iter().any(|scheme| arg.starts_with(scheme)));
    if !sober
        && (is_launcher(&name.to_lowercase())
            || is_launcher(&program)
            || through_store
            || programs::identify(&shortcut.program).is_some())
    {
        return None;
    }
    if !is_there(&shortcut.program, host)
        || value("TryExec").is_some_and(|program| !is_there(Path::new(&program), host))
    {
        return None;
    }
    let source = if sober { Source::Roblox } else { Source::Local };
    let title = if sober { "Roblox".into() } else { shortcut.name };
    let launch = LaunchTarget::Exe { path: shortcut.program, args: without_files(shortcut.args) };
    let mut game = Game::new(format!("app:{name}"), title, source, launch);
    game.install_dir = shortcut.dir;
    Some(game)
}

/// Compares whole names, as a game can be called "Steamworld" or "Kitchen".
fn is_launcher(name: &str) -> bool {
    let name = name.strip_suffix(".appimage").unwrap_or(name);
    // Downloaded programs have a version or a platform after their name.
    let version = name.match_indices(['-', '_']).find(|(at, _)| {
        let rest = &name[at + 1..];
        rest.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit())
            || ["linux", "x86_64", "x86-64", "amd64"].iter().any(|system| rest.starts_with(system))
    });
    let bare = version.map_or(name, |(at, _)| &name[..at]);
    let last = name.rsplit('.').next().unwrap_or(name);
    name.ends_with("uri-handler") || [name, bare, last].iter().any(|name| NO_GAMES.contains(name))
}

fn is_there(program: &Path, host: &Host) -> bool {
    if program.is_absolute() { program.exists() } else { host.which(&program.to_string_lossy()).is_some() }
}

/// Flatpak marks the place of files to open. There are none.
fn without_files(args: Vec<String>) -> Vec<String> {
    if !args.iter().any(|arg| arg == "--file-forwarding") {
        return args;
    }
    let mut args: Vec<_> =
        args.into_iter().filter(|arg| !matches!(arg.as_str(), "--file-forwarding" | "@@" | "@@u")).collect();
    if args.last().is_some_and(|arg| arg == "--") {
        args.pop();
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::test_host;
    use crate::testing::TempDir;

    #[test]
    fn finds_games_and_nothing_else() {
        let dir = TempDir::new("desktop");
        dir.program("bin/quail");
        let flatpak = dir.program("bin/flatpak");
        let write = |folder: &str, name: &str, lines: &str| {
            let text = format!(
                "[Desktop Entry]\nType=Application\nName={name}\n{lines}\n[Desktop Action x]\nNoDisplay=true\n"
            );
            dir.file(&format!("{folder}/{name}.desktop"), text.as_bytes());
        };
        let sober = format!(
            "Exec={} run --command=sober --file-forwarding org.vinegarhq.Sober -- @@u %u @@\nCategories=GNOME;Game;",
            flatpak.display()
        );
        write("own", SOBER, &sober);
        write("own", "Quail", "Exec=quail --big %U\nCategories=Game;ArcadeGame;");
        write("own", "Hidden", "Exec=quail\nCategories=Game;\nHidden=true");
        write("shared", "Hidden", "Exec=quail\nCategories=Game;");
        write("shared", "Quail", "Exec=quail --other\nCategories=Game;");
        write("shared", "Zebra", "Exec=steam steam://rungameid/5\nCategories=Game;");
        write("shared", "net.lutris.Lutris", "Exec=quail\nCategories=Game;");
        write("shared", "Gone", "Exec=gone\nCategories=Game;");
        write("shared", "Tried", "Exec=quail\nTryExec=gone\nCategories=Game;");
        write("shared", "Editor", "Exec=quail\nCategories=Office;");
        write("shared", "Player", "Exec=quail\nCategories=Game;Emulator;");
        let folders = ["own", "shared", "missing"].map(|name| dir.0.join(name));
        let games = find(&folders, &test_host(&dir.0));
        let found: Vec<_> = games.iter().map(|game| (game.id.as_str(), game.title.as_str(), game.source)).collect();
        assert_eq!(
            found,
            [("app:Quail", "Quail", Source::Local), ("app:org.vinegarhq.Sober", "Roblox", Source::Roblox)]
        );
        assert_eq!(games[0].launch, LaunchTarget::Exe { path: "quail".into(), args: vec!["--big".into()] });
        let args = ["run", "--command=sober", SOBER].map(str::to_owned).into();
        assert_eq!(games[1].launch, LaunchTarget::Exe { path: flatpak, args });
    }

    #[test]
    fn launchers_are_known_by_their_whole_name() {
        for launcher in [
            "steam",
            "com.valvesoftware.steam",
            "net.lutris.lutris",
            "io.itch.itch",
            "com.usebottles.bottles",
            "com.heroicgameslauncher.hgl",
            "org.vinegarhq.vinegar",
            "io.github.faugus.faugus-launcher",
            "heroic-2.15.1-linux-x86_64.appimage",
            "prismlauncher-linux-x86_64.appimage",
            "osu-lazer-uri-handler",
        ] {
            assert!(is_launcher(launcher), "{launcher}");
        }
        for game in [
            "kitchen",
            "steamworld-dig",
            "steam-engine",
            "io.itch.someone.quail",
            "witch",
            "messagebottles",
            "vinegarquest",
            "org.steampunk.game",
        ] {
            assert!(!is_launcher(game), "{game}");
        }
    }
}
