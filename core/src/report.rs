//! A file that says what went wrong, for the user to send if they want to. Nothing leaves the PC by itself.
use crate::data_dir;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const KEPT: usize = 5;
const LONGEST: usize = 64 * 1024;

pub fn folder() -> PathBuf {
    data_dir().join("reports")
}

/// Writes a report and removes the oldest ones.
pub fn write(what: &str) -> std::io::Result<PathBuf> {
    let home = data_dir().parent().map(PathBuf::from).unwrap_or_default();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let text = format!("onlauncher {} on {system}\n\n{}\n", env!("CARGO_PKG_VERSION"), private(what, &home));
    write_in(&folder(), now, &text)
}

fn write_in(folder: &Path, now: u128, text: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(format!("{now:015}.txt"));
    fs::write(&path, text)?;
    let ours = |path: &PathBuf| {
        let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
        path.extension().is_some_and(|end| end == "txt") && name.len() == 15 && name.bytes().all(|b| b.is_ascii_digit())
    };
    let mut reports: Vec<_> = fs::read_dir(folder)?.flatten().map(|entry| entry.path()).filter(ours).collect();
    reports.sort();
    let extra = reports.len().saturating_sub(KEPT);
    reports.into_iter().take(extra).for_each(|old| _ = fs::remove_file(old));
    Ok(path)
}

/// Leaves out the name of the user, which is part of every path at home.
fn private(text: &str, home: &Path) -> String {
    let mut text: String = text.chars().take(LONGEST).collect();
    let home = home.to_string_lossy();
    // An empty or tiny one would replace half of the text.
    if home.len() > 3 {
        text = text.replace(&*home, "~");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;

    #[test]
    fn keeps_the_newest_and_leaves_other_files_alone() {
        let dir = TempDir::new("reports");
        let mine = dir.file("notes.txt", b"mine");
        let paths: Vec<_> = (0..8).map(|at| write_in(&dir.0, 1000 + at, "text").unwrap()).collect();
        assert!(mine.exists() && !paths[2].exists() && paths[3].exists());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), KEPT + 1);
    }

    #[test]
    fn has_no_names_in_it() {
        let text = private("at /home/someone/games/a.rs", Path::new("/home/someone"));
        assert_eq!(text, "at ~/games/a.rs");
        assert_eq!(private("a/b", Path::new("/")), "a/b");
    }
}
