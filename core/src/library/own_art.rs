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
    set_in(&dir(), game, slot, picture, config)
}

fn set_in(dir: &Path, game: &str, slot: Slot, picture: Option<&Path>, config: &mut Config) -> Result<(), String> {
    let copy = picture.map(|picture| copy(dir, picture)).transpose()?;
    let art = &mut config.library.art;
    let own = art.entry(game.to_owned()).or_default();
    let before = std::mem::replace(slot.of(own), copy);
    if *own == OwnArt::default() {
        art.remove(game);
    }
    // Only a copy made here is ever removed, and only once no game uses it.
    let used =
        |path: &PathBuf| art.values().any(|art| [&art.cover, &art.hero, &art.logo].contains(&&Some(path.clone())));
    if let Some(old) = before.filter(|old| old.parent() == Some(dir) && !used(old)) {
        let _ = fs::remove_file(old);
    }
    Ok(())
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
        let mut set =
            |game: &str, slot, picture| set_in(&art, game, slot, picture, &mut config).map(|()| config.clone());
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
    fn finds_pictures_in_the_folder() {
        let dir = TempDir::new("near-art");
        dir.file("poster.JPG", &[0; 30 << 10]);
        dir.file("icon.png", &[0; 10]);
        dir.file("data.bin", &[0; 30 << 10]);
        let game = Game { source: Source::Epic, install_dir: Some(dir.0.clone()), ..game("a") };
        assert_eq!(nearby(&game), [dir.0.join("poster.JPG")]);
    }
}
