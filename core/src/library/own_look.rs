//! What a program says about itself: its name, its icon, and pictures beside it.
use super::appimage::AppImage;
use super::exe::Exe;
use super::local::desktop_value;
use crate::emulators::host::extension;
use crate::files;
use crate::meta::match_key;
use crate::model::*;
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::Cursor;
use std::path::{Path, PathBuf};

const LARGEST: u64 = 8 << 20;
/// Wide enough for every icon. A made-up size can't take more memory than this.
const WIDEST: u32 = 2048;
const PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// The name a program gives itself, unless it is that of the tool it was made with.
pub(super) fn name(path: &Path) -> Option<String> {
    const NOTHING: &[&str] = &[
        "app",
        "application",
        "client",
        "electron",
        "game",
        "godot",
        "installer",
        "java",
        "launcher",
        "love",
        "productname",
        "python",
        "setup",
        "shipping",
        "unity",
    ];
    const TOOLS: &[&str] = &[
        "adobeflash",
        "bootstrappackaged",
        "createdwith",
        "gamemaker",
        "godotengine",
        "microsoft",
        "nwjs",
        "rpgmaker",
        "todo",
        "unityplayer",
        "unrealengine",
    ];
    let fits = |name: &String| {
        let key = match_key(name);
        key.chars().any(char::is_alphabetic)
            && name.chars().count() <= 80
            && !NOTHING.contains(&&*key)
            && !TOOLS.iter().any(|tool| key.starts_with(tool))
    };
    match extension(path).as_str() {
        "exe" => {
            let mut exe = Exe::open(path)?;
            exe.text("ProductName").filter(fits).or_else(|| exe.text("FileDescription").filter(fits))
        }
        "appimage" => desktop_value(&entry(&mut AppImage::open(path)?)?, "Name").filter(fits),
        _ => None,
    }
}

/// The maker of a program, as written in the program. None for what some tools write there.
pub(crate) fn maker(game: &Game) -> Option<String> {
    const TOOLS: &[&str] = &[
        "companyname",
        "defaultcompany",
        "electron",
        "epicgames",
        "github",
        "godot",
        "mycompany",
        "nwjs",
        "todo",
        "unity",
        "yourcompany",
        "yoyogames",
    ];
    let LaunchTarget::Exe { path, .. } = &game.launch else { return None };
    Exe::open(path).filter(|_| extension(path) == "exe")?.text("CompanyName").filter(|maker| {
        let maker = match_key(maker);
        !maker.is_empty() && !TOOLS.iter().any(|tool| maker.starts_with(tool))
    })
}

/// A shortcut or AppImage that says it is no game.
pub(crate) fn is_tool(game: &Game) -> bool {
    let Some(path) = game.id.strip_prefix("local:").map(Path::new) else { return false };
    let text = match extension(path).as_str() {
        "desktop" => files::read(path, 1 << 20).ok().and_then(|text| String::from_utf8(text).ok()),
        "appimage" => AppImage::open(path).and_then(|mut image| entry(&mut image)),
        _ => None,
    };
    let kinds = text.and_then(|text| desktop_value(&text, "Categories")).unwrap_or_default();
    !kinds.trim().is_empty() && !kinds.split(';').any(|kind| kind.trim() == "Game")
}

/// The number of the Steam version, from a file beside the game.
pub(crate) fn steam_number(game: &Game) -> Option<u32> {
    let text = files::read(&game.install_dir.as_ref()?.join("steam_appid.txt"), 64).ok()?;
    std::str::from_utf8(&text).ok()?.trim().parse().ok()
}

/// The `.desktop` file at the top of an AppImage.
fn entry(image: &mut AppImage) -> Option<String> {
    let name = image.names().into_iter().find(|name| name.ends_with(".desktop"))?;
    String::from_utf8(image.read(&name)?).ok()
}

pub fn icon(game: &Game) -> Option<RgbaImage> {
    let LaunchTarget::Exe { .. } = &game.launch else { return None };
    let path = match game.id.split_once(':')? {
        ("local", path) => PathBuf::from(path),
        ("app", name) => shares().iter().map(|share| share.join(name.to_owned() + ".desktop")).find(|p| p.is_file())?,
        _ => return None,
    };
    let path = path.as_path();
    let own = match extension(path).as_str() {
        "exe" => Exe::open(path).and_then(|mut exe| decode(&exe.icon()?)),
        "appimage" => AppImage::open(path).and_then(|mut image| packed(&mut image)),
        "desktop" => {
            let text = files::read(path, 1 << 20).ok()?;
            themed(&desktop_value(&String::from_utf8_lossy(&text), "Icon")?).and_then(open)
        }
        _ => None,
    };
    // A shortcut lies among those of other programs.
    let near = if extension(path) == "desktop" { vec![] } else { near(path) };
    own.into_iter().chain(near.into_iter().filter_map(open)).max_by_key(RgbaImage::width)
}

fn open(path: PathBuf) -> Option<RgbaImage> {
    decode(&files::read(&path, LARGEST).ok()?)
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(WIDEST), Some(WIDEST));
    reader.limits(limits);
    // The icon of a Windows program has no transparent corners that could be told apart reliably.
    if bytes.starts_with(&[0, 0, 1, 0]) {
        reader.set_format(ImageFormat::Ico);
    }
    Some(reader.decode().ok()?.into_rgba8())
}

/// Where games made with common tools keep their icon.
fn near(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else { return vec![] };
    let mut found: Vec<PathBuf> = ["png", "ico"].iter().map(|ending| path.with_extension(ending)).collect();
    // Only a folder of its own belongs to the game.
    if super::local::is_shared(dir) {
        return found;
    }
    found.extend(["icon.png", "icon.ico", "support/icon.png"].map(|name| dir.join(name)));
    let data = format!("{}_Data", stem.to_string_lossy());
    let folders = dir.read_dir().into_iter().flatten().flatten().take(200).map(|entry| entry.path());
    let data = folders.filter(|folder| {
        folder.file_name().is_some_and(|name| name == &*data || name.to_string_lossy().ends_with("_Data"))
    });
    found.extend(data.map(|folder| folder.join("Resources/UnityPlayer.png")));
    found
}

fn packed(image: &mut AppImage) -> Option<RgbaImage> {
    let name = entry(image).and_then(|text| desktop_value(&text, "Icon"));
    let mut places = vec![];
    if let Some(name) = name {
        places.extend([512, 256, 128].map(|size| format!("usr/share/icons/hicolor/{size}x{size}/apps/{name}.png")));
        places.push(format!("{name}.png"));
    }
    places.push(".DirIcon".to_owned());
    places.iter().filter_map(|place| decode(&image.read(place)?)).max_by_key(RgbaImage::width)
}

/// The picture that `Icon=` of a shortcut names.
fn themed(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(|path| path.is_absolute());
    }
    let name = name.strip_suffix(".png").unwrap_or(name);
    let shares: Vec<PathBuf> = shares().iter().filter_map(|share| Some(share.parent()?.to_owned())).collect();
    let sizes = [512, 256, 192, 128, 96, 64, 48, 32];
    let places = sizes.iter().flat_map(|size| {
        shares.iter().map(move |share| share.join(format!("icons/hicolor/{size}x{size}/apps/{name}.png")))
    });
    places.chain(shares.iter().map(|share| share.join(format!("pixmaps/{name}.png")))).find(|path| path.is_file())
}

/// The folders with the `.desktop` files of installed programs.
#[cfg(target_os = "linux")]
use super::stores::desktop::folders as shares;
#[cfg(not(target_os = "linux"))]
fn shares() -> Vec<PathBuf> {
    vec![]
}

/// Pictures beside a game: `Cake.png` or `cover.png`, `hero.png` and `logo.png`.
pub(super) fn beside(path: &Path) -> OwnArt {
    let Some(dir) = path.parent() else { return OwnArt::default() };
    let named = |name: &str| PICTURES.iter().map(|ending| dir.join(format!("{name}.{ending}"))).find(|p| p.is_file());
    let shape = |path: &PathBuf| {
        let size = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
        Some((size.0, size.0 as f32 / size.1.max(1) as f32))
    };
    // The same names are used for square icons, and for all sorts of things in the folders of games.
    let cover = |path: &PathBuf| shape(path).is_some_and(|(width, shape)| width >= 200 && (0.5..0.9).contains(&shape));
    let hero = |path: &PathBuf| shape(path).is_some_and(|(width, shape)| width >= 900 && shape > 1.5);
    let logo = |path: &PathBuf| shape(path).is_some_and(|(width, shape)| width >= 300 && shape > 1.2);
    let own = PICTURES.iter().map(|ending| path.with_extension(ending)).find(|p| p.is_file());
    if super::local::is_shared(dir) {
        return OwnArt { cover: own.filter(cover), ..OwnArt::default() };
    }
    OwnArt {
        cover: own.filter(cover).or_else(|| named("cover").filter(cover)),
        hero: named("hero").filter(hero),
        logo: named("logo").filter(logo),
    }
}

/// A made-up program of this company.
#[cfg(test)]
pub(crate) fn made_with(dir: &crate::testing::TempDir, company: &str) -> Game {
    use super::exe::tests::{program, texts};
    let path = dir.file("cake.exe", program(&[(16, 1, texts(&[("CompanyName", company)]))]));
    Game::new(format!("local:{}", path.display()), "Cake", Source::Local, LaunchTarget::Exe { path, args: vec![] })
}

#[cfg(test)]
mod tests {
    use super::super::exe::tests::{program, texts};
    use super::*;
    use crate::testing::TempDir;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut file = Cursor::new(vec![]);
        RgbaImage::new(width, height).write_to(&mut file, ImageFormat::Png).unwrap();
        file.into_inner()
    }

    #[test]
    fn programs_say_what_they_are_called() {
        let dir = TempDir::new("own-name");
        let named = |product, about| {
            let texts = texts(&[("ProductName", product), ("FileDescription", about)]);
            name(&dir.file("x.exe", program(&[(16, 1, texts)])))
        };
        assert_eq!(named("Hollow Cake", "Game").as_deref(), Some("Hollow Cake"));
        assert_eq!(named("Unreal Engine", "Community Cakes").as_deref(), Some("Community Cakes"));
        assert_eq!(named("TODO: <Product name>", "Setup"), None);
        assert_eq!(name(&dir.file("y.exe", b"MZ")), None);
    }

    #[test]
    fn programs_say_who_made_them_and_what_they_are() {
        let dir = TempDir::new("own-maker");
        let game = |path: PathBuf| {
            let id = format!("local:{}", path.display());
            Game::new(id, "Cake", Source::Local, LaunchTarget::Exe { path, args: vec![] })
        };
        let made = |company| maker(&made_with(&dir, company));
        assert_eq!(made("Quail Works").as_deref(), Some("Quail Works"));
        assert_eq!((made("DefaultCompany"), made("Unity Technologies"), made(" ")), (None, None, None));
        let shortcut = |kinds: &str| is_tool(&game(dir.file("x.desktop", format!("[Desktop Entry]\n{kinds}"))));
        assert!(shortcut("Categories=Graphics;3DGraphics;"));
        assert!(!shortcut("Categories=Game;Graphics;") && !shortcut("Name=Cake") && !is_tool(&game("/x.sh".into())));
    }

    #[test]
    fn only_real_covers_beside_a_game_count() {
        let dir = TempDir::new("beside");
        let game = dir.file("cake/cake.exe", b"");
        dir.file("cake/cake.png", picture(256, 256));
        dir.file("cake/hero.png", picture(300, 100));
        assert_eq!(beside(&game), OwnArt::default());
        let cover = dir.file("cake/cover.png", picture(300, 450));
        let logo = dir.file("cake/logo.png", picture(640, 200));
        assert_eq!(beside(&game), OwnArt { cover: Some(cover), hero: None, logo: Some(logo) });
        // Among the downloads they may belong to anything.
        let game = dir.file("Downloads/cake.exe", b"");
        dir.file("Downloads/cover.png", picture(300, 450));
        assert_eq!(beside(&game), OwnArt::default());
        let own = dir.file("Downloads/cake.png", picture(300, 450));
        assert_eq!(beside(&game).cover, Some(own));
    }

    #[test]
    fn the_largest_icon_is_taken() {
        let dir = TempDir::new("own-icon");
        let path = dir.file("cake/start.sh", b"");
        dir.file("cake/icon.png", picture(48, 48));
        dir.file("cake/Cake_Data/Resources/UnityPlayer.png", picture(128, 128));
        dir.file("cake/start.png", b"\x89PNG\r\n\x1a\nbroken");
        let id = format!("local:{}", path.display());
        let game = Game::new(id, "Cake", Source::Local, LaunchTarget::Exe { path, args: vec![] });
        assert_eq!(icon(&game).map(|icon| icon.width()), Some(128));
    }
}
