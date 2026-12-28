//! Covers and wide art for games without any, drawn from their icon, its colours and their title.
use crate::theme;
use bevy::{
    color::{ColorToPacked, Oklcha},
    prelude::Color,
};
use image::{
    GrayImage, Luma, Rgb, RgbImage, Rgba, RgbaImage,
    imageops::{self, FilterType},
};
use onlauncher_core::{Game, Source, library};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontWeight, Layout, LayoutContext, PositionedLayoutItem,
    StyleProperty, fontique::Blob,
};
use std::{
    borrow::Cow,
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source as Outline, StrikeWith, image::Content},
    zeno::Format,
};

/// Raise this when the drawing changes, so that everything is drawn again.
const STYLE: u32 = 1;
const COVER: (u32, u32) = (600, 900);
const WIDE: (u32, u32) = (1920, 1080);
const TILE: (u32, u32) = (240, 280);
/// Smaller icons would look rough, so only their outline is used.
const SHARP: u32 = 90;
/// Counts as visible, of 255.
const SOLID: u8 = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub cover: PathBuf,
    /// Without the title, for lists that show it next to the picture.
    pub tile: PathBuf,
    pub hero: PathBuf,
}

/// Fonts and layout, which take a while to set up.
struct Pen {
    fonts: FontContext,
    layout: LayoutContext<()>,
    scale: ScaleContext,
}

/// Draws the missing pictures and passes them to `send` with the id of the game, for as long as `wanted` is true.
/// Pictures that were drawn before are only looked up.
pub fn all(games: &[Game], wanted: &dyn Fn() -> bool, send: &dyn Fn(String, Drawn)) {
    let dir = onlauncher_core::data_dir().join("cache/drawn");
    let (mut pen, mut used) = (None, HashSet::new());
    // Steam has pictures of all its games, even if they take a moment to load.
    let bare =
        games.iter().filter(|game| game.source != Source::Steam && (game.cover.is_none() || game.hero.is_none()));
    for game in bare {
        if !wanted() {
            return;
        }
        let icon = library::icon(game);
        // If there is only a cover, the wide art uses its colours.
        let colours = game.cover.as_ref().filter(|_| icon.is_none()).and_then(|path| image::open(path).ok());
        let look = Look::of(&game.title, icon, colours.map(|cover| cover.thumbnail(64, 64).into_rgba8()));
        let name = format!("{:016x}", look.number());
        let [cover, tile, hero] = ["cover", "tile", "wide"].map(|kind| dir.join(format!("{name}-{kind}.png")));
        let drawn = Drawn { cover, tile, hero };
        // The wide one is saved last, so it shows that all are done.
        if !drawn.hero.is_file() {
            let pen = pen.get_or_insert_with(Pen::new);
            let saved = std::fs::create_dir_all(&dir).is_ok()
                && save(&look.cover(pen), &drawn.cover)
                && save(&look.tile(pen), &drawn.tile)
                && save(&look.wide(pen), &drawn.hero);
            if !saved {
                return;
            }
        }
        used.extend([drawn.cover.clone(), drawn.tile.clone(), drawn.hero.clone()]);
        send(game.id.clone(), drawn);
    }
    for path in dir.read_dir().into_iter().flatten().flatten().map(|file| file.path()) {
        if !used.contains(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// An incomplete picture must never have the final name.
fn save(picture: &RgbImage, path: &Path) -> bool {
    let half = path.with_extension("half");
    picture.save_with_format(&half, image::ImageFormat::Png).is_ok() && std::fs::rename(half, path).is_ok()
}

struct Look<'a> {
    title: &'a str,
    /// Without empty space around it.
    icon: Option<RgbaImage>,
    ground: Rgb<u8>,
    /// A little lighter, for the large shape.
    tone: Rgb<u8>,
}

impl<'a> Look<'a> {
    fn of(title: &'a str, icon: Option<RgbaImage>, colours: Option<RgbaImage>) -> Self {
        let icon = icon.and_then(|icon| trimmed(&icon));
        let (hue, strength) = match icon.as_ref().or(colours.as_ref()) {
            Some(picture) => main_hue(picture),
            None => (theme::hue(title), 1.0),
        };
        let mix = |light, strong: f32| {
            let [red, green, blue, _] = Color::oklch(light, strong * strength, hue).to_srgba().to_u8_array();
            Rgb([red, green, blue])
        };
        Self { title, icon, ground: mix(0.43, 0.095), tone: mix(0.50, 0.105) }
    }

    fn number(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        (STYLE, self.title, self.ground.0, self.icon.as_ref().map(|icon| icon.as_raw())).hash(&mut hasher);
        hasher.finish()
    }

    fn cover(&self, pen: &mut Pen) -> RgbImage {
        let mut picture = RgbImage::from_pixel(COVER.0, COVER.1, self.ground);
        if self.is_sharp() {
            self.put_shape(&mut picture, pen, 880, (90, 170));
            self.put_icon(&mut picture, 300.0, 320);
        } else {
            self.put_shape(&mut picture, pen, 560, (20, 70));
        }
        pen.sign(&mut picture, self.title);
        picture
    }

    fn tile(&self, pen: &mut Pen) -> RgbImage {
        let mut picture = RgbImage::from_pixel(TILE.0, TILE.1, self.ground);
        if self.is_sharp() {
            self.put_icon(&mut picture, 160.0, TILE.1 / 2);
        } else {
            self.put_shape(&mut picture, pen, 200, (20, 40));
        }
        picture
    }

    fn wide(&self, pen: &mut Pen) -> RgbImage {
        let mut picture = RgbImage::from_pixel(WIDE.0, WIDE.1, self.ground);
        // Wide screens cut off the top and the bottom.
        self.put_shape(&mut picture, pen, 760, (690, 160));
        picture
    }

    fn is_sharp(&self) -> bool {
        self.icon.as_ref().is_some_and(|icon| icon.width().max(icon.height()) >= SHARP)
    }

    /// The icon at this height, no larger than `most` and never much larger than it is.
    fn put_icon(&self, picture: &mut RgbImage, most: f32, middle: u32) {
        let Some(icon) = &self.icon else { return };
        let longest = icon.width().max(icon.height()) as f32;
        let grown = most.min(longest * 2.0) / longest;
        let size = |side: u32| (side as f32 * grown).round().max(1.0) as u32;
        let icon = imageops::resize(icon, size(icon.width()), size(icon.height()), FilterType::Lanczos3);
        let (x, y) = ((picture.width() - icon.width()) / 2, middle - icon.height() / 2);
        for (at_x, at_y, Rgba([red, green, blue, seen])) in icon.enumerate_pixels() {
            blend(picture, (x + at_x) as i32, (y + at_y) as i32, Rgb([*red, *green, *blue]), *seen);
        }
    }

    /// The outline of the icon, or the first letter of the title, in a square of this size.
    fn put_shape(&self, picture: &mut RgbImage, pen: &mut Pen, size: u32, corner: (u32, u32)) {
        let outline = self.icon.as_ref().and_then(outline).or_else(|| pen.letter(self.title, size));
        let Some(shape) = outline.and_then(|outline| enlarged(&outline, size)) else { return };
        for (x, y, Luma([seen])) in shape.enumerate_pixels() {
            blend(picture, (corner.0 + x) as i32, (corner.1 + y) as i32, self.tone, *seen);
        }
    }
}

fn blend(picture: &mut RgbImage, x: i32, y: i32, color: Rgb<u8>, seen: u8) {
    let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else { return };
    let Some(pixel) = picture.get_pixel_mut_checked(x, y).filter(|_| seen > 0) else { return };
    for (old, new) in pixel.0.iter_mut().zip(color.0) {
        *old = ((u32::from(*old) * u32::from(255 - seen) + u32::from(new) * u32::from(seen)) / 255) as u8;
    }
}

/// The visible part of a picture: left, top, width and height.
fn bounds(width: u32, height: u32, seen: impl Fn(u32, u32) -> bool) -> Option<[u32; 4]> {
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).filter(|(x, y)| seen(*x, *y));
    let edges = places.fold(None, |edges: Option<[u32; 4]>, (x, y)| {
        let [left, top, right, bottom] = edges.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    });
    edges.map(|[left, top, right, bottom]| [left, top, right - left + 1, bottom - top + 1])
}

fn trimmed(icon: &RgbaImage) -> Option<RgbaImage> {
    let [x, y, width, height] = bounds(icon.width(), icon.height(), |x, y| icon.get_pixel(x, y)[3] > 24)?;
    Some(imageops::crop_imm(icon, x, y, width, height).to_image())
}

/// The most common hue in a picture, and how much of it to use. A grey one gets a cool grey.
fn main_hue(picture: &RgbaImage) -> (f32, f32) {
    const PARTS: usize = 36;
    let small = imageops::thumbnail(picture, 48, 48);
    let (mut parts, mut count) = ([0.0_f32; PARTS], 0);
    for Rgba([red, green, blue, _]) in small.pixels().filter(|pixel| pixel[3] > 127) {
        let color = Oklcha::from(Color::srgb_u8(*red, *green, *blue));
        count += 1;
        if color.chroma > 0.04 {
            parts[(color.hue / 10.0) as usize % PARTS] += color.chroma;
        }
    }
    if parts.iter().sum::<f32>() <= count as f32 * 0.015 {
        return (275.0, 0.25);
    }
    let around = |at: usize| parts[at] + (parts[(at + 1) % PARTS] + parts[(at + PARTS - 1) % PARTS]) / 2.0;
    let best = (0..PARTS).max_by(|a, b| around(*a).total_cmp(&around(*b))).unwrap_or(0);
    (best as f32 * 10.0 + 5.0, 1.0)
}

/// The shape of an icon: its own outline, or what is drawn on it when it is a full square.
fn outline(icon: &RgbaImage) -> Option<GrayImage> {
    let (width, height) = icon.dimensions();
    let share =
        |shape: &GrayImage| shape.pixels().filter(|pixel| pixel[0] > 127).count() as f32 / (width * height) as f32;
    let whole = GrayImage::from_fn(width, height, |x, y| Luma([icon.get_pixel(x, y)[3]]));
    if share(&whole) < 0.74 {
        return Some(whole);
    }
    let (inside_x, inside_y) = (width / 16, height / 16);
    let sides = [
        (inside_x, height / 2),
        (width - 1 - inside_x, height / 2),
        (width / 2, inside_y),
        (width / 2, height - 1 - inside_y),
    ];
    let edge =
        [0, 1, 2].map(|part| sides.iter().map(|(x, y)| i32::from(icon.get_pixel(*x, *y)[part])).sum::<i32>() / 4);
    let drawn = GrayImage::from_fn(width, height, |x, y| {
        let pixel = icon.get_pixel(x, y);
        let differs: i32 = (0..3).map(|part| (i32::from(pixel[part]) - edge[part]).abs()).sum();
        Luma([if pixel[3] > 127 { (differs * 8 / 5).min(255) as u8 } else { 0 }])
    });
    Some(drawn).filter(|drawn| (0.04..0.8).contains(&share(drawn)))
}

/// A shape in the middle of a square, with clean edges whatever its size was.
fn enlarged(shape: &GrayImage, size: u32) -> Option<GrayImage> {
    let [x, y, width, height] = bounds(shape.width(), shape.height(), |x, y| shape.get_pixel(x, y)[0] > SOLID)?;
    let shape = imageops::crop_imm(shape, x, y, width, height).to_image();
    let soft = (size as f32 / 110.0).max(size as f32 / width.max(height) as f32 / 2.0);
    // Room for the soft edge on all sides.
    let room = (soft * 2.0).ceil() as u32;
    let grown = (size - 2 * room) as f32 / width.max(height) as f32;
    let side = |side: u32| ((side as f32 * grown).round() as u32).clamp(1, size - 2 * room);
    let shape = imageops::resize(&shape, side(width), side(height), FilterType::CatmullRom);
    let mut square = GrayImage::new(size, size);
    let (x, y) = ((size - shape.width()) / 2, (size - shape.height()) / 2);
    imageops::replace(&mut square, &shape, x.into(), y.into());
    let mut square = imageops::fast_blur(&square, soft);
    square.pixels_mut().for_each(|pixel| pixel[0] = ((i32::from(pixel[0]) - 128) * 8 + 128).clamp(0, 255) as u8);
    Some(square)
}

impl Pen {
    fn new() -> Self {
        let mut fonts = FontContext::new();
        for file in theme::HEAVY {
            fonts.collection.register_fonts(Blob::new(Arc::new(file)), None);
        }
        Self { fonts, layout: LayoutContext::new(), scale: ScaleContext::new() }
    }

    fn lay(&mut self, words: &str, size: f32, width: f32) -> Layout<()> {
        let mut builder = self.layout.ranged_builder(&mut self.fonts, words, 1.0, true);
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(theme::FONTS))));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(800.0)));
        builder.push_default(StyleProperty::FontSize(size));
        let mut layout = builder.build(words);
        layout.break_all_lines(Some(width));
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    }

    /// Calls `put` for every pixel of the text, with its colour where the letters have one.
    fn write(&mut self, layout: &Layout<()>, mut put: impl FnMut(i32, i32, Option<Rgb<u8>>, u8)) {
        let sources = [Outline::ColorOutline(0), Outline::ColorBitmap(StrikeWith::BestFit), Outline::Outline];
        for item in layout.lines().flat_map(|line| line.items()) {
            let PositionedLayoutItem::GlyphRun(glyphs) = item else { continue };
            let run = glyphs.run();
            let Some(font) = FontRef::from_index(run.font().data.as_ref(), run.font().index as usize) else { continue };
            let mut scaler =
                self.scale.builder(font).size(run.font_size()).normalized_coords(run.normalized_coords()).build();
            for glyph in glyphs.positioned_glyphs() {
                let image = Render::new(&sources).format(Format::Alpha).render(&mut scaler, glyph.id as u16);
                let Some(image) = image.filter(|image| image.placement.width > 0) else { continue };
                let (left, top) =
                    (glyph.x.round() as i32 + image.placement.left, glyph.y.round() as i32 - image.placement.top);
                let place = |at: usize| {
                    let at = at as u32;
                    (left + (at % image.placement.width) as i32, top + (at / image.placement.width) as i32)
                };
                if image.content == Content::Mask {
                    for (at, seen) in image.data.iter().enumerate() {
                        put(place(at).0, place(at).1, None, *seen);
                    }
                } else {
                    for (at, pixel) in image.data.as_chunks::<4>().0.iter().enumerate() {
                        put(place(at).0, place(at).1, Some(Rgb([pixel[0], pixel[1], pixel[2]])), pixel[3]);
                    }
                }
            }
        }
    }

    /// The first letter of a title, large.
    fn letter(&mut self, title: &str, size: u32) -> Option<GrayImage> {
        let first = title.chars().find(|letter| letter.is_alphanumeric())?.to_uppercase().to_string();
        let layout = self.lay(&first, size as f32, f32::INFINITY);
        let mut picture = GrayImage::new(size * 2, size * 2);
        self.write(&layout, |x, y, _, seen| {
            let (Ok(x), Ok(y)) = (u32::try_from(x + size as i32 / 4), u32::try_from(y + size as i32 / 4)) else {
                return;
            };
            if let Some(pixel) = picture.get_pixel_mut_checked(x, y) {
                pixel[0] = pixel[0].max(seen);
            }
        });
        Some(picture)
    }

    /// Writes the title at the bottom of a cover, as large as it can be.
    fn sign(&mut self, picture: &mut RgbImage, title: &str) {
        const SIDE: f32 = 50.0;
        const BOTTOM: f32 = 846.0;
        const MOST_LINES: usize = 4;
        const SMALLEST: f32 = 32.0;
        let width = picture.width() as f32 - 2.0 * SIDE;
        // Very long titles are cut, as they would be unreadable on a cover.
        let title: String = title.chars().take(90).collect();
        let mut size = 76.0;
        let layout = loop {
            let layout = self.lay(&title, size, width);
            if size <= SMALLEST || layout.width() <= width && layout.len() <= MOST_LINES {
                break layout;
            }
            size -= 4.0;
        };
        let (left, top) = (SIDE as i32, (BOTTOM - layout.height()) as i32);
        self.write(&layout, |x, y, color, seen| {
            blend(picture, left + x, top + y, color.unwrap_or(Rgb([255; 3])), seen);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(title: &str, icon: Option<RgbaImage>) -> Look<'_> {
        Look::of(title, icon, None)
    }

    #[test]
    fn every_title_and_icon_can_be_drawn() {
        let mut pen = Pen::new();
        let red = |width, height| RgbaImage::from_pixel(width, height, Rgba([200, 30, 30, 255]));
        let icons = [None, Some(red(1, 1)), Some(red(2048, 3)), Some(red(3, 900)), Some(RgbaImage::new(64, 64))];
        for title in ["", "!?", "Cake", "Ένα παιχνίδι", "ケーキ 🎂", &"Endless ".repeat(40), &"W".repeat(200)]
        {
            for icon in &icons {
                let look = look(title, icon.clone());
                assert_eq!(look.cover(&mut pen).dimensions(), COVER);
                assert_eq!(look.tile(&mut pen).dimensions(), TILE);
                assert_eq!(look.wide(&mut pen).dimensions(), WIDE);
            }
        }
    }

    #[test]
    fn the_picture_follows_the_icon() {
        let mut icon = RgbaImage::new(128, 128);
        imageops::replace(&mut icon, &RgbaImage::from_pixel(64, 64, Rgba([20, 60, 220, 255])), 32, 32);
        let blue = look("Cake", Some(icon));
        assert!(blue.ground[2] > blue.ground[0] && blue.icon.as_ref().is_some_and(|icon| icon.width() == 64));
        assert_ne!(blue.number(), look("Cake", None).number());
        assert_eq!(look("Cake", None).number(), look("Cake", None).number());
        // The shape on a tile stands out, not the tile.
        let mut tile = RgbaImage::from_pixel(100, 100, Rgba([20, 60, 220, 255]));
        imageops::replace(&mut tile, &RgbaImage::from_pixel(40, 40, Rgba([255; 4])), 30, 30);
        let shape = outline(&tile).unwrap();
        assert_eq!((shape.get_pixel(5, 50)[0], shape.get_pixel(50, 50)[0]), (0, 255));
    }
}
