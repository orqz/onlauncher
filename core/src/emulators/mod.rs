//! Consoles, their file types and the emulators that run them.
mod command;
pub(crate) mod consoles;
pub(crate) mod host;
pub(crate) mod programs;
mod retroarch;

use crate::model::*;
pub(crate) use command::Invocation;
pub(crate) use command::needs_wine;
use command::wine_path;
use consoles::Console;
use host::{Host, extension, name_of};
use programs::{Emulator, Program};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Every known console as id and name, for letting the user choose one.
pub fn consoles() -> impl Iterator<Item = (&'static str, &'static str)> {
    consoles::CONSOLES.iter().map(|c| (c.id, c.name))
}

/// Plays a console with any program that opens a ROM given to it. This is how consoles without
/// a listed emulator, such as Switch, are set up.
pub fn use_for_console(console: &str, program: &Path, config: &mut Config) -> Result<(), String> {
    let console = consoles::by_id(console).ok_or("onlauncher does not know that console.")?;
    if !Host::current().is_program(program) {
        return Err(format!("{} is not a program.", name_of(program)));
    }
    let path = std::path::absolute(program).map_err(|_| format!("{} could not be opened.", name_of(program)))?;
    config.emulators.insert(console.id.into(), path);
    Ok(())
}

/// What is needed to play this game, in the order the user should sort it out.
pub fn requirements(game: &Game, config: &Config) -> Vec<Requirement> {
    requirements_on(&Host::current(), game, config)
}

fn requirements_on(host: &Host, game: &Game, config: &Config) -> Vec<Requirement> {
    let need = |name: String, ready, hint: String| Requirement { name, ready, hint };
    let (rom, system) = match &game.launch {
        LaunchTarget::Uri(_) => return Vec::new(),
        LaunchTarget::Exe { path, .. } if needs_wine(path, host) => return vec![wine(host)],
        LaunchTarget::Exe { .. } => return Vec::new(),
        LaunchTarget::Rom { path, system } => (path, system),
    };
    let Some(console) = consoles::by_id(system) else {
        return vec![need("Console".into(), Some(false), UNKNOWN_CONSOLE.into())];
    };

    let choice = choose(console, rom, config, host);
    let mut needs = Vec::new();
    match &choice {
        Choice::Ready(setup) => {
            let name = setup.emulator.map_or(format!("{} emulator", console.name), |e| format!("{} emulator", e.name));
            needs.push(need(name, Some(true), "Found on this computer.".into()));
            if let Program::File(path) = &setup.program
                && needs_wine(path, host)
            {
                needs.push(wine(host));
            }
        }
        Choice::NoCore => {
            needs.push(need("RetroArch emulator".into(), Some(true), "Found on this computer.".into()));
            needs.push(need(format!("{} core for RetroArch", console.name), Some(false), core_hint(console, rom)));
        }
        Choice::Nothing => {
            let name = recommended(console, rom).map_or(console.name, |e| e.name);
            needs.push(need(format!("{name} emulator"), Some(false), missing_hint(console, rom)));
        }
    }
    if let Some(bios) = &console.bios {
        let found = match &choice {
            Choice::Ready(setup) => bios_found(console, setup, rom, host),
            _ => false,
        };
        let hint = if found {
            "Found on this computer.".into()
        } else {
            format!("Dump it from your own {} and add it in the emulator's settings.", console.name)
        };
        // Emulators can keep these anywhere, so not finding them proves nothing.
        needs.push(need(bios.name.into(), found.then_some(true), hint));
    }
    needs
}

const UNKNOWN_CONSOLE: &str = "Move this game into a folder named after its console, such as \"PlayStation 2\".";

fn wine(host: &Host) -> Requirement {
    let ready = host.windows_runner().is_some();
    let hint =
        if ready { "Found on this computer." } else { "Install umu-launcher or Wine to play Windows games here." };
    Requirement { name: "Wine or Proton".into(), ready: Some(ready), hint: hint.into() }
}

fn recommended(console: &Console, rom: &Path) -> Option<&'static Emulator> {
    let mut emulators = console.emulators.iter().filter_map(|id| programs::by_id(id));
    emulators.find(|e| e.opens(&extension(rom)))
}

fn missing_hint(console: &Console, rom: &Path) -> String {
    match recommended(console, rom) {
        Some(emulator) => format!("Install {}, or add it here if you already have it.", emulator.name),
        None => format!("Set up your own {} emulator for this console.", console.name),
    }
}

fn core_hint(console: &Console, rom: &Path) -> String {
    let start = "In RetroArch, open the Core Downloader and get a core for";
    match extension(rom).as_str() {
        "" => format!("{start} {}.", console.name),
        // Some cores open only part of a console's file types.
        file_type => format!("{start} {} that opens .{file_type} files.", console.name),
    }
}

/// Everything needed to start a game of one console.
struct Setup {
    /// None for a program the user chose for the whole console.
    emulator: Option<&'static Emulator>,
    program: Program,
    core: Option<PathBuf>,
}

enum Choice {
    Ready(Setup),
    /// RetroArch is here but cannot play this console yet.
    NoCore,
    Nothing,
}

/// An emulator that can play this game.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// For [`StartOptions::emulator`].
    pub id: &'static str,
    pub name: &'static str,
    pub installed: bool,
}

/// The emulators this game can be played with, best first. Empty for other games.
pub fn candidates(game: &Game, config: &Config) -> Vec<Candidate> {
    candidates_on(&Host::current(), game, config)
}

fn candidates_on(host: &Host, game: &Game, config: &Config) -> Vec<Candidate> {
    let LaunchTarget::Rom { path, system } = &game.launch else { return Vec::new() };
    let console = consoles::by_id(system);
    let known = console.into_iter().flat_map(|console| console.emulators).filter_map(|id| programs::by_id(id));
    known
        .filter(|emulator| emulator.opens(&extension(path)))
        .map(|emulator| Candidate { id: emulator.id, name: emulator.name, installed: is_there(emulator, config, host) })
        .collect()
}

fn is_there(emulator: &Emulator, config: &Config, host: &Host) -> bool {
    let picked = config.emulators.get(emulator.id).and_then(|path| programs::runnable(path));
    picked.is_some() || programs::find(emulator, host).is_some()
}

/// The emulator the user chose for just this ROM, as long as it is installed.
fn chosen_for<'a>(rom: &Path, config: &'a Config, host: &Host) -> Option<&'a str> {
    let id = config.starts.get(&rom_id(rom))?.emulator.as_deref()?;
    programs::by_id(id).filter(|emulator| is_there(emulator, config, host))?;
    Some(id)
}

/// The [`Game::id`] of a ROM.
pub(crate) fn rom_id(rom: &Path) -> String {
    format!("rom:{}", rom.to_string_lossy())
}

/// Prefers what the user set up by hand, then the best emulator that is installed.
fn choose(console: &Console, rom: &Path, config: &Config, host: &Host) -> Choice {
    let wanted = chosen_for(rom, config, host).filter(|id| console.emulators.contains(id));
    if wanted.is_none()
        && let Some(path) = config.emulators.get(console.id).and_then(|p| programs::runnable(p))
    {
        let emulator = programs::identify(&path).filter(|e| e.id != "retroarch");
        return Choice::Ready(Setup { emulator, program: Program::File(path), core: None });
    }
    let picked = |emulator: &Emulator| config.emulators.get(emulator.id).and_then(|p| programs::runnable(p));
    let mut candidates: Vec<_> =
        console.emulators.iter().filter_map(|id| programs::by_id(id)).filter(|e| e.opens(&extension(rom))).collect();
    candidates.sort_by_key(|e| (wanted != Some(e.id), picked(e).is_none()));

    let mut without_core = false;
    for emulator in candidates {
        let Some(program) = picked(emulator).map(Program::File).or_else(|| programs::find(emulator, host)) else {
            continue;
        };
        if emulator.id != "retroarch" {
            return Choice::Ready(Setup { emulator: Some(emulator), program, core: None });
        }
        match retroarch::find_core(console, &extension(rom), &program, host) {
            Some(core) => {
                return Choice::Ready(Setup { emulator: Some(emulator), program, core: Some(core) });
            }
            None => without_core = true,
        }
    }
    if without_core { Choice::NoCore } else { Choice::Nothing }
}

fn bios_found(console: &Console, setup: &Setup, rom: &Path, host: &Host) -> bool {
    let Some(emulator) = setup.emulator else {
        return false;
    };
    let files = |dir: PathBuf| dir.read_dir().into_iter().flatten().flatten().filter(|e| e.path().is_file());
    if emulator.bios.iter().any(|dir| files(host.home.join(dir)).next().is_some()) {
        return true;
    }
    let wanted = console.bios.as_ref().map_or(&[][..], |b| b.files);
    let mut dirs: Vec<PathBuf> = rom.parent().map(Path::to_owned).into_iter().collect();
    if emulator.id == "retroarch" {
        dirs.extend(retroarch::system_folders(&setup.program, host));
    }
    dirs.into_iter().flat_map(files).any(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        wanted.iter().any(|start| name.starts_with(start))
    })
}

/// The command that plays a ROM, or a sentence saying what is missing.
pub(crate) fn rom_command(rom: &Path, system: &str, config: &Config, host: &Host) -> Result<Invocation, String> {
    let console = consoles::by_id(system).ok_or(UNKNOWN_CONSOLE)?;
    let setup = match choose(console, rom, config, host) {
        Choice::Ready(setup) => setup,
        Choice::NoCore => return Err(core_hint(console, rom)),
        Choice::Nothing => return Err(missing_hint(console, rom)),
    };
    let folder = rom.parent().unwrap_or(rom);
    let in_wine = matches!(&setup.program, Program::File(path) if needs_wine(path, host));
    let path_arg = |path: &Path| {
        if in_wine { wine_path(path) } else { path.into() }
    };
    let template = setup.emulator.map_or(&["{rom}"][..], |e| e.args);
    let mut args = Vec::with_capacity(template.len());
    for part in template {
        args.push(match *part {
            "{rom}" => path_arg(rom),
            "{folder}" => path_arg(folder),
            "{stem}" => {
                let stem = rom.file_stem().unwrap_or_default();
                if stem.to_string_lossy().starts_with('-') {
                    // Without a folder in front, it would be taken for an option.
                    return Err(format!("Rename {} first, because its name starts with a dash.", name_of(rom)));
                }
                stem.into()
            }
            "{core}" => path_arg(setup.core.as_deref().ok_or_else(|| core_hint(console, rom))?),
            fixed => fixed.into(),
        });
    }
    match setup.program {
        Program::File(path) => Invocation::program(&path, args, host),
        Program::Flatpak(id) => {
            let program = host.which("flatpak").ok_or("Flatpak is not installed.")?;
            let mut all = vec!["run".into(), share(whole_game(rom)), id.into()];
            all.extend(args);
            Ok(Invocation { program, args: all, dir: None })
        }
    }
}

/// The folder with everything a game needs. Some games are a folder with the program deep inside.
fn whole_game(rom: &Path) -> &Path {
    let up = if rom.ends_with("PS3_GAME/USRDIR/EBOOT.BIN") {
        3
    } else if rom.ends_with("USRDIR/EBOOT.BIN")
        || (extension(rom) == "rpx" && rom.parent().is_some_and(|dir| dir.ends_with("code")))
    {
        2
    } else {
        1
    };
    rom.ancestors().nth(up).unwrap_or(rom)
}

/// Lets a Flatpak use the ROM's folder for this run only. Many cannot see other drives, and some
/// keep saves next to the ROM.
fn share(folder: &Path) -> OsString {
    let escaped = folder.to_string_lossy().replace('\\', "\\\\").replace(':', "\\:");
    format!("--filesystem={escaped}").into()
}

#[cfg(test)]
mod tests {
    use super::host::{Os, TempDir, test_host};
    use super::*;

    fn game(launch: LaunchTarget) -> Game {
        Game {
            id: "x".into(),
            title: "X".into(),
            source: Source::Emulated,
            platform: String::new(),
            launch,
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    fn rom(path: &str, system: &str) -> Game {
        game(LaunchTarget::Rom { path: path.into(), system: system.into() })
    }

    fn args(invocation: &Invocation) -> Vec<String> {
        invocation.args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn starts_an_installed_emulator() {
        let dir = TempDir::new("installed");
        let program = dir.program("bin/pcsx2-qt");
        let host = test_host(&dir.0);
        let made = rom_command(Path::new("/games/a b; rm.iso"), "ps2", &Config::default(), &host).unwrap();
        assert_eq!(made.program, program);
        assert_eq!(args(&made), ["-batch", "-fullscreen", "--", "/games/a b; rm.iso"]);
    }

    #[test]
    fn one_game_can_have_its_own_emulator() {
        let dir = TempDir::new("own-emulator");
        let host = test_host(&dir.0);
        let (retroarch, mesen) = (dir.program("bin/retroarch"), dir.program("bin/mesen"));
        dir.file("home/.config/retroarch/cores/fceumm_libretro.so", b"");
        let mut config = Config::default();
        let program = |rom: &str, config: &Config| rom_command(Path::new(rom), "nes", config, &host).unwrap().program;
        assert_eq!(program("/a.nes", &config), retroarch);
        let own = |id: &str| StartOptions { emulator: Some(id.into()), ..Default::default() };
        config.set_start(&rom_id(Path::new("/a.nes")), own("mesen"));
        assert_eq!((program("/a.nes", &config), program("/b.nes", &config)), (mesen, retroarch.clone()));
        // One that is gone, or that is for another console, changes nothing.
        for id in ["ares", "pcsx2", "nonsense"] {
            config.set_start(&rom_id(Path::new("/a.nes")), own(id));
            assert_eq!(program("/a.nes", &config), retroarch);
        }
        let found = candidates_on(&host, &rom("/a.nes", "nes"), &config);
        let installed: Vec<_> = found.iter().filter(|one| one.installed).map(|one| one.id).collect();
        assert_eq!((installed, found.len()), (vec!["retroarch", "mesen"], 3));
    }

    #[test]
    fn file_names_never_become_options() {
        let dir = TempDir::new("dash");
        dir.program("bin/mame");
        let host = test_host(&dir.0);
        let play = |path: &str| rom_command(Path::new(path), "arcade", &Config::default(), &host);
        assert_eq!(args(&play("/roms/cake.zip").unwrap()), ["-nowindow", "-rompath", "/roms", "cake"]);
        assert!(play("/roms/-listxml.zip").unwrap_err().contains("dash"));
    }

    #[test]
    fn flatpaks_get_the_rom_folder() {
        let dir = TempDir::new("flatpak");
        dir.program("bin/flatpak");
        std::fs::create_dir_all(dir.0.join("flatpak/org.DolphinEmu.dolphin-emu")).unwrap();
        let made = rom_command(Path::new("/disc: 1/a.rvz"), "wii", &Config::default(), &test_host(&dir.0)).unwrap();
        let args = args(&made);
        assert_eq!(args[..3], ["run", "--filesystem=/disc\\: 1", "org.DolphinEmu.dolphin-emu"]);
        assert_eq!(args.last().unwrap(), "/disc: 1/a.rvz");
    }

    #[test]
    fn folder_games_are_shared_whole() {
        for (rom, folder) in [
            ("/mnt/Cake/PS3_GAME/USRDIR/EBOOT.BIN", "/mnt/Cake"),
            ("/mnt/NPXX00000/USRDIR/EBOOT.BIN", "/mnt/NPXX00000"),
            ("/mnt/Cake/code/cake.rpx", "/mnt/Cake"),
            ("/mnt/cake.rpx", "/mnt"),
            ("/mnt/PS3/Cake.iso", "/mnt/PS3"),
        ] {
            assert_eq!(whole_game(Path::new(rom)), Path::new(folder));
        }
    }

    #[test]
    fn retroarch_needs_a_core() {
        let dir = TempDir::new("core");
        dir.program("bin/retroarch");
        let host = test_host(&dir.0);
        let config = Config::default();
        let needs = requirements_on(&host, &rom("/a.nes", "nes"), &config);
        assert_eq!(needs.iter().map(|n| n.ready).collect::<Vec<_>>(), [Some(true), Some(false)]);
        assert!(rom_command(Path::new("/a.nes"), "nes", &config, &host).unwrap_err().contains("Core Downloader"));

        let core = dir.file("home/.config/retroarch/cores/fceumm_libretro.so", b"");
        let made = rom_command(Path::new("/a.nes"), "nes", &config, &host).unwrap();
        assert_eq!(args(&made), ["-f", "-L", core.to_str().unwrap(), "/a.nes"]);
    }

    #[test]
    fn skips_emulators_and_cores_that_cannot_open_the_file() {
        let dir = TempDir::new("types");
        let dosbox = dir.program("bin/dosbox");
        let flycast = dir.program("bin/flycast");
        let host = test_host(&dir.0);
        let play = |rom: &str, id: &str| rom_command(Path::new(rom), id, &Config::default(), &host);
        assert_eq!(play("/cave.exe", "dos").unwrap().program, dosbox);
        assert_eq!(play("/race.gdi", "dreamcast").unwrap().program, flycast);
        assert!(play("/cave.zip", "dos").unwrap_err().contains("RetroArch"));
        assert!(play("/race.m3u", "dreamcast").unwrap_err().contains("RetroArch"));

        let retroarch = dir.program("bin/retroarch");
        dir.file("home/.config/retroarch/cores/flycast_libretro.so", b"");
        assert_eq!(play("/race.m3u", "dreamcast").unwrap().program, retroarch);
        dir.file("home/.config/retroarch/cores/mednafen_psx_hw_libretro.so", b"");
        assert!(play("/cake.cue", "psx").is_ok());
        assert!(play("/cake.iso", "psx").unwrap_err().contains("opens .iso files"));
        let other = dir.file("home/.config/retroarch/cores/swanstation_libretro.so", b"");
        assert_eq!(args(&play("/cake.iso", "psx").unwrap())[2], other.to_str().unwrap());
    }

    #[test]
    fn hand_picked_emulators_come_first() {
        let dir = TempDir::new("picked");
        dir.program("bin/mgba-qt");
        let mesen = dir.program("stuff/Mesen");
        let config = Config { emulators: [("mesen".into(), mesen.clone())].into(), ..Default::default() };
        let made = rom_command(Path::new("/a.gba"), "gba", &config, &test_host(&dir.0)).unwrap();
        assert_eq!(made.program, mesen);
    }

    #[test]
    fn switch_uses_whatever_the_user_set_up() {
        let dir = TempDir::new("switch");
        let host = test_host(&dir.0);
        let mut config = Config::default();
        let needs = requirements_on(&host, &rom("/a.xci", "switch"), &config);
        assert_eq!(needs[0].ready, Some(false));
        assert!(needs[1].hint.contains("your own"));
        let mine = dir.program("stuff/mine");
        config.emulators.insert("switch".into(), mine.clone());
        let made = rom_command(Path::new("/a.xci"), "switch", &config, &host).unwrap();
        assert_eq!((made.program.clone(), args(&made)), (mine, vec!["/a.xci".to_owned()]));
    }

    #[test]
    fn windows_emulators_run_through_wine() {
        let dir = TempDir::new("xenia");
        let wine = dir.program("bin/wine");
        let xenia = dir.file("stuff/xenia_canary.exe", b"MZ");
        let config = Config { emulators: [("xenia".into(), xenia.clone())].into(), ..Default::default() };
        let made = rom_command(Path::new("/g/a.iso"), "xbox360", &config, &test_host(&dir.0)).unwrap();
        assert_eq!(made.program, wine);
        assert_eq!(args(&made), [xenia.to_str().unwrap(), "--fullscreen=true", "Z:\\g\\a.iso"]);
    }

    #[test]
    fn finds_windows_and_mac_installs() {
        let dir = TempDir::new("others");
        let exe = dir.file("home/Applications/PCSX2/pcsx2-qt.exe", b"");
        let app = dir.file("home/Applications/PCSX2.app/Contents/MacOS/PCSX2", b"");
        let pcsx2 = programs::by_id("pcsx2").unwrap();
        for (os, path) in [(Os::Windows, exe), (Os::Mac, app)] {
            let host = Host { os, ..test_host(&dir.0) };
            assert_eq!(programs::find(pcsx2, &host), Some(Program::File(path)));
        }
    }

    #[test]
    fn reports_bios_files() {
        let dir = TempDir::new("bios");
        dir.program("bin/pcsx2-qt");
        let host = test_host(&dir.0);
        let bios = |host: &Host| requirements_on(host, &rom("/a.iso", "ps2"), &Config::default())[1].clone();
        assert_eq!(bios(&host).ready, None);
        dir.file("home/.config/PCSX2/bios/dump.bin", b"x");
        assert_eq!(bios(&host).ready, Some(true));
    }

    #[test]
    fn windows_games_need_wine_here_only() {
        let dir = TempDir::new("wine");
        let exe = game(LaunchTarget::Exe { path: "/g/a.exe".into(), args: vec![] });
        let mut host = test_host(&dir.0);
        assert_eq!(requirements_on(&host, &exe, &Config::default())[0].ready, Some(false));
        host.os = Os::Windows;
        assert!(requirements_on(&host, &exe, &Config::default()).is_empty());
    }

    #[test]
    fn hints_name_no_sources() {
        let dir = TempDir::new("hints");
        for (id, _) in consoles() {
            for need in requirements_on(&test_host(&dir.0), &rom("/a", id), &Config::default()) {
                assert!(!need.hint.contains("http") && need.hint.ends_with('.'), "{}", need.hint);
            }
        }
    }
}
