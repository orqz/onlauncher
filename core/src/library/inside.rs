//! Finds the program in the folder of a game.
use super::local::{clean, is_shared};
use crate::emulators::host::{Host, extension};
use crate::emulators::programs;
use crate::meta::match_key;
use std::path::{Path, PathBuf};

const MOST_FILES: usize = 1000;
/// Where some games keep their program when there is none at the top.
const DEEPER: &[&str] = &["binaries", "bin", "win64", "win32", "x64", "x86", "linux", "build", "game"];
const LEVELS: usize = 3;

/// None when nothing looks like a game, or when the folder holds all sorts of files.
pub(super) fn program(dir: &Path, host: &Host) -> Option<PathBuf> {
    if is_shared(dir) { None } else { look(dir, dir, LEVELS, host) }
}

fn look(top: &Path, dir: &Path, levels: usize, host: &Host) -> Option<PathBuf> {
    let paths: Vec<PathBuf> = dir.read_dir().ok()?.flatten().take(MOST_FILES).map(|entry| entry.path()).collect();
    let programs: Vec<&PathBuf> = paths.iter().filter(|path| host.is_program(path)).collect();
    if programs.iter().any(|path| programs::identify(path).is_some()) {
        return None;
    }
    let key = |path: &Path| match_key(&clean(&path.file_stem().unwrap_or_default().to_string_lossy()));
    let folder = match_key(&clean(&top.file_name()?.to_string_lossy()));
    let size = |path: &&&PathBuf| path.metadata().map_or(0, |about| about.len());
    let named = programs.iter().filter(|path| key(path) == folder && !folder.is_empty()).max_by_key(size);
    if let Some(found) = named.or_else(|| programs.iter().filter(|path| !is_helper(path)).max_by_key(size)) {
        return Some((*found).clone());
    }
    let deeper = |path: &&PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        DEEPER.contains(&&*name) && path.is_dir()
    };
    let mut folders = paths.iter().filter(deeper).filter(|_| levels > 1);
    folders.find_map(|folder| look(top, folder, levels - 1, host))
}

/// Programs that come along with games.
fn is_helper(path: &Path) -> bool {
    const STARTS: &[&str] =
        &["setup", "install", "unins", "update", "patch", "config", "settings", "dxsetup", "dotnet", "steamcmd"];
    const PARTS: &[&str] = &[
        "crashhandler",
        "crashreport",
        "crashpad",
        "crashsender",
        "redist",
        "prereq",
        "anticheat",
        "battleye",
        "subprocess",
        "helper",
        "installer",
        "ffmpeg",
    ];
    let name = match_key(&path.file_stem().unwrap_or_default().to_string_lossy());
    STARTS.iter().any(|word| name.starts_with(word))
        || PARTS.iter().any(|word| name.contains(word))
        || matches!(extension(path).as_str(), "py" | "pl")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::emulators::host::test_host;
    use crate::testing::TempDir;

    #[test]
    fn finds_the_game_among_its_helpers() {
        let dir = TempDir::new("inside");
        let host = test_host(&dir.0);
        let found = |name: &str| program(&dir.0.join(name), &host);
        let large = |name: &str| dir.file(name, vec![0; 5000]);

        large("Hollow Cake/unins000.exe");
        large("Hollow Cake/UnityCrashHandler64.exe");
        large("Hollow Cake/vc_redist.x64.exe");
        assert_eq!(found("Hollow Cake"), None);
        let small = dir.file("Hollow Cake/hc.exe", b"MZ");
        assert_eq!(found("Hollow Cake"), Some(small));
        let larger = dir.file("Hollow Cake/cake.exe", b"MZ and more");
        assert_eq!(found("Hollow Cake"), Some(larger));
        let named = dir.file("Hollow Cake/HollowCake-Win64-Shipping.exe", b"MZ");
        assert_eq!(found("Hollow Cake"), Some(named));

        // A game may be named like a helper.
        let update = dir.file("Update Day/UpdateDay.exe", b"MZ");
        assert_eq!(found("Update Day"), Some(update));
        let deep = dir.file("Quail/Binaries/Win64/Quail.exe", b"MZ");
        assert_eq!(found("Quail"), Some(deep));
        dir.file("Shelf/One/One.exe", b"MZ");
        assert_eq!(found("Shelf"), None, "a folder of games is not a game");
        dir.file("Downloads/One.exe", b"MZ");
        assert_eq!(found("Downloads"), None);
        dir.program("Consoles/PCSX2-x64.AppImage");
        dir.program("Consoles/tool");
        assert_eq!((found("Consoles"), found("gone")), (None, None));
    }
}
