//! Pictures the user picked for a game. They are copied, so the original can be moved or deleted.
use crate::meta::{hash, image_extension, write_atomic};
use crate::model::*;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const LARGEST: u64 = 30 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Cover,
    /// The wide art in the background.
    Hero,
    Logo,
}

impl Slot {
    pub const ALL: [Slot; 3] = [Slot::Cover, Slot::Hero, Slot::Logo];

    pub fn label(self) -> &'static str {
        match self {
            Slot::Cover => "Cover",
            Slot::Hero => "Background",
            Slot::Logo => "Logo",
        }
    }

    fn of(self, art: &mut OwnArt) -> &mut Option<PathBuf> {
        match self {
            Slot::Cover => &mut art.cover,
            Slot::Hero => &mut art.hero,
            Slot::Logo => &mut art.logo,
        }
    }
}

fn dir() -> PathBuf {
    data_dir().join("art")
}

/// Uses this picture from now on, or the usual one again without `picture`. Blocking. The error is a sentence
/// that can be shown to the user.
pub fn set(game: &str, slot: Slot, picture: Option<&Path>, config: &mut Config) -> Result<(), String> {
    set_in(&dir(), game, slot, picture, config)?;
    // Without knowing what they name, everything stays.
    if let Some(texts) = super::keep::all_texts(&data_dir()) {
        tidy(&dir(), config, &texts);
    }
    Ok(())
}

fn set_in(dir: &Path, game: &str, slot: Slot, picture: Option<&Path>, config: &mut Config) -> Result<(), String> {
    let copy = picture.map(|picture| copy(dir, picture)).transpose()?;
    let art = &mut config.library.art;
    let own = art.entry(game.to_owned()).or_default();
    *slot.of(own) = copy;
    if *own == OwnArt::default() {
        art.remove(game);
    }
    Ok(())
}

/// Removes the copies made here that no game uses and that none of these files names, as those can all come back.
fn tidy(dir: &Path, config: &Config, files: &[Vec<u8>]) {
    let used = |path: &Path| {
        let art = config.library.art.values();
        art.flat_map(|art| [&art.cover, &art.hero, &art.logo]).flatten().any(|own| own == path)
    };
    let named = |name: &str| files.iter().any(|text| text.windows(name.len()).any(|part| part == name.as_bytes()));
    for path in dir.read_dir().into_iter().flatten().flatten().map(|file| file.path()) {
        let name = path.file_name().and_then(|name| name.to_str());
        if name.is_some_and(|name| is_copy(name) && !named(name)) && !used(&path) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Whether this is a name that `copy` gives.
fn is_copy(name: &str) -> bool {
    let Some((hash, rest)) = name.split_once('-') else {
        return false;
    };
    let length = rest.split_once('.').map_or("", |(length, _)| length);
    hash.len() == 16
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        && !length.is_empty()
        && length.bytes().all(|byte| byte.is_ascii_digit())
}

fn copy(dir: &Path, picture: &Path) -> Result<PathBuf, String> {
    let unreadable = |_| "That picture could not be opened.".to_owned();
    // Anything but a plain file could go on forever.
    if !picture.is_file() {
        return Err("That is not a picture.".into());
    }
    let mut bytes = vec![];
    fs::File::open(picture).and_then(|file| file.take(LARGEST + 1).read_to_end(&mut bytes)).map_err(unreadable)?;
    if bytes.len() as u64 > LARGEST {
        return Err("That picture is larger than 30 MB.".into());
    }
    let ending = image_extension(&bytes).ok_or("Only JPEG, PNG and WebP pictures can be used.")?;
    // Named by what is in it, so a new picture never shows up as an old one that is still in memory.
    let path = dir.join(format!("{:016x}-{}.{ending}", hash(&bytes), bytes.len()));
    write_atomic(&path, &bytes).map_err(|_| "The picture could not be saved.".to_owned())?;
    Ok(path)
}

/// Pictures that lie in the game's own folder or right next to its file, to offer when art is missing.
pub fn nearby(game: &Game) -> Vec<PathBuf> {
    const MOST: usize = 24;
    /// Smaller ones are icons.
    const SMALLEST: u64 = 20 << 10;
    let single = matches!(game.launch, LaunchTarget::Rom { .. });
    let Some(dir) = game.install_dir.as_deref().filter(|_| !single) else {
        return vec![];
    };
    let folders = [dir.to_owned(), dir.join("artwork"), dir.join("images"), dir.join("minecraft/screenshots")];
    let files = folders.iter().filter_map(|dir| dir.read_dir().ok()).flat_map(|files| files.flatten().take(2000));
    let mut found: Vec<_> = files
        .filter_map(|file| {
            let path = file.path();
            let ending = path.extension()?.to_str()?.to_lowercase();
            let about = file.metadata().ok().filter(|about| about.is_file())?;
            let fits =
                matches!(&*ending, "jpg" | "jpeg" | "png" | "webp") && (SMALLEST..LARGEST).contains(&about.len());
            fits.then(|| (about.modified().ok(), path))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().take(MOST).map(|(_, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;
    use crate::history::tests::game;

    #[test]
    fn copies_pictures_and_cleans_up() {
        let dir = TempDir::new("own-art");
        let art = dir.0.join("art");
        let mut config = Config::default();
        let png = dir.file("a.jpg", b"\x89PNG\r\n\x1a\nrest");
        let jpg = dir.file("b", b"\xff\xd8\xff rest");
        let gone = dir.0.join("gone");
        let drawing = dir.file("c.png", b"<svg>");
        let mut set = |game: &str, slot, picture| {
            set_in(&art, game, slot, picture, &mut config)?;
            tidy(&art, &config, &[]);
            Ok::<_, String>(config.clone())
        };
        let first = set("a", Slot::Cover, Some(&png)).unwrap().library.art["a"].cover.clone().unwrap();
        assert_eq!((first.extension().unwrap(), first.is_file()), ("png".as_ref(), true));
        set("b", Slot::Hero, Some(&png)).unwrap();
        let now = set("a", Slot::Cover, Some(&jpg)).unwrap();
        assert!(first.is_file(), "another game still uses it");
        assert!(now.library.art["a"].cover != Some(first.clone()));
        set("b", Slot::Hero, None).unwrap();
        assert!(!first.exists() && png.is_file());
        assert!(set("a", Slot::Cover, None).unwrap().library.art.is_empty());
        assert_eq!(art.read_dir().unwrap().count(), 0);
        assert!(set("a", Slot::Logo, Some(&drawing)).is_err());
        assert!(set("a", Slot::Logo, Some(&dir.0)).is_err());
        assert!(set("a", Slot::Logo, Some(&gone)).is_err());
        assert!(config.library.art.is_empty());
    }

    #[test]
    fn a_picture_stays_while_a_backup_names_it() {
        let png = TempDir::new("own-art-kept");
        let (png, jpg) = (png.file("a.png", b"\x89PNG\r\n\x1a\nkept"), png.file("b.jpg", b"\xff\xd8\xff kept"));
        let mut config = Config::default();
        set("a", Slot::Cover, Some(&png), &mut config).unwrap();
        let first = config.library.art["a"].cover.clone().unwrap();
        let backup = super::super::keep::back_up(&config, None).unwrap();
        set("a", Slot::Cover, Some(&jpg), &mut config).unwrap();
        assert!(first.is_file(), "the backup still names it");
        fs::remove_file(&backup).unwrap();
        // What a crash or damage can bring back counts as well.
        let last = data_dir().join("config.json.bak");
        fs::write(&last, serde_json::to_vec(&first).unwrap()).unwrap();
        set("b", Slot::Logo, Some(&jpg), &mut config).unwrap();
        assert!(first.is_file());
        fs::remove_file(last).unwrap();
        fs::write(dir().join("mine.png"), "x").unwrap();
        set("b", Slot::Logo, None, &mut config).unwrap();
        assert!(!first.exists() && dir().join("mine.png").exists());
        assert!(config.library.art["a"].cover.as_ref().unwrap().is_file());
    }

    #[test]
    fn finds_pictures_in_the_folder() {
        let dir = TempDir::new("near-art");
        dir.file("poster.JPG", &[0; 30 << 10]);
        dir.file("icon.png", &[0; 10]);
        dir.file("data.bin", &[0; 30 << 10]);
        let game = Game { source: Source::Epic, install_dir: Some(dir.0.clone()), ..game("a") };
        assert_eq!(nearby(&game), [dir.0.join("poster.JPG")]);
    }
}
