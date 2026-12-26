//! Colours, type and small building blocks. Sizes assume a 1080-unit tall screen.
use bevy::prelude::*;

pub const INK: Color = Color::srgb(0.055, 0.098, 0.118);
pub const PAPER: Color = Color::srgb(0.945, 0.953, 0.937);
pub const MUTED: Color = Color::srgb(0.675, 0.729, 0.733);
pub const LAMP: Color = Color::srgb(1.0, 0.816, 0.384);
pub const GOOD: Color = Color::srgb(0.525, 0.831, 0.592);
pub const BAD: Color = Color::srgb(0.965, 0.529, 0.455);
/// Left edge shared by every screen.
pub const EDGE: f32 = 110.0;

/// The system's own interface font, so nothing needs to be bundled.
const FONTS: &str = "'Segoe UI Variable Display', 'Segoe UI', 'SF Pro Display', \
    'Helvetica Neue', Inter, Cantarell, 'Noto Sans', 'DejaVu Sans', sans-serif";

pub fn text(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font: FontSource::families(FONTS),
            font_size: FontSize::Px(size),
            weight: FontWeight(weight),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// A steady colour for games without art, picked from the title.
pub fn tint(title: &str) -> Color {
    let hash = title.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    Color::oklch(0.46, 0.09, (hash % 360) as f32)
}

pub fn score_color(score: u32) -> Color {
    match score {
        75.. => GOOD,
        50..=74 => LAMP,
        _ => BAD,
    }
}

/// Frame-rate independent easing towards a target.
pub fn approach(value: f32, target: f32, speed: f32, dt: f32) -> f32 {
    if (value - target).abs() < 0.0005 { target } else { target + (value - target) * (-speed * dt).exp() }
}

/// Slides and fades a freshly spawned node into place.
#[derive(Component)]
pub struct Reveal {
    age: f32,
    from: Vec2,
    alpha: Option<f32>,
}

impl Reveal {
    pub fn new(order: usize, from: Vec2) -> Self {
        Self { age: -(order as f32) * 0.035, from, alpha: None }
    }
}

pub fn reveal(
    mut commands: Commands,
    time: Res<Time>,
    mut nodes: Query<(Entity, &mut Reveal, &mut UiTransform, Option<&mut TextColor>, Option<&mut ImageNode>)>,
) {
    for (entity, mut reveal, mut transform, color, image) in &mut nodes {
        reveal.age += time.delta_secs().min(0.05);
        let t = (reveal.age / 0.38).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(4);
        transform.translation = Val2::px(reveal.from.x * (1.0 - eased), reveal.from.y * (1.0 - eased));
        if let Some(mut color) = color {
            let full = *reveal.alpha.get_or_insert(color.0.alpha());
            color.0.set_alpha(full * eased);
        } else if let Some(mut image) = image {
            let full = *reveal.alpha.get_or_insert(image.color.alpha());
            image.color.set_alpha(full * eased);
        }
        if t >= 1.0 {
            commands.entity(entity).remove::<Reveal>();
        }
    }
}
