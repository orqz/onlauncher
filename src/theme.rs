//! Colours and fonts. Sizes assume a 1080-unit tall screen.
use crate::{
    parts::{Cut, wrapped},
    rest::Rest,
    words,
};
use bevy::{
    prelude::*,
    text::{ComputedTextBlock, Font, FontCx, LetterSpacing},
};
use parley::fontique::{Blob, GenericFamily, Script};
use std::{collections::HashMap, thread::JoinHandle};

/// Around the window.
pub const GROUND: Color = Color::srgb(0.039, 0.039, 0.047);
pub const DARK: Color = Color::srgb(0.047, 0.047, 0.059);
/// The dark pill. Colours are mixed in linear light, which looks more transparent than in design tools, so this is
/// nearly opaque.
pub const PILL: Color = Color::srgba(0.047, 0.047, 0.059, 0.985);
pub const PILL_EDGE: Color = Color::srgba(1.0, 1.0, 1.0, 0.006);
/// The selection, and the only accent.
pub const WHITE: Color = Color::WHITE;
pub const SOFT: Color = Color::srgba(1.0, 1.0, 1.0, 0.72);
pub const MUTED: Color = Color::srgb(0.663, 0.663, 0.690);
/// The same on white.
pub const QUIET_DARK: Color = Color::srgb(0.353, 0.353, 0.384);
/// Icons that are not selected.
pub const FAINT: Color = Color::srgb(0.553, 0.553, 0.580);
/// Outlines on art and glass, and on white.
pub const OUTLINE: Color = Color::srgba(1.0, 1.0, 1.0, 0.55);
pub const OUTLINE_SOFT: Color = Color::srgba(1.0, 1.0, 1.0, 0.24);
pub const OUTLINE_DARK: Color = Color::srgba(0.047, 0.047, 0.059, 0.42);
/// Behind the first letter of the user's name.
pub const FACE: Color = Color::srgb(0.169, 0.169, 0.200);
pub const ONLINE: Color = Color::srgb(0.263, 0.769, 0.420);
pub const AWAY: Color = Color::srgb(0.910, 0.698, 0.235);
pub const BUSY: Color = Color::srgb(0.941, 0.439, 0.361);
pub const BAD: Color = Color::srgb(0.965, 0.529, 0.455);
/// Money saved, and what is ready. The second one is for white backgrounds.
pub const GREEN: Color = Color::srgb(0.373, 0.843, 0.529);
pub const GREEN_DARK: Color = Color::srgb(0.06, 0.47, 0.22);
/// A cover without a picture.
pub const CARD: Color = Color::srgb(0.086, 0.086, 0.106);

/// Left edge of screens that fill the window.
pub const EDGE: f32 = 214.0;

/// Figtree first, then the bundled Greek letters, then the system's font for all others.
pub const FONTS: &str =
    "Figtree, 'onlauncher Greek', 'Segoe UI', 'SF Pro Display', 'Noto Sans', 'DejaVu Sans', sans-serif";

/// The files of the heaviest weight.
pub const HEAVY: [&[u8]; 2] =
    [include_bytes!("../assets/fonts/Figtree-ExtraBold.ttf"), include_bytes!("../assets/fonts/Greek-ExtraBold.ttf")];

/// Keeps the fonts loaded.
#[derive(Resource)]
struct Fonts {
    _files: [Handle<Font>; 8],
}

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<TextSize>()
        .add_systems(PostUpdate, ((enlarge, translate), tighten).chain().before(bevy::ui::UiSystems::Prepare));
    app.add_systems(PreStartup, load).add_systems(Update, warm_up).add_systems(Last, keep);
}

/// Bevy releases a system font as soon as no text uses it. The next title in that script would load it as a new font,
/// whose letters take new memory that is never freed.
fn keep(texts: Query<&ComputedTextBlock, Changed<ComputedTextBlock>>, mut kept: Local<HashMap<u64, Blob<u8>>>) {
    for line in texts.iter().flat_map(|text| text.buffer().lines()) {
        for run in line.runs() {
            let font = &run.font().data;
            kept.entry(font.id()).or_insert_with(|| font.clone());
        }
    }
}

/// Sizes and weights in use, the ones visible first at the front. Add new ones here.
const STYLES: [(f32, u16); 55] = [
    (30.0, 800),
    (34.0, 700),
    (32.0, 700),
    (28.0, 700),
    (28.0, 600),
    (27.0, 500),
    (26.0, 600),
    (25.0, 600),
    (25.0, 700),
    (24.0, 600),
    (23.0, 700),
    (23.0, 600),
    (23.0, 500),
    (21.0, 700),
    (21.0, 600),
    (21.0, 500),
    (20.0, 700),
    (20.0, 500),
    (19.0, 500),
    (18.0, 500),
    (17.0, 600),
    (17.0, 700),
    (27.0, 700),
    (24.0, 700),
    (22.0, 500),
    (40.0, 700),
    (56.0, 800),
    (52.0, 800),
    (31.0, 800),
    (66.0, 800),
    (84.0, 800),
    (62.0, 800),
    (50.0, 800),
    (48.0, 800),
    (30.0, 600),
    (30.0, 700),
    (40.0, 800),
    (32.0, 800),
    (26.0, 800),
    (20.0, 600),
    (22.0, 600),
    (22.0, 700),
    (27.0, 600),
    (34.0, 600),
    (26.0, 700),
    (19.0, 600),
    (36.0, 600),
    (76.0, 800),
    (40.0, 500),
    (25.0, 500),
    (200.0, 800),
    (44.0, 800),
    (150.0, 800),
    (32.0, 500),
    (36.0, 500),
];

/// Only numbers are ever this large.
const HUGE: f32 = 150.0;

const LETTERS: [&str; 2] = ["abcdefghijklmnopqrstuvwxyz0123456789.,:'", "ABCDEFGHIJKLMNOPQRSTUVWXYZ-%&+!?…()/€$"];

/// Drawing letters for the first time takes long enough to drop frames, so it is done while the app starts, a few in
/// each frame. They are drawn again when the size of the window changes.
fn warm_up(
    mut commands: Commands,
    scale: Res<UiScale>,
    mut done: Local<usize>,
    mut warmed: Local<f32>,
    mut last: Local<Option<Entity>>,
    mut search: Local<Option<JoinHandle<()>>>,
    mut emoji: Local<bool>,
    rest: Res<Rest>,
    fonts: Res<FontCx>,
) {
    if let Some(letters) = last.take() {
        commands.entity(letters).despawn();
    }
    if *warmed != scale.0 {
        (*done, *warmed) = (0, scale.0);
    }
    let hidden = (Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden);
    let sets = [LETTERS[0], LETTERS[1], words::letters()];
    let Some(&(size, weight)) = STYLES.get(*done / sets.len()) else {
        // The first emoji takes 10 ms, which goes unnoticed during a rest.
        let found = search.get_or_insert_with(|| find_other_scripts(&fonts)).is_finished();
        if found && rest.is_quiet() && !std::mem::replace(&mut *emoji, true) {
            *last = Some(commands.spawn((text("🙂", 25.0, 700, Color::NONE), hidden)).id());
        }
        return;
    };
    let letters = if size < HUGE { sets[*done % sets.len()] } else { "0123456789.€$" };
    let letters = text(letters, size, weight, Color::NONE);
    *last = Some(commands.spawn((letters, hidden)).id());
    *done += 1;
}

/// The first Japanese title or emoji would stop everything for a third of a second while the system looks for its font.
/// Copies of the collection share the results.
fn find_other_scripts(fonts: &FontCx) -> JoinHandle<()> {
    let mut fonts = fonts.collection.clone();
    std::thread::spawn(move || {
        let mut found: Vec<_> = fonts.generic_families(GenericFamily::Emoji).collect();
        for script in [b"Hani", b"Cyrl", b"Hira", b"Hang", b"Latn", b"Arab", b"Thai"] {
            found.extend(fonts.fallback_families(Script::from_bytes(*script)));
        }
        for family in found {
            fonts.family(family);
        }
    })
}

fn load(mut fonts: ResMut<Assets<Font>>, mut system: ResMut<FontCx>, mut commands: Commands) {
    // Shares the fonts that are found.
    system.source_cache.make_shared();
    let files: [&[u8]; 8] = [
        include_bytes!("../assets/fonts/Figtree-Medium.ttf"),
        include_bytes!("../assets/fonts/Figtree-SemiBold.ttf"),
        include_bytes!("../assets/fonts/Figtree-Bold.ttf"),
        HEAVY[0],
        include_bytes!("../assets/fonts/Greek-Medium.ttf"),
        include_bytes!("../assets/fonts/Greek-SemiBold.ttf"),
        include_bytes!("../assets/fonts/Greek-Bold.ttf"),
        HEAVY[1],
    ];
    commands.insert_resource(Fonts { _files: files.map(|file| fonts.add(Font::from_bytes(file.to_vec()))) });
}

/// Steps above the usual size of small text.
#[derive(Resource, Clone, Copy, Default, PartialEq, Debug)]
pub struct TextSize(pub u32);

/// The size of a text before that.
#[derive(Component, Clone, Copy)]
struct Usual(f32);

impl TextSize {
    /// Large text is easy to read already.
    pub fn of(self, usual: f32) -> f32 {
        let share = ((44.0 - usual) / 16.0).clamp(0.0, 1.0);
        usual * (1.0 + 0.09 * self.0.min(2) as f32 * share)
    }
}

fn enlarge(size: Res<TextSize>, mut texts: Query<(Ref<Usual>, &mut TextFont)>) {
    // Nothing to do as long as the setting was never changed.
    if size.0 == 0 && !size.is_changed() {
        return;
    }
    for (usual, mut font) in &mut texts {
        if size.is_changed() || usual.is_added() {
            font.font_size = FontSize::Px(size.of(usual.0));
        }
    }
}

/// The width that a short text has to stay in. It shrinks if needed, as in long languages.
#[derive(Component, Clone, Copy)]
pub struct Within(pub f32);

fn tighten(size: Res<TextSize>, mut texts: Query<(&Usual, &Within, Ref<Text>, &mut TextFont)>) {
    for (usual, within, text, mut font) in &mut texts {
        if size.is_changed() || text.is_changed() {
            let size = size.of(usual.0);
            let wide = wrapped(&text.0, size, f32::INFINITY).map_or(0.0, |(wide, _)| wide);
            font.font_size = FontSize::Px(size * (within.0 / wide.max(1.0)).min(1.0));
        }
    }
}

/// The English text, for when the user chooses another language.
#[derive(Component)]
pub struct English(pub String);

fn translate(app: Option<Res<crate::state::App>>, mut texts: Query<(&English, &mut Text, Option<&mut Cut>)>) {
    if !app.is_some_and(|app| app.is_changed() && words::speak(app.config.comfort.language)) {
        return;
    }
    // Texts that shorten themselves have a system of their own.
    for (english, mut text, cut) in texts.iter_mut().filter(|(english, ..)| !english.0.is_empty()) {
        text.0 = words::say(&english.0);
        if let Some(mut cut) = cut {
            *cut = Cut::new(english.0.as_str());
        }
    }
}

/// In the user's language. There are files for the weights 500, 600, 700 and 800.
pub fn text(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    let value = value.into();
    (
        Text::new(words::say(&value)),
        English(value),
        TextFont {
            font: FontSource::families(FONTS),
            font_size: FontSize::Px(size),
            weight: FontWeight(weight),
            ..default()
        },
        // Large text looks loose without this.
        LetterSpacing::Px(if size >= 40.0 || weight >= 800 { size * -0.03 } else { 0.0 }),
        TextColor(color),
        Usual(size),
        Pickable::IGNORE,
    )
}

/// A constant colour for games without art, derived from the title.
pub fn tint(title: &str) -> Color {
    Color::oklch(0.46, 0.09, hue(title))
}

/// A brighter one for people without a picture.
pub fn face(name: &str) -> Color {
    Color::oklch(0.64, 0.15, hue(name))
}

pub fn hue(name: &str) -> f32 {
    let hash = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    (hash % 360) as f32
}

/// Frame-rate independent easing towards a target, for light and colour. Things that move use `motion::Spring`.
pub fn approach(value: f32, target: f32, speed: f32, dt: f32) -> f32 {
    if (value - target).abs() < 0.0005 { target } else { target + (value - target) * (-speed * dt).exp() }
}
