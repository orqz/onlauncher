use super::roms::{self, Kind};
use super::{Added, own_look};
use crate::emulators::host::{Host, Os, extension, is_binary, name_of};
use crate::emulators::programs;
use crate::model::*;
use std::path::{Path, PathBuf};

pub fn scan(config: &Config) -> Vec<Game> {
    let host = Host::current();
    config.local_games.iter().filter(|p| p.exists()).filter_map(|path| game(path, &host)).collect()
}

pub(super) fn game(path: &Path, host: &Host) -> Option<Game> {
    let (title, launch, install_dir) = if extension(path) == "desktop" {
        let shortcut = Shortcut::read(path)?;
        (shortcut.name, LaunchTarget::Exe { path: shortcut.program, args: shortcut.args }, shortcut.dir)
    } else if path.is_file() || host.is_program(path) {
        let launch = LaunchTarget::Exe { path: path.to_owned(), args: Vec::new() };
        (own_look::name(path).unwrap_or_else(|| title(path)), launch, path.parent().map(Path::to_owned))
    } else {
        return None;
    };
    let OwnArt { cover, hero, logo } = own_look::beside(path);
    let game = Game::new(format!("local:{}", path.to_string_lossy()), title, Source::Local, launch);
    Some(Game { install_dir, cover, hero, logo, ..game })
}

/// A folder of unrelated files, such as the downloads.
pub(super) fn is_shared(dir: &Path) -> bool {
    let home = Host::current().home;
    let known = ["applications", "bin", "desktop", "downloads", "games", "programs"];
    let name = dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    dir == home || dir.parent().is_none() || known.contains(&&*name)
}

/// Adds whatever the user picked: a folder of ROMs, a ROM, an emulator or a shortcut. Programs
/// and ROMs that could be several things are handed back so the user can say what they are.
pub fn add_path(path: &Path, config: &mut Config) -> Result<Added, String> {
    add_path_on(&Host::current(), path, config)
}

pub(super) fn add_path_on(host: &Host, path: &Path, config: &mut Config) -> Result<Added, String> {
    let path = std::path::absolute(path).map_err(|_| "That file could not be opened.".to_owned())?;
    let name = name_of(&path);
    if !path.exists() {
        return Err(format!("{name} is no longer there."));
    }
    // Such a path can't be saved in the settings.
    if path.to_str().is_none() {
        return Err(format!("{name} has unreadable characters in its path, so rename it first."));
    }
    let program = host.is_program(&path);
    if program && let Some(emulator) = programs::identify(&path) {
        config.emulators.insert(emulator.id.into(), path);
        return Ok(Added::Emulator(emulator.name.into()));
    }
    if path.is_dir() && !program {
        if path.parent().is_none() && host.os != Os::Windows {
            return Err("Pick the folder that holds your ROMs, not the whole computer.".into());
        }
        if !covered(&path, config) {
            config.rom_dirs.push(path);
        }
        return Ok(Added::RomFolder);
    }
    // Some native games end in .bin, which is also a disc image type.
    if !is_binary(&path) {
        let path = sheet_for(&path).unwrap_or_else(|| path.clone());
        match roms::identify(&path, config) {
            Kind::Known(console) => {
                let mut files = roms::discs_instead(&path, config);
                for disc in &files {
                    // The user may have named the console for the sheet only.
                    if !matches!(roms::identify(disc, config), Kind::Known(_)) {
                        let key = disc.to_string_lossy().into_owned();
                        config.rom_systems.insert(key, console.id.into());
                    }
                }
                if files.is_empty() {
                    files.push(path);
                }
                for file in files {
                    if !covered(&file, config) {
                        config.rom_dirs.push(file);
                    }
                }
                return Ok(Added::Game);
            }
            Kind::Unknown => return Ok(Added::WhichConsole(path)),
            Kind::NotARom => {}
        }
    }
    let shortcut = host.os == Os::Linux && extension(&path) == "desktop";
    if shortcut && Shortcut::read(&path).is_none() {
        return Err(format!("{name} does not start a program."));
    }
    if !program && !shortcut {
        return Err(if is_binary(&path) {
            format!("{name} is not allowed to run yet, so mark it as executable first.")
        } else {
            format!("{name} is not a game, an emulator or a ROM that onlauncher knows.")
        });
    }
    if program {
        return Ok(Added::GameOrEmulator(path));
    }
    add_game(&path, config);
    Ok(Added::Game)
}

pub fn add_game(path: &Path, config: &mut Config) {
    if !config.local_games.iter().any(|known| same(known, path)) {
        config.local_games.push(path.to_owned());
    }
}

/// Removes what the user added. The files stay. False when it was not added by itself.
pub fn forget(path: &Path, config: &mut Config) -> bool {
    let count = |config: &Config| config.rom_dirs.len() + config.local_games.len() + config.emulators.len();
    let before = count(config);
    config.rom_dirs.retain(|p| p != path);
    config.local_games.retain(|p| p != path);
    config.emulators.retain(|_, p| p != path);
    let found = count(config) < before;
    if found {
        config.rom_systems.remove(&*path.to_string_lossy());
    }
    found
}

/// Whether a scan already finds this ROM or folder.
fn covered(path: &Path, config: &Config) -> bool {
    config.rom_dirs.iter().any(|dir| path.starts_with(dir) || same(dir, path))
}

fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Picking the data half of a cue/bin pair means the cue sheet.
fn sheet_for(path: &Path) -> Option<PathBuf> {
    matches!(extension(path).as_str(), "bin" | "img").then(|| path.with_extension("cue")).filter(|p| p.is_file())
}

/// A readable name from the file, or from its folder when the file is just called "game".
fn title(path: &Path) -> String {
    let own = clean(&path.file_stem().unwrap_or_default().to_string_lossy());
    let vague = ["", "game", "start", "launch", "launcher", "play", "run", "main", "app", "client", "nw", "bin"];
    if !vague.contains(&own.to_lowercase().as_str()) {
        return own;
    }
    let technical = ["bin", "binaries", "win64", "win32", "x64", "x86", "linux", "release", "build"];
    let folder = path
        .ancestors()
        .skip(1)
        .filter_map(Path::file_name)
        .map(|f| f.to_string_lossy())
        .find(|f| !technical.contains(&f.to_lowercase().as_str()))
        .map(|f| clean(&f));
    folder.filter(|f| !f.is_empty()).unwrap_or(if own.is_empty() { name_of(path) } else { own })
}

/// "HollowCake-Win64-Shipping" becomes "Hollow Cake".
pub(super) fn clean(name: &str) -> String {
    const NOISE: &[&str] = &[
        "x64",
        "x86",
        "win64",
        "win32",
        "win",
        "windows",
        "linux",
        "amd64",
        "aarch64",
        "arm64",
        "64bit",
        "32bit",
        "64",
        "shipping",
        "release",
        "appimage",
        "setup",
        "portable",
        "launcher",
        "installer",
    ];
    let name = name.replace("x86_64", "x64");
    let mut words: Vec<String> = name.split([' ', '_', '-']).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    // Only from the end, so "Linux Tycoon" keeps its name.
    while let Some(last) = words.last().map(|w| w.to_lowercase()) {
        let number = last.strip_prefix('v').unwrap_or(&last);
        let version = number.contains('.') && number.chars().all(|c| c.is_ascii_digit() || c == '.');
        let version =
            version || (last.starts_with('v') && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
        if words.len() == 1 || !(version || NOISE.contains(&last.as_str())) {
            break;
        }
        words.pop();
    }
    let name = match words.as_slice() {
        [single] => split_words(single),
        _ => words.join(" "),
    };
    if name.chars().any(char::is_uppercase) { name } else { capitals(&name) }
}

/// "night bus" becomes "Night Bus".
fn capitals(name: &str) -> String {
    let large = |word: &str| {
        let mut letters = word.chars();
        letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect::<String>()
    };
    name.split(' ').map(large).collect::<Vec<_>>().join(" ")
}

/// Puts spaces into names written as one word: "HollowCake2" becomes "Hollow Cake 2".
fn split_words(word: &str) -> String {
    let letters: Vec<char> = word.chars().collect();
    let mut text = String::new();
    for (i, &c) in letters.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| letters[b]);
        let starts_word = before.is_some_and(|b| b.is_lowercase() && (c.is_uppercase() || c.is_ascii_digit()));
        // Short beginnings such as "eFootball" or "h3" are part of the name.
        if starts_word && i > 2 {
            text.push(' ');
        }
        text.push(c);
    }
    text
}

/// A value from the main part of a Linux `.desktop` file.
pub(super) fn desktop_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim().to_owned())
}

#[derive(Debug, PartialEq)]
pub(super) struct Shortcut {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub dir: Option<PathBuf>,
}

impl Shortcut {
    fn read(path: &Path) -> Option<Self> {
        Self::parse(&std::fs::read_to_string(path).ok()?)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let value = |key: &str| desktop_value(text, key);
        if value("Type").is_some_and(|t| t != "Application") {
            return None;
        }
        let mut words = split_exec(&value("Exec")?).into_iter();
        let program = words.next().filter(|p| !p.is_empty())?;
        Some(Shortcut {
            name: value("Name")?,
            program: program.into(),
            args: words.collect(),
            dir: value("Path").map(PathBuf::from).filter(|dir| dir.is_absolute()),
        })
    }
}

/// Splits an `Exec` line by the rules of the Desktop Entry specification and drops the
/// placeholders for files, since no file is being opened.
fn split_exec(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut started, mut quoted) = (false, false);
    // Backslashes are escaped once for the file and once for the command.
    let line = line.replace("\\\\", "\\");
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' => {
                word.extend(chars.next());
                started = true;
            }
            '%' => {
                if let Some('%') = chars.next() {
                    word.push('%');
                    started = true;
                }
            }
            ' ' | '\t' if !quoted => {
                if std::mem::take(&mut started) {
                    words.push(std::mem::take(&mut word));
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::test_host;
    use crate::testing::TempDir;

    #[test]
    fn makes_readable_titles() {
        for (path, wanted) in [
            ("/g/HollowCake-Win64-Shipping.exe", "Hollow Cake"),
            ("/g/Cake_Quest-1.2.3-x86_64.AppImage", "Cake Quest"),
            ("/g/Cake Quest 2/bin/game.exe", "Cake Quest 2"),
            ("/g/CakeQuest2.exe", "Cake Quest 2"),
            ("/g/Linux Tycoon", "Linux Tycoon"),
            ("/g/FTL", "FTL"),
            ("/g/night-bus-launcher.sh", "Night Bus"),
            ("/g/osu_x64.exe", "Osu"),
        ] {
            assert_eq!(title(Path::new(path)), wanted);
        }
    }

    #[test]
    fn reads_shortcuts() {
        let text = "[Desktop Entry]\nType=Application\nName=Cake\nExec=\"/opt/my cake/run\" --size=100%% %U\n[Desktop Action x]\nExec=no\n";
        let shortcut = Shortcut::parse(text).unwrap();
        assert_eq!(shortcut.program, Path::new("/opt/my cake/run"));
        assert_eq!(shortcut.args, ["--size=100%"]);
        assert_eq!(shortcut.dir, None);
        #[cfg(unix)]
        {
            let text = "[Desktop Entry]\nName=Cake\nExec=cake\nPath=/opt/my cake\n";
            assert_eq!(Shortcut::parse(text).unwrap().dir, Some("/opt/my cake".into()));
        }
        assert!(Shortcut::parse("[Desktop Entry]\nType=Link\nName=x\nURL=y").is_none());
    }

    #[test]
    fn reads_shortcuts_made_by_wine() {
        let text = r#"[Desktop Entry]
Name=Cake
Exec=env WINEPREFIX="/home/me/.wine" wine C:\\\\Cake\\\\Cake\\ Quest.lnk
"#;
        let shortcut = Shortcut::parse(text).unwrap();
        assert_eq!(shortcut.program, Path::new("env"));
        assert_eq!(shortcut.args, ["WINEPREFIX=/home/me/.wine", "wine", r"C:\Cake\Cake Quest.lnk"]);
    }

    #[cfg(unix)]
    #[test]
    fn sorts_out_what_was_picked() {
        let dir = TempDir::new("add");
        let host = test_host(&dir.0);
        let mut config = Config::default();
        let mut add = |path: &Path| add_path_on(&host, path, &mut config);

        let emulator = dir.program("PCSX2-x64.AppImage");
        assert!(matches!(add(&emulator), Ok(Added::Emulator(name)) if name == "PCSX2"));
        let game = dir.program("Cake Quest");
        assert!(matches!(add(&game), Ok(Added::GameOrEmulator(path)) if path == game));
        let native = dir.program("cake.bin");
        assert!(matches!(add(&native), Ok(Added::GameOrEmulator(path)) if path == native));
        let rom = dir.file("one/Cake.gba", b"");
        assert!(matches!(add(&rom), Ok(Added::Game)));
        let folder = dir.0.join("one");
        assert!(matches!(add(&folder), Ok(Added::RomFolder)));
        assert!(matches!(add(&folder), Ok(Added::RomFolder)));

        let unclear = dir.file("Cake.iso", b"");
        assert!(matches!(add(&unclear), Ok(Added::WhichConsole(path)) if path == unclear));
        assert!(add(&dir.file("notes.txt", b"hi")).is_err());
        assert!(add(&dir.0.join("gone")).is_err());
        assert!(add(Path::new("/")).is_err());

        assert_eq!(config.emulators["pcsx2"], emulator);
        assert!(config.local_games.is_empty());
        assert_eq!(config.rom_dirs, [rom.clone(), folder.clone()]);
        assert_eq!(roms::scan(&config).len(), 1);

        add_game(&game, &mut config);
        add_game(&game, &mut config);
        assert_eq!(config.local_games, [game]);
        let key = unclear.to_string_lossy().into_owned();
        config.rom_systems.insert(key, "ps2".into());
        assert!(matches!(add_path_on(&host, &unclear, &mut config), Ok(Added::Game)));
        assert_eq!(config.rom_dirs, [rom, folder, unclear]);
    }

    /// Other systems refuse to create such a file.
    #[cfg(target_os = "linux")]
    #[test]
    fn refuses_paths_that_cannot_be_saved() {
        use std::os::unix::ffi::OsStrExt;
        let dir = TempDir::new("unreadable");
        let rom = dir.0.join(std::ffi::OsStr::from_bytes(b"Cake\xff.gba"));
        std::fs::write(&rom, b"").unwrap();
        let mut config = Config::default();
        assert!(add_path_on(&test_host(&dir.0), &rom, &mut config).is_err());
        assert!(serde_json::to_vec(&config).is_ok() && config.rom_dirs.is_empty());
    }

    #[test]
    fn picking_half_a_disc_adds_its_sheet() {
        let dir = TempDir::new("sheet");
        let cue = dir.file("PSX/Cake.cue", b"FILE \"Cake.bin\" BINARY");
        let bin = dir.file("PSX/Cake.bin", b"");
        let mut config = Config::default();
        assert!(add_path_on(&test_host(&dir.0), &bin, &mut config).is_ok());
        assert_eq!(config.rom_dirs, [cue]);
    }

    #[test]
    fn a_sheet_for_playstation_2_adds_its_disc() {
        let dir = TempDir::new("sheet-ps2");
        let host = test_host(&dir.0);
        let cue = dir.file("misc/Cake.cue", b"FILE \"Cake.bin\" BINARY");
        let bin = dir.file("misc/Cake.bin", b"");
        let mut config = Config::default();
        let asked = add_path_on(&host, &bin, &mut config);
        assert!(matches!(asked, Ok(Added::WhichConsole(path)) if path == cue));
        let key = cue.to_string_lossy().into_owned();
        config.rom_systems.insert(key, "ps2".into());
        assert!(matches!(add_path_on(&host, &cue, &mut config), Ok(Added::Game)));
        assert_eq!(config.rom_dirs, [bin]);
        let games = roms::scan(&config);
        assert_eq!((games.len(), &*games[0].platform), (1, "PlayStation 2"));
    }
}
