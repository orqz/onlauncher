//! ROMs and disc images in the folders the user added.
use crate::emulators::consoles::{self, Console};
use crate::emulators::host::extension;
use crate::emulators::rom_id;
use crate::model::*;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Deep enough for `ROMs/PSP/PSP/GAME/<id>`, while a wrong pick still ends quickly.
const MAX_DEPTH: usize = 8;

/// Types worth listing even when the console cannot be worked out.
const DISCS: &[&str] =
    &["iso", "bin", "cue", "chd", "cso", "zso", "rvz", "gcz", "wia", "ciso", "pbp", "ccd", "img", "m3u"];

/// Text files that name the real disc files.
const LISTS: &[&str] = &["cue", "gdi", "m3u", "ccd"];

/// Consoles whose emulators open the disc files, but not the lists that name them.
const NO_LISTS: &[&str] = &["ps2"];

#[derive(Clone, Copy)]
pub enum Kind {
    Known(&'static Console),
    /// A game for sure, but more than one console uses this type.
    Unknown,
    NotARom,
}

/// `rom_dirs` may also hold single files, for ROMs added one at a time.
pub fn scan(config: &Config) -> Vec<Game> {
    find(&config.rom_dirs, config, &mut || true)
}

/// The games in these files and folders. `go_on` is asked before every step, and what was found until it
/// says no is returned.
pub fn find(roots: &[PathBuf], config: &Config, go_on: &mut dyn FnMut() -> bool) -> Vec<Game> {
    let mut files = Vec::new();
    let mut visited = HashSet::new();
    for root in roots {
        if root.is_dir() {
            collect(root, MAX_DEPTH, &mut visited, &mut files, go_on);
        } else if root.is_file() {
            files.push(root.clone());
        }
    }
    let (mut hidden, mut sheets) = (HashSet::new(), HashSet::new());
    let mut discs = Vec::new();
    for file in &files {
        if !go_on() {
            break;
        }
        let listed = listed_files(file);
        let instead = discs_instead(file, config);
        if instead.is_empty() {
            hidden.extend(listed.iter().map(|p| key(p)));
            if matches!(extension(file).as_str(), "cue" | "ccd" | "gdi") {
                sheets.insert(key(&file.with_extension("")));
            }
        } else {
            hidden.insert(key(file));
            let others = listed.iter().filter(|p| !instead.contains(p));
            hidden.extend(others.map(|p| key(p)));
            discs.extend(instead);
        }
    }
    files.extend(discs);
    let mut seen = HashSet::new();
    files.retain(|f| !hidden.contains(&key(f)) && !is_companion(f, &sheets) && seen.insert(f.clone()));
    files.iter().take_while(|_| go_on()).filter_map(|path| game(path, config)).collect()
}

fn game(path: &Path, config: &Config) -> Option<Game> {
    let console = match identify(path, config) {
        Kind::Known(console) => Some(console),
        Kind::Unknown => None,
        Kind::NotARom => return None,
    };
    Some(Game {
        id: rom_id(path),
        title: title(path),
        source: Source::Emulated,
        platform: console.map_or("Unknown console", |c| c.name).into(),
        launch: LaunchTarget::Rom { path: path.to_owned(), system: console.map_or("unknown", |c| c.id).into() },
        install_dir: path.parent().map(Path::to_owned),
        steam_appid: None,
        cover: art_beside(path),
        hero: None,
        logo: None,
        playtime: None,
        last_played: None,
        original: None,
    })
}

/// Follows links, but enters every real folder only once, so loops end.
fn collect(
    dir: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    files: &mut Vec<PathBuf>,
    go_on: &mut dyn FnMut() -> bool,
) {
    if !dir.canonicalize().is_ok_and(|real| visited.insert(real)) {
        return;
    }
    if let Some(program) = ps3_program(dir) {
        files.push(program);
        return;
    }
    let Ok(entries) = dir.read_dir() else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .take_while(|_| go_on())
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    paths.sort();
    for path in paths {
        if !go_on() {
            return;
        }
        if path.is_file() {
            files.push(path);
        } else if depth > 0 && path.is_dir() {
            collect(&path, depth - 1, visited, files, go_on);
        }
    }
}

/// PlayStation 3 games are often a whole folder instead of one file.
fn ps3_program(dir: &Path) -> Option<PathBuf> {
    ["PS3_GAME/USRDIR/EBOOT.BIN", "USRDIR/EBOOT.BIN"].iter().map(|p| dir.join(p)).find(|p| p.is_file())
}

/// The file, or the whole folder of a PlayStation 3 game.
pub fn whole(path: &Path) -> &Path {
    if !path.ends_with("USRDIR/EBOOT.BIN") {
        return path;
    }
    path.ancestors().skip(2).find(|dir| !dir.ends_with("PS3_GAME")).unwrap_or(path)
}

/// Works out the console: the user's own choice, the folder, the file type, then the contents.
pub fn identify(path: &Path, config: &Config) -> Kind {
    let ext = extension(path);
    if let Some(console) = config.rom_systems.get(&*path.to_string_lossy()).and_then(|id| consoles::by_id(id)) {
        return Kind::Known(console);
    }
    if path.ends_with("USRDIR/EBOOT.BIN") {
        return consoles::by_id("ps3").map_or(Kind::NotARom, Kind::Known);
    }
    if ext == "md" && is_document(path) {
        return Kind::NotARom;
    }
    // Above the home folder, a user called "ds" would turn every archive into a game.
    let home = data_dir().parent().map(Path::to_owned).unwrap_or_default();
    let folders =
        path.ancestors().skip(1).take(MAX_DEPTH).take_while(|dir| !home.starts_with(dir)).filter_map(Path::file_name);
    let by_folder = folders.filter_map(|f| consoles::by_folder(&f.to_string_lossy())).find(|c| c.accepts(&ext));
    if let Some(console) = by_folder.or_else(|| consoles::by_extension(&ext)) {
        return Kind::Known(console);
    }
    let listed = listed_files(path);
    let contents = listed.iter().find(|p| p.is_file()).map_or(path, PathBuf::as_path);
    if let Some(console) = by_contents(contents) {
        return Kind::Known(console);
    }
    // A playlist without any discs in it is just music.
    let playlist = ext == "m3u"
        && !listed.iter().any(|p| DISCS.contains(&&*extension(p)) || consoles::by_extension(&extension(p)).is_some());
    if DISCS.contains(&&*ext) && !playlist {
        // The folder may know the discs of a playlist, but not the playlist itself.
        let disc = listed.iter().find(|p| p.is_file() && extension(p) != "m3u");
        match disc.filter(|_| ext == "m3u").map(|p| identify(p, config)) {
            Some(Kind::Known(console)) if NO_LISTS.contains(&console.id) => Kind::Known(console),
            _ => Kind::Unknown,
        }
    } else {
        Kind::NotARom
    }
}

/// The discs to open in place of this list. Empty when the list itself is what gets opened.
pub fn discs_instead(path: &Path, config: &Config) -> Vec<PathBuf> {
    let is_list = |path: &Path| LISTS.contains(&extension(path).as_str());
    let unused =
        is_list(path) && matches!(identify(path, config), Kind::Known(console) if NO_LISTS.contains(&console.id));
    if !unused {
        return Vec::new();
    }
    // A sheet names the tracks of one disc, a playlist has a disc on every line.
    let first_track = |sheet: &Path| listed_files(sheet).into_iter().find(|p| p.is_file());
    if extension(path) != "m3u" {
        return first_track(path).into_iter().collect();
    }
    listed_files(path)
        .into_iter()
        .filter(|disc| disc.is_file())
        .filter_map(|disc| if is_list(&disc) { first_track(&disc) } else { Some(disc) })
        .collect()
}

fn is_document(path: &Path) -> bool {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    // Mega Drive games share their file type with notes, but are never plain text.
    let mut start = Vec::new();
    let read = File::open(path).is_ok_and(|file| file.take(512).read_to_end(&mut start).is_ok());
    ["readme", "license", "changelog", "notes"].iter().any(|word| stem.starts_with(word))
        || (read && !start.is_empty() && !start.contains(&0))
}

/// Files that sit next to games without being one. `sheets` has every disc sheet without its type.
fn is_companion(path: &Path, sheets: &HashSet<String>) -> bool {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    match extension(path).as_str() {
        // BIOS sets that arcade games load by themselves.
        "zip" | "7z" => ["neogeo", "qsound", "pgm", "naomi", "awbios", "decocass", "skns"].contains(&stem.as_str()),
        // Setup tools that come with DOS games.
        "exe" | "com" | "bat" => {
            let tools =
                ["setup", "install", "config", "uninst", "sound", "setsound", "dos4gw", "cwsdpmi", "readme", "help"];
            tools.iter().any(|tool| stem.starts_with(tool))
        }
        // Tracks whose sheet names them differently.
        "bin" | "img" => {
            let game = stem.split(" (track ").next().unwrap_or(&stem);
            sheets.contains(&key(&path.with_file_name(game)))
        }
        _ => false,
    }
}

/// The files a cue sheet, GDI, CCD or playlist stands for.
pub fn listed_files(path: &Path) -> Vec<PathBuf> {
    let ext = extension(path);
    if !LISTS.contains(&ext.as_str()) {
        return Vec::new();
    }
    if ext == "ccd" {
        return vec![path.with_extension("img"), path.with_extension("sub")];
    }
    let mut bytes = Vec::new();
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    if file.take(1 << 20).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let folder = path.parent().unwrap_or(path);
    String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| listed_name(line.trim(), &ext))
        .map(|name| folder.join(name.replace('\\', "/")))
        .collect()
}

fn listed_name<'a>(line: &'a str, ext: &str) -> Option<&'a str> {
    let quoted = || line.split('"').nth(1);
    let name = match ext {
        "cue" => {
            let rest = line.get(..5).filter(|start| start.eq_ignore_ascii_case("file ")).map(|_| line[5..].trim())?;
            // Without quotes the name ends before the last word, which is the type.
            quoted().or_else(|| rest.rsplit_once(' ').map(|(name, _)| name.trim()))
        }
        // Track, start, type, sector size, name, offset.
        "gdi" => quoted().or_else(|| line.split_whitespace().nth(4)),
        _ => (!line.starts_with('#')).then_some(line),
    };
    name.filter(|n| !n.is_empty())
}

/// Sheets are often written with different case than the files they name.
fn key(path: &Path) -> String {
    let parts: Vec<_> = path.components().filter(|c| !matches!(c, std::path::Component::CurDir)).collect();
    parts.iter().collect::<PathBuf>().to_string_lossy().to_lowercase()
}

/// Reads the marks consoles look for on their own discs and cartridges.
fn by_contents(path: &Path) -> Option<&'static Console> {
    let mut file = File::open(path).ok()?;
    let mut read = |offset: u64, length: usize| {
        let mut bytes = Vec::with_capacity(length);
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.by_ref().take(length as u64).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    let start = read(0, 0x200)?;
    let at = |offset: usize, mark: &[u8]| start.get(offset..).is_some_and(|rest| rest.starts_with(mark));

    // Raw disc images have 16 bytes in front of every sector.
    let sega = |mark: &[u8]| at(0, mark) || at(16, mark);
    let id = if sega(b"SEGA SEGASATURN") {
        "saturn"
    } else if sega(b"SEGADISCSYSTEM") {
        "segacd"
    } else if sega(b"SEGA SEGAKATANA") {
        "dreamcast"
    } else if at(0x100, b"SEGA 32X") {
        "32x"
    } else if at(0x100, b"SEGA") {
        "megadrive"
    } else if at(0x18, b"\x5d\x1c\x9e\xa3") {
        "wii"
    } else if at(0x1c, b"\xc2\x33\x9f\x3d") {
        "gamecube"
    } else if at(0, b"RVZ\x01") || at(0, b"WIA\x01") {
        match start.get(0x48..0x4c)? {
            [0, 0, 0, 1] => "gamecube",
            [0, 0, 0, 2] => "wii",
            _ => return None,
        }
    } else if at(0x800, b"PlayStation3") || read(0x800, 12)? == b"PlayStation3" {
        "ps3"
    } else {
        // The volume label sector, for plain images and the two raw layouts.
        let label = [16 * 2048, 16 * 2352 + 16, 16 * 2352 + 24]
            .into_iter()
            .filter_map(|sector| read(sector + 8, 16))
            .find(|label| label.starts_with(b"PLAYSTATION") || label.starts_with(b"PSP GAME"))?;
        if label.starts_with(b"PSP GAME") {
            "psp"
        } else {
            // Both use the same label, but only PlayStation 2 discs have a BOOT2 line near the start.
            let beginning = read(0, 2 << 20)?;
            let has = |mark: &[u8]| beginning.windows(mark.len()).any(|w| w == mark);
            if has(b"BOOT2") {
                "ps2"
            } else if has(b"cdrom:") {
                "psx"
            } else {
                return None;
            }
        }
    };
    consoles::by_id(id)
}

fn art_beside(path: &Path) -> Option<PathBuf> {
    ["png", "jpg", "jpeg", "webp"].iter().map(|ext| path.with_extension(ext)).find(|p| p.is_file())
}

/// A readable title, taken from the folder when the file name says nothing.
fn title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let vague = ["eboot", "default", "boot", "game", "disc", "disk", "image", "track01"];
    let folder = path
        .ancestors()
        .skip(1)
        .filter_map(Path::file_name)
        .map(|f| f.to_string_lossy())
        .find(|f| !["USRDIR", "PS3_GAME", "code"].contains(&&**f));
    match folder {
        Some(folder) if vague.contains(&&*stem.to_lowercase()) || extension(path) == "rpx" => clean_title(&folder),
        _ => clean_title(&stem),
    }
}

/// "Legend_of_Zelda, The (USA) (Rev 1) [!]" becomes "The Legend of Zelda".
pub fn clean_title(name: &str) -> String {
    let mut text = String::new();
    let mut rest = name;
    while let Some(open) = rest.find(['(', '[']) {
        text.push_str(&rest[..open]);
        let close = if rest[open..].starts_with('(') { ')' } else { ']' };
        let Some(length) = rest[open..].find(close) else {
            rest = &rest[open..];
            break;
        };
        let tag = &rest[open + 1..open + length];
        // Discs of one game need to stay apart.
        if ["disc ", "disk ", "side "].iter().any(|d| tag.to_lowercase().starts_with(d)) {
            text.push_str(&format!("({tag})"));
        }
        rest = &rest[open + length + 1..];
    }
    text.push_str(rest);

    if !text.trim().contains(' ') {
        text = text.replace('_', " ");
    }
    let mut words: Vec<&str> = text.split_whitespace().collect();
    while words.len() > 1 && ["USA", "EUR", "JPN", "PAL", "NTSC"].contains(words.last().unwrap_or(&"")) {
        words.pop();
    }
    let text = words.join(" ");
    let text = ["The", "A", "An"].iter().find_map(|article| move_article(&text, article)).unwrap_or(text);
    if text.is_empty() { name.trim().to_owned() } else { text }
}

fn move_article(text: &str, article: &str) -> Option<String> {
    let (before, after) = text.split_once(&format!(", {article}"))?;
    (after.is_empty() || after.starts_with(" -") || after.starts_with(" ("))
        .then(|| format!("{article} {before}{after}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;

    fn scan_dir(dir: &TempDir) -> Vec<(String, String)> {
        let config = Config { rom_dirs: vec![dir.0.clone()], ..Default::default() };
        let mut found: Vec<_> = scan(&config).into_iter().map(|g| (g.title, g.platform)).collect();
        found.sort();
        found
    }

    fn pair(title: &str, platform: &str) -> (String, String) {
        (title.into(), platform.into())
    }

    #[test]
    fn cleans_titles() {
        for (name, title) in [
            ("Legend of Cakes, The - Oven of Time (USA) (Rev 1) [!]", "The Legend of Cakes - Oven of Time"),
            ("Cake_Racer_USA", "Cake Racer"),
            ("Long Story (Europe) (Disc 2)", "Long Story (Disc 2)"),
            ("(USA)", "(USA)"),
            ("Broken (tag", "Broken (tag"),
            ("ケーキ (Japan)", "ケーキ"),
        ] {
            assert_eq!(clean_title(name), title);
        }
    }

    #[test]
    fn folders_tell_discs_apart() {
        let dir = TempDir::new("roms-folders");
        for name in ["PS2/One.iso", "Sony - PSP/Two.iso", "GameCube/sub/Three.iso", "misc/Four.iso", "misc/Five.gba"] {
            dir.file(name, b"");
        }
        dir.file("misc/song.mp3", b"");
        dir.file("Mega Drive/README.md", b"");
        dir.file("Mega Drive/Shopping.md", b"# Milk and eggs");
        dir.file("Mega Drive/Six.md", b"");
        assert_eq!(
            scan_dir(&dir),
            [
                pair("Five", "Game Boy Advance"),
                pair("Four", "Unknown console"),
                pair("One", "PlayStation 2"),
                pair("Six", "Mega Drive"),
                pair("Three", "GameCube"),
                pair("Two", "PlayStation Portable"),
            ]
        );
    }

    #[test]
    fn lists_each_disc_game_once() {
        let dir = TempDir::new("roms-discs");
        dir.file("PSX/Solo.cue", b"FILE \"SOLO data.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n");
        dir.file("PSX/Solo Data.bin", b"");
        dir.file("PSX/Empty.cue", b"");
        dir.file("PSX/Empty (Track 1).bin", b"");
        dir.file("PSX/Epic.m3u", b"#EXTM3U\nEpic (Disc 1).cue\ndiscs\\Epic (Disc 2).chd\n");
        dir.file("PSX/Epic (Disc 1).cue", b"FILE epic1.bin BINARY\n");
        dir.file("PSX/epic1.bin", b"");
        dir.file("PSX/discs/Epic (Disc 2).chd", b"");
        dir.file("Dreamcast/Race.gdi", b"2\n1 0 4 2352 track01.bin 0\n2 600 0 2352 \"track 02.raw\" 0\n");
        dir.file("Dreamcast/track01.bin", b"");
        dir.file("music/mix.m3u", b"song.mp3\n");
        let titles: Vec<_> = scan_dir(&dir).into_iter().map(|(t, _)| t).collect();
        assert_eq!(titles, ["Empty", "Epic", "Race", "Solo"]);
    }

    #[test]
    fn lists_the_discs_when_the_emulator_opens_no_lists() {
        let dir = TempDir::new("roms-ps2");
        dir.file("PS2/Epic.m3u", b"Epic (Disc 1).chd\nEpic (Disc 2).cue\n");
        dir.file("PS2/Epic (Disc 1).chd", b"");
        dir.file("PS2/Epic (Disc 2).cue", b"FILE \"Epic (Disc 2).bin\" BINARY\n");
        dir.file("PS2/Epic (Disc 2).bin", b"");
        dir.file("PS2/Solo.cue", b"FILE \"Solo (Track 1).bin\" BINARY\nFILE \"Solo (Track 2).bin\" BINARY\n");
        dir.file("PS2/Solo (Track 1).bin", b"");
        dir.file("PS2/Solo (Track 2).bin", b"");
        let config = Config { rom_dirs: vec![dir.0.clone()], ..Default::default() };
        let games = scan(&config);
        assert!(games.iter().all(|g| g.platform == "PlayStation 2"));
        let mut ids: Vec<_> = games.into_iter().map(|g| g.id).collect();
        ids.sort();
        let id = |name: &str| format!("rom:{}", dir.0.join("PS2").join(name).to_string_lossy());
        assert_eq!(ids, [id("Epic (Disc 1).chd"), id("Epic (Disc 2).bin"), id("Solo (Track 1).bin")]);
    }

    #[test]
    fn reads_disc_contents_when_the_folder_says_nothing() {
        let dir = TempDir::new("roms-contents");
        let mut wii = vec![0; 0x200];
        wii[0x18..0x1c].copy_from_slice(b"\x5d\x1c\x9e\xa3");
        dir.file("Wheel.iso", &wii);
        let mut ps2 = vec![0; 0x9000];
        ps2[0x8008..0x8013].copy_from_slice(b"PLAYSTATION");
        dir.file("Odd.iso", &ps2);
        ps2[0x8800..0x8805].copy_from_slice(b"BOOT2");
        dir.file("Two.iso", &ps2);
        let found = scan_dir(&dir);
        assert_eq!(found, [pair("Odd", "Unknown console"), pair("Two", "PlayStation 2"), pair("Wheel", "Wii")]);
    }

    #[test]
    fn uses_saved_consoles_art_and_stable_ids() {
        let dir = TempDir::new("roms-saved");
        let rom = dir.file("Thing.iso", b"");
        let art = dir.file("Thing.png", b"");
        let name = rom.to_string_lossy().into_owned();
        let config = Config {
            rom_dirs: vec![dir.0.clone(), rom.clone()],
            rom_systems: [(name.clone(), "xbox".into())].into(),
            ..Default::default()
        };
        let games = scan(&config);
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].id.clone(), &*games[0].platform), (format!("rom:{name}"), "Xbox"));
        assert_eq!(games[0].cover, Some(art));
    }

    #[test]
    fn finds_folder_games_and_skips_setup_tools() {
        let dir = TempDir::new("roms-whole");
        dir.file("PS3/Blocks [ID]/PS3_GAME/USRDIR/EBOOT.BIN", b"");
        dir.file("PS3/Blocks [ID]/PS3_GAME/USRDIR/data.bin", b"");
        dir.file("DOS/Cave/CAVE.EXE", b"");
        dir.file("DOS/Cave/SETUP.EXE", b"");
        assert_eq!(scan_dir(&dir), [pair("Blocks", "PlayStation 3"), pair("CAVE", "DOS")]);
    }

    #[cfg(unix)]
    #[test]
    fn survives_link_loops() {
        let dir = TempDir::new("roms-loop");
        dir.file("GBA/One.gba", b"");
        std::os::unix::fs::symlink(&dir.0, dir.0.join("GBA/again")).unwrap();
        assert_eq!(scan_dir(&dir).len(), 1);
    }
}
