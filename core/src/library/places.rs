//! The user's folders for downloads and documents, and what in them can be offered. Nothing is searched deeper.
use super::own_art;
use crate::model::Game;
use std::path::{Path, PathBuf};

const MOST: usize = 24;

fn home() -> PathBuf {
    // Tests must not look at the files of whoever runs them.
    if cfg!(any(test, feature = "throwaway-home")) {
        return crate::model::data_dir().parent().map(Path::to_owned).unwrap_or_default();
    }
    std::env::home_dir().unwrap_or_default()
}

pub fn downloads() -> PathBuf {
    folder(&home(), "XDG_DOWNLOAD_DIR", "Downloads")
}

pub fn documents() -> PathBuf {
    folder(&home(), "XDG_DOCUMENTS_DIR", "Documents")
}

/// Linux desktops write down where these are, since their names depend on the language.
fn folder(home: &Path, key: &str, usual: &str) -> PathBuf {
    let named = || {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let text = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).ok()?;
        let line = text.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))?;
        let path = line.trim().trim_matches('"');
        let path = match path.strip_prefix("$HOME/") {
            Some(inside) => home.join(inside),
            None => PathBuf::from(path),
        };
        (path.is_absolute() && path.is_dir()).then_some(path)
    };
    named().unwrap_or_else(|| home.join(usual))
}

/// Files in a folder with one of these endings, newest first.
fn newest(dir: &Path, endings: &[&str]) -> Vec<PathBuf> {
    let mut found: Vec<_> = dir
        .read_dir()
        .into_iter()
        .flatten()
        .flatten()
        .take(5000)
        .filter_map(|file| {
            let path = file.path();
            let ending = path.extension()?.to_str()?.to_lowercase();
            let about = file.metadata().ok().filter(|about| about.is_file())?;
            endings.contains(&&*ending).then(|| (about.modified().ok(), path))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().take(MOST).map(|(_, path)| path).collect()
}

/// Lists that may hold ratings.
pub fn tables() -> Vec<PathBuf> {
    let mut found = newest(&downloads(), &["csv", "tsv"]);
    found.extend(newest(&documents(), &["csv", "tsv"]));
    found
}

/// Pictures to choose from for a game: downloaded ones first, then those next to it.
pub fn pictures(game: &Game) -> Vec<PathBuf> {
    let mut found = newest(&downloads(), &["jpg", "jpeg", "png", "webp"]);
    found.extend(own_art::nearby(game));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;
    use std::fs;

    #[test]
    fn finds_the_folder_in_any_language() {
        let home = TempDir::new("places");
        let ask = || folder(&home.0, "XDG_DOWNLOAD_DIR", "Downloads");
        assert_eq!(ask(), home.0.join("Downloads"));
        fs::create_dir_all(home.0.join(".config")).unwrap();
        fs::create_dir_all(home.0.join("Λήψεις")).unwrap();
        let list = "# made by a program\nXDG_DOWNLOAD_DIR=\"$HOME/Λήψεις\"\n";
        fs::write(home.0.join(".config/user-dirs.dirs"), list).unwrap();
        if cfg!(target_os = "linux") {
            assert_eq!(ask(), home.0.join("Λήψεις"));
        }
        // Whatever stands there has to be a folder.
        fs::write(home.0.join(".config/user-dirs.dirs"), "XDG_DOWNLOAD_DIR=\"nowhere\"").unwrap();
        assert_eq!(ask(), home.0.join("Downloads"));
    }

    #[test]
    fn offers_only_files_of_that_kind() {
        let dir = TempDir::new("places-files");
        for name in ["a.CSV", "b.txt", "c.tsv"] {
            fs::write(dir.0.join(name), "x").unwrap();
        }
        fs::create_dir(dir.0.join("d.csv")).unwrap();
        let mut names = newest(&dir.0, &["csv", "tsv"]);
        names.sort();
        assert_eq!(names, [dir.0.join("a.CSV"), dir.0.join("c.tsv")]);
        assert!(newest(&dir.0.join("missing"), &["csv"]).is_empty());
    }
}
