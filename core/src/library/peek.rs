//! A quick look at what a folder or file has to offer, before anything is added.
use super::{Added, local, roms};
use crate::emulators::{
    self,
    host::{Host, extension},
};
use crate::model::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Files and folders looked at before giving up, and the time that may take. A folder of ROMs stays far below
/// this, while a whole drive is left alone soon.
const STEPS: usize = 12_000;
const PATIENCE: Duration = Duration::from_millis(1200);
const COVERS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Folder,
    /// A ROM of a console that is known.
    Game,
    /// The name of the emulator.
    Emulator(String),
    /// Could be a game or an emulator.
    Program,
    /// Starts something, but says nothing about what.
    Shortcut,
    /// A game of a console that only the user knows.
    Disc,
    /// Can't be added, and why.
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peek {
    pub kind: Kind,
    /// Games that adding it would bring.
    pub games: usize,
    /// There is more than could be looked at.
    pub more: bool,
    /// Pictures that lie next to the games.
    pub covers: Vec<PathBuf>,
    /// Consoles the games are for.
    pub consoles: Vec<String>,
    /// What plays them and whether it is there. The first thing that is missing, if anything is.
    pub needs: Option<(String, bool)>,
}

impl Peek {
    fn new(kind: Kind) -> Self {
        Self { kind, games: 0, more: false, covers: vec![], consoles: vec![], needs: None }
    }
}

/// Looks without changing anything. `wanted` is asked all the time, and None is returned once it says no.
pub fn peek(path: &Path, config: &Config, wanted: &dyn Fn() -> bool) -> Option<Peek> {
    peek_on(&Host::current(), path, config, wanted)
}

fn peek_on(host: &Host, path: &Path, config: &Config, wanted: &dyn Fn() -> bool) -> Option<Peek> {
    if !wanted() {
        return None;
    }
    if path.is_dir() && !host.is_program(path) {
        return folder(path, config, wanted);
    }
    // Trying it on a copy gives the same answer as adding it.
    let mut copy = config.clone();
    let answer = local::add_path_on(host, path, &mut copy);
    let games = || roms::find(&[path.to_owned()], config, &mut || true);
    let look = match answer {
        Ok(Added::Emulator(name)) => Peek::new(Kind::Emulator(name)),
        Ok(Added::Game) if extension(path) == "desktop" => Peek { games: 1, ..Peek::new(Kind::Shortcut) },
        Ok(Added::Game) => describe(Peek { games: 1, ..Peek::new(Kind::Game) }, &games(), config),
        Ok(Added::WhichConsole(_)) => Peek { covers: covers(&games()), games: 1, ..Peek::new(Kind::Disc) },
        Ok(Added::GameOrEmulator(_)) => {
            let program: Vec<_> = local::game(path, host).into_iter().collect();
            Peek { consoles: vec![], ..describe(Peek { games: 1, ..Peek::new(Kind::Program) }, &program, config) }
        }
        Ok(Added::RomFolder) => Peek::new(Kind::Folder),
        Err(reason) => Peek::new(Kind::Refused(reason)),
    };
    wanted().then_some(look)
}

fn folder(path: &Path, config: &Config, wanted: &dyn Fn() -> bool) -> Option<Peek> {
    let mut look = Peek::new(Kind::Folder);
    // The top of a drive is never worth the walk.
    if path.parent().is_none() {
        look.more = true;
        return Some(look);
    }
    if path.read_dir().is_err() {
        return Some(Peek::new(Kind::Refused("This folder can't be opened.".into())));
    }
    let (start, mut steps, mut more) = (Instant::now(), 0, false);
    let mut go_on = || {
        steps += 1;
        more |= steps > STEPS || start.elapsed() > PATIENCE;
        !more && wanted()
    };
    let games = roms::find(&[path.to_owned()], config, &mut go_on);
    if !wanted() {
        return None;
    }
    look.games = games.len();
    look.more = more;
    Some(describe(look, &games, config))
}

fn covers(games: &[Game]) -> Vec<PathBuf> {
    games.iter().filter_map(|game| game.cover.clone()).take(COVERS).collect()
}

fn describe(look: Peek, games: &[Game], config: &Config) -> Peek {
    let mut seen = HashSet::new();
    let different: Vec<_> = games.iter().filter(|game| seen.insert(&game.platform)).collect();
    // With several consoles there is no single answer, and asking for each takes long.
    let needs = match different[..] {
        [game] => {
            let needs = emulators::requirements(game, config);
            let pick = needs.iter().find(|need| need.ready == Some(false)).or_else(|| needs.first());
            pick.and_then(|need| Some((need.name.clone(), need.ready?)))
        }
        _ => None,
    };
    let consoles = different.into_iter().map(|game| game.platform.clone()).collect();
    Peek { covers: covers(games), consoles, needs, ..look }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::emulators::host::test_host;
    use crate::testing::TempDir;
    use std::cell::Cell;

    #[test]
    fn counts_games_and_finds_their_covers() {
        let dir = TempDir::new("peek");
        for name in ["One", "Two", "Three", "Four"] {
            dir.file(&format!("Game Boy Advance/{name}.gba"), b"");
            dir.file(&format!("Game Boy Advance/{name}.png"), b"");
        }
        dir.file("Saves/One.sav", b"");
        let config = Config::default();
        let look = |name: &str| peek_on(&test_host(&dir.0), &dir.0.join(name), &config, &|| true).unwrap();
        let games = look("Game Boy Advance");
        assert_eq!((games.games, games.more, games.covers.len()), (4, false, 3));
        assert_eq!((games.consoles.len(), games.needs.is_some()), (1, true));
        assert_eq!(look("Saves").games, 0);
        assert_eq!(look("Game Boy Advance/One.gba").kind, Kind::Game);
        assert!(matches!(look("Saves/One.sav").kind, Kind::Refused(_)));
        assert!(matches!(look("gone").kind, Kind::Refused(_)));
        assert!(matches!(folder(&dir.0.join("gone"), &config, &|| true).unwrap().kind, Kind::Refused(_)));
        dir.program("PCSX2-x64.AppImage");
        assert_eq!(look("PCSX2-x64.AppImage").kind, Kind::Emulator("PCSX2".into()));
        dir.program("Cake");
        assert_eq!(look("Cake").kind, Kind::Program);
        assert_eq!(serde_json::to_string(&config).unwrap(), serde_json::to_string(&Config::default()).unwrap());
    }

    #[test]
    fn stops_when_nobody_wants_to_know_any_more() {
        let dir = TempDir::new("peek-stop");
        (0..50).for_each(|n| _ = dir.file(&format!("{n}.gba"), b""));
        let asked = Cell::new(0);
        let wanted = || {
            asked.set(asked.get() + 1);
            asked.get() < 10
        };
        assert_eq!(peek_on(&test_host(&dir.0), &dir.0, &Config::default(), &wanted), None);
        assert!(asked.get() < 80, "{}", asked.get());
    }

    #[test]
    fn leaves_whole_drives_alone() {
        let look = peek(Path::new("/"), &Config::default(), &|| true).unwrap();
        assert!(look.more && look.games == 0);
    }

    #[test]
    fn what_was_added_can_be_taken_back() {
        let dir = TempDir::new("forget");
        let rom = dir.file("Cake.gba", b"");
        let mut config = Config::default();
        assert!(!super::super::forget(&rom, &mut config));
        assert!(local::add_path_on(&test_host(&dir.0), &rom, &mut config).is_ok());
        assert!(super::super::forget(&rom, &mut config));
        assert!(config.rom_dirs.is_empty() && rom.is_file());
    }
}
