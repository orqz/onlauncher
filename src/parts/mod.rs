//! The parts that every screen is made of, each defined once.
//!
//! A part never sets its own `UiTransform` or colour. It has a `Pose` and a `Paint`, and `paint.rs` combines those with
//! the fades and movements of its parents.
pub mod board;
mod cut;
mod exit;
mod fit;
mod flow;
mod icons;
mod paint;
mod picture;
mod plate;
mod pop;
pub mod prompt;
mod stars;

pub use cut::Cut;
pub use exit::Exit;
pub use fit::{fit, heading, wrapped};
pub use flow::{Count, Flow, Press, Word};
pub use icons::{Drawn, Icon, icon};
pub use paint::{Contrast, Fade, Line, Paint, Pose, Shade};
pub use picture::{Fit, Picture, crop, picture};
pub use plate::{Covered, plate};
pub use pop::Pop;
pub use stars::{Stars, stars, stars_to_pick, step as step_stars, width as stars_width};

use crate::{
    input::Click,
    state::Action,
    theme::{self, text},
};
use bevy::{prelude::*, text::LineHeight};
use std::path::PathBuf;

/// Animates the parts. Screens set their goals in `views::Draw`, which runs before this.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Animate;

pub fn plugin(app: &mut bevy::app::App) {
    app.configure_sets(Update, Animate.after(crate::views::Draw)).add_plugins((
        board::plugin,
        cut::plugin,
        exit::plugin,
        flow::plugin,
        icons::plugin,
        paint::plugin,
        picture::plugin,
        plate::plugin,
        pop::plugin,
        stars::plugin,
    ));
}

/// Text that fades with its parents.
pub fn label(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    (text(value, size, weight, Color::NONE), TextLayout::no_wrap(), LineHeight::RelativeToFont(1.2), Paint(color))
}

/// An absolutely placed node.
pub fn at(left: f32, top: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(left),
        top: px(top),
        width: px(width),
        height: px(height),
        ..default()
    }
}

/// Centres the content of a node.
pub fn centered(node: Node) -> Node {
    Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..node }
}

/// A node in a row or a column that keeps its size.
pub fn sized(width: f32, height: f32) -> Node {
    Node { width: px(width), height: px(height), flex_shrink: 0.0, ..default() }
}

/// A node that covers its parent.
pub fn filling() -> Node {
    Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() }
}

/// A filled shape with fully round ends.
pub fn pill(node: Node, color: Color) -> impl Bundle {
    (Node { border_radius: BorderRadius::MAX, ..node }, BackgroundColor(Color::NONE), Paint(color), Pose::default())
}

/// For parts on top of the art: dark, with an edge that separates it from dark art. An outline takes no space.
pub fn panel(node: Node) -> impl Bundle {
    (
        node,
        BackgroundColor(Color::NONE),
        Paint(theme::PILL),
        Outline { width: px(1.5), offset: px(-1.5), color: Color::NONE },
        Line(theme::PILL_EDGE),
        Pose::default(),
    )
}

/// The same with fully round ends.
pub fn dark_pill(node: Node) -> impl Bundle {
    panel(Node { border_radius: BorderRadius::MAX, ..node })
}

/// The round cross in the top right corner, which goes back.
pub fn close_button(right: f32, top: f32, size: f32) -> impl Bundle {
    let node = Node {
        position_type: PositionType::Absolute,
        right: px(right),
        top: px(top),
        width: px(size),
        height: px(size),
        ..centered(default())
    };
    let look = dark_pill(node);
    (look, Press::default(), Click(Action::Back), children![icon(Icon::Close, 34.0, theme::WHITE)])
}

/// Small outlined text, such as "Backlog".
pub fn tag(words: impl Into<String>, size: f32, color: Color, outline: Color) -> impl Bundle {
    let side = (size * 0.8).round();
    (
        Node {
            border: px(2).all(),
            border_radius: BorderRadius::MAX,
            padding: UiRect::axes(px(side), px((size * 0.2).round())),
            flex_shrink: 0.0,
            align_self: AlignSelf::FlexStart,
            ..default()
        },
        BorderColor::all(Color::NONE),
        Line(outline),
        Pickable::IGNORE,
        children![label(words, size, if color == theme::DARK { 700 } else { 600 }, color)],
    )
}

/// Marks the focus, see `Kit::ring`. Transparent at first.
pub fn focus_ring() -> Outline {
    Outline { width: px(3), offset: px(5), color: Color::NONE }
}

/// The one white button of a screen: a dark circle with an icon, and a label.
pub fn main_button(words: &str, picture: Icon) -> impl Bundle {
    let node = Node {
        height: px(86),
        padding: UiRect { left: px(21), right: px(44), ..default() },
        column_gap: px(18),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    };
    let circle = Node { width: px(44), height: px(44), ..centered(default()) };
    (
        pill(node, theme::WHITE),
        focus_ring(),
        Press::default(),
        children![
            (pill(circle, theme::DARK), Pickable::IGNORE, children![icon(picture, 30.0, theme::WHITE)]),
            label(words, 30.0, 800, theme::DARK),
        ],
    )
}

/// Marks the label and icon of a second button, so that `light_up` can find them.
#[derive(Component)]
pub struct Inside;

/// An icon and a label without a background. It turns white while it is in focus; call `light_up` for that.
pub fn second_button(words: &str, picture: Icon) -> impl Bundle {
    let node = Node {
        height: px(66),
        padding: UiRect::axes(px(26), px(0)),
        column_gap: px(14),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    };
    (
        pill(node, theme::WHITE.with_alpha(0.0)),
        Press::default(),
        children![(icon(picture, 32.0, theme::WHITE), Inside), Word::new(words, 26.0, 600),],
    )
}

/// An outlined label, such as "All games". `light_up` fills it.
pub fn outlined_button(words: &str, node: Node) -> impl Bundle {
    let room = if let Val::Px(width) = node.width { width - 40.0 } else { f32::INFINITY };
    (
        pill(Node { border: px(2).all(), ..centered(node) }, theme::WHITE.with_alpha(0.0)),
        BorderColor::all(Color::NONE),
        Line(theme::OUTLINE),
        Press::default(),
        children![(label(words, 23.0, 600, theme::WHITE), theme::Within(room), Inside)],
    )
}

/// Fills a second or outlined button. `light` goes from 0 to 1.
pub fn light_up(button: Entity, light: f32, paints: &mut Query<&mut Paint>, children: &Query<&Children>) {
    if let Ok(mut fill) = paints.get_mut(button) {
        fill.set_if_neq(Paint(theme::WHITE.with_alpha(light)));
    }
    for child in children.iter_descendants(button) {
        if let Ok(mut inside) = paints.get_mut(child) {
            inside.set_if_neq(Paint(theme::WHITE.mix(&theme::DARK, light)));
        }
    }
}

/// A person's picture, or the first letter of their name on `color`. The dot shows whether they are online.
pub fn avatar(name: &str, path: Option<PathBuf>, color: Color, dot: Option<Color>) -> impl Bundle {
    let letter = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let node = Node { width: px(58), height: px(58), flex_shrink: 0.0, ..centered(default()) };
    // The colour is not the only sign: away has a hole in the dot, and busy a line through it.
    let hole = match dot {
        Some(color) if color == theme::AWAY => at(3.5, 3.5, 6.0, 6.0),
        Some(color) if color == theme::BUSY => at(2.0, 5.0, 9.0, 3.0),
        _ => Node { display: Display::None, ..default() },
    };
    let spot = Node {
        position_type: PositionType::Absolute,
        right: px(-2),
        bottom: px(-2),
        width: px(21),
        height: px(21),
        border: px(4).all(),
        ..default()
    };
    (
        pill(node, color),
        Pickable::IGNORE,
        children![
            label(letter, 25.0, 700, theme::WHITE),
            picture(path, 128, Fit::Cover(1.0), Node { border_radius: BorderRadius::MAX, ..filling() }),
            (
                pill(spot, dot.unwrap_or(Color::NONE)),
                BorderColor::all(Color::NONE),
                Line(if dot.is_some() { theme::DARK } else { Color::NONE }),
                Pickable::IGNORE,
                children![(pill(hole, theme::DARK), Pickable::IGNORE)],
            ),
        ],
    )
}
