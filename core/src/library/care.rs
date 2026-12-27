//! Keeping the library in order: entries that lead nowhere, folders, and removing games through their store.
use super::launch::{open_store, start_program};
use crate::emulators::host::{Host, name_of};
use crate::model::*;
use std::path::{Path, PathBuf};

/// Something in the library that does not work any more.
#[derive(Clone, Debug, PartialEq)]
pub struct Broken {
    pub name: String,
    /// One sentence on what is wrong.
    pub problem: String,
    /// The game, if there still is an entry for it.
    pub game: Option<String>,
    /// What the user added and can take back with [`forget`](super::forget). No file is deleted by that.
    pub forget: Option<PathBuf>,
}

/// Blocking, since a sleeping drive can take a while to answer.
pub fn broken(installed: &[Game], config: &Config) -> Vec<Broken> {
    broken_on(&Host::current(), installed, config)
}

fn broken_on(host: &Host, installed: &[Game], config: &Config) -> Vec<Broken> {
    let mut found = vec![];
    let added = config.rom_dirs.iter().chain(&config.local_games).chain(config.emulators.values());
    for path in added.filter(|path| !path.exists()) {
        found.push(Broken {
            name: name_of(path),
            problem: gone(&name_of(path), path),
            game: None,
            forget: Some(path.clone()),
        });
    }
    for game in installed {
        let problem = match &game.launch {
            LaunchTarget::Exe { path, .. } if path.components().count() == 1 && !path.exists() => host
                .which(&path.to_string_lossy())
                .is_none()
                .then(|| format!("{} needs {}, which is not installed.", game.title, name_of(path))),
            LaunchTarget::Exe { path, .. } | LaunchTarget::Rom { path, .. } => {
                (!path.exists()).then(|| gone(&game.title, path))
            }
            LaunchTarget::Uri(_) => game
                .install_dir
                .as_deref()
                .filter(|dir| dir.is_absolute() && !dir.exists())
                .map(|dir| gone(&game.title, dir)),
        };
        if let Some(problem) = problem {
            let own = game.id.strip_prefix("local:").map(PathBuf::from);
            let forget = own.filter(|path| config.local_games.contains(path));
            found.push(Broken { name: game.title.clone(), problem, game: Some(game.id.clone()), forget });
        }
    }
    found
}

fn gone(name: &str, path: &Path) -> String {
    // The nearest folder that is still there tells a missing drive from a deleted game.
    let drive = ["/run/media", "/media", "/mnt", "/Volumes"].iter().any(|dir| path.starts_with(dir));
    if drive && !path.parent().is_some_and(Path::exists) {
        format!("{name} is on a drive that is not connected.")
    } else {
        format!("{name} was moved or deleted.")
    }
}

/// Which pictures a game lacks, by what the caller can show for it.
pub fn missing_art(has: [bool; 3]) -> Vec<super::own_art::Slot> {
    super::own_art::Slot::ALL.into_iter().zip(has).filter(|(_, has)| !has).map(|(slot, _)| slot).collect()
}

/// Shows the folder of a game in the file manager.
pub fn show_folder(game: &Game) -> Result<(), String> {
    super::open_folder(&folder(game).ok_or_else(|| format!("The folder of {} is not there.", game.title))?)
}

/// None if there is no folder to show.
pub fn folder(game: &Game) -> Option<PathBuf> {
    game.install_dir.clone().filter(|dir| dir.is_absolute() && dir.is_dir())
}

/// How a game can be removed. onlauncher never deletes one by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Removal {
    /// The store asks first, then removes it.
    Asks(String),
    /// Opens the page of the game in its launcher, which has a button for it.
    Page(String),
    Program {
        program: PathBuf,
        args: Vec<String>,
    },
    /// Nothing can be opened; one sentence on what to do.
    ByHand(String),
}

pub fn removal(game: &Game) -> Removal {
    let number = |prefix: &str| game.id.strip_prefix(prefix)?.parse::<u64>().ok();
    let by_heroic = matches!(&game.launch, LaunchTarget::Uri(uri) if uri.starts_with("heroic:"));
    match game.source {
        Source::Steam if number("steam:").is_some() => {
            Removal::Asks(format!("steam://uninstall/{}", number("steam:").unwrap_or_default()))
        }
        Source::Gog if !by_heroic && cfg!(any(windows, target_os = "macos")) && number("gog:").is_some() => {
            Removal::Page(format!("goggalaxy://openGameView/{}", number("gog:").unwrap_or_default()))
        }
        Source::Minecraft => match &game.launch {
            LaunchTarget::Exe { path, args } if args.iter().any(|arg| arg == "--launch") => {
                let args = args.iter().map(|arg| if arg == "--launch" { "--show" } else { arg }.to_owned()).collect();
                Removal::Program { program: path.clone(), args }
            }
            _ => Removal::ByHand("Remove it in its launcher.".into()),
        },
        Source::Emulated => Removal::ByHand("Delete the file in its folder.".into()),
        Source::Local if game.id.starts_with("local:") => {
            Removal::ByHand("You added this yourself. Take it out of the list, or delete it in its folder.".into())
        }
        Source::Local | Source::Roblox => Removal::ByHand("Remove it where you install your programs.".into()),
        _ if by_heroic => Removal::ByHand("Remove it in Heroic.".into()),
        source => Removal::ByHand(format!("Remove it in {}.", source.label())),
    }
}

/// Opens what [`removal`] found. Nothing is removed until the user confirms it there.
pub fn remove(game: &Game) -> Result<(), String> {
    match removal(game) {
        Removal::Asks(uri) | Removal::Page(uri) => open_store(&uri, &game.title),
        Removal::Program { program, args } => start_program(&program, args),
        Removal::ByHand(sentence) => Err(sentence),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::{TempDir, test_host};
    use crate::history::tests::game;

    #[test]
    fn finds_what_leads_nowhere() {
        let dir = TempDir::new("broken");
        let there = dir.program("there");
        let roms = dir.0.join("roms");
        let config = Config {
            rom_dirs: vec![dir.0.clone(), roms.clone()],
            local_games: vec![there.clone(), "/mnt/onlauncher-none/games/cake".into()],
            ..Config::default()
        };
        let exe = |id: &str, path: &Path| {
            let launch = LaunchTarget::Exe { path: path.to_owned(), args: vec![] };
            Game { source: Source::Local, launch, ..game(id) }
        };
        let store = Game { install_dir: Some(dir.0.join("moved")), source: Source::Epic, ..game("epic:a") };
        let games = [exe("a", &there), exe("b", Path::new("flatpak")), store, game("c")];
        let broken = broken_on(&test_host(&dir.0), &games, &config);
        let told: Vec<_> = broken.iter().map(|broken| (broken.problem.as_str(), broken.forget.is_some())).collect();
        assert_eq!(
            told,
            [
                ("roms was moved or deleted.", true),
                ("cake is on a drive that is not connected.", true),
                ("B needs flatpak, which is not installed.", false),
                ("EPIC:A was moved or deleted.", false),
            ]
        );
        assert_eq!(broken[2].game.as_deref(), Some("b"));
    }

    #[test]
    fn leaves_removing_to_the_store() {
        let of = |id: &str, source| Game { source, ..game(id) };
        assert_eq!(removal(&of("steam:10", Source::Steam)), Removal::Asks("steam://uninstall/10".into()));
        assert!(matches!(removal(&of("steam-shortcut:10", Source::Steam)), Removal::ByHand(_)));
        assert!(matches!(removal(&of("steam:10; rm", Source::Steam)), Removal::ByHand(_)));
        let mut epic = of("epic:a", Source::Epic);
        assert_eq!(removal(&epic), Removal::ByHand("Remove it in Epic.".into()));
        epic.launch = LaunchTarget::Uri("heroic://launch/legendary/a".into());
        assert_eq!(removal(&epic), Removal::ByHand("Remove it in Heroic.".into()));
        let mut cubes = of("prism:Cubes", Source::Minecraft);
        cubes.launch =
            LaunchTarget::Exe { path: "prismlauncher".into(), args: vec!["--launch".into(), "Cubes".into()] };
        let shows = Removal::Program { program: "prismlauncher".into(), args: vec!["--show".into(), "Cubes".into()] };
        assert_eq!(removal(&cubes), shows);
    }

    #[test]
    fn tells_which_art_is_missing() {
        use super::super::own_art::Slot;
        assert_eq!(missing_art([true, false, false]), [Slot::Hero, Slot::Logo]);
    }
}
