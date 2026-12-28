//! The parts of the panel. Everything is invisible at first; `mod.rs` moves and shows it.
use super::places::{ART, CARD, CELL, FACE, HEAD, Heading, Kind, ROW, Spot, TROUBLE, WIDTH, WORDS};
use crate::{
    friends::{Friend, Group},
    parts::{
        self, Covered, Cut, Fade, Fit, Line, Paint, Pose, Press, at, centered, filling, label, picture, pill, plate,
        sized,
    },
    theme::{self, text},
    words::name,
};
use bevy::{prelude::*, text::LineHeight};

/// A card that is not selected. Colours are mixed in linear light, where a little white is already bright.
const CARD_FILL: Color = Color::srgba(1.0, 1.0, 1.0, 0.0115);
/// The background of the letter for somebody who is offline, and the letter.
pub const AWAY_FACE: Color = Color::srgb(0.149, 0.149, 0.173);

/// The panel and its layers, from back to front.
pub struct Parts {
    pub panel: Entity,
    /// Clips the content. The message about a problem is below it.
    pub body: Entity,
    pub back: Entity,
    pub light: Entity,
    pub plate: Entity,
    pub top: Entity,
    pub faces: Entity,
    /// The text of the closed panel.
    pub title: Entity,
    pub count: Entity,
    pub note: Entity,
    /// The text of the open one when nobody is online.
    pub nobody: Entity,
    pub trouble: Entity,
    pub sentence: Entity,
}

pub fn panel(commands: &mut Commands, screen: Entity, node: Node) -> Parts {
    let panel = commands.spawn((parts::panel(node), ZIndex(1), ChildOf(screen))).id();
    // Fixed at the right edge, so that nothing in it moves while the panel grows.
    let body = Node {
        right: px(0),
        left: Val::Auto,
        width: px(WIDTH),
        height: Val::Auto,
        bottom: px(0),
        overflow: Overflow::clip(),
        ..at(0.0, 0.0, 0.0, 0.0)
    };
    let body = commands.spawn((body, Pickable::IGNORE, ChildOf(panel))).id();
    let mut layer = || commands.spawn((filling(), Pickable::IGNORE, ChildOf(body))).id();
    let (back, light) = (layer(), layer());
    let white = commands.spawn((plate(at(0.0, 0.0, 60.0, 60.0), 30.0), Fade(0.0), ChildOf(body))).id();
    let mut layer = || commands.spawn((filling(), Pickable::IGNORE, ChildOf(body))).id();
    let (top, faces) = (layer(), layer());

    let closed = WIDTH - super::Side::Full.width() + 28.0;
    let place = |left: f32, top: f32| Node { width: Val::Auto, height: Val::Auto, ..at(left, top, 0.0, 0.0) };
    let title = commands
        .spawn((label("Friends", 23.0, 700, theme::WHITE), place(closed, 26.0), Fade(0.0), ChildOf(light)))
        .id();
    let node = Node { left: Val::Auto, right: px(28), ..place(0.0, 26.0) };
    let count = commands.spawn((label("", 23.0, 600, theme::MUTED), node, Fade(0.0), ChildOf(light))).id();
    // This one wraps, for a sentence about a problem.
    let words = (text("", 21.0, 600, Color::NONE), LineHeight::RelativeToFont(1.25), Paint(theme::MUTED), Fade(0.0));
    let node = Node { width: px(300), ..place(closed, HEAD) };
    let note = commands.spawn((words, node, ChildOf(light))).id();
    let node = place(WORDS, 28.0);
    let nobody =
        commands.spawn((label("Nobody is online", 27.0, 700, theme::WHITE), node, Fade(0.0), ChildOf(light))).id();

    let node = Node {
        right: px(0),
        left: Val::Auto,
        top: Val::Auto,
        bottom: px(0),
        padding: UiRect::horizontal(px(WORDS)),
        column_gap: px(14),
        align_items: AlignItems::Center,
        ..at(0.0, 0.0, WIDTH, TROUBLE)
    };
    let trouble = commands.spawn((node, Fade(0.0), Pickable::IGNORE, ChildOf(panel))).id();
    let dot = sized(11.0, 11.0);
    commands.spawn((pill(dot, theme::BAD), Pickable::IGNORE, ChildOf(trouble)));
    let words = (text("", 19.0, 500, Color::NONE), LineHeight::RelativeToFont(1.25), Paint(theme::MUTED));
    let sentence = commands.spawn((words, ChildOf(trouble))).id();
    Parts { panel, body, back, light, plate: white, top, faces, title, count, note, nobody, trouble, sentence }
}

/// The title of a group, and a text on the right.
pub fn heading(commands: &mut Commands, light: Entity, heading: &Heading) -> (Entity, Entity) {
    let words = match heading.group {
        Group::Playing => "Playing",
        Group::Here => "Online",
        Group::Offline => "Offline",
    };
    let node = at(WORDS, 0.0, WIDTH - 2.0 * WORDS, 28.0);
    let root = commands.spawn((node, Pose::at(0.0, heading.top), Fade(0.0), Pickable::IGNORE, ChildOf(light))).id();
    commands.spawn((label(words, 23.0, 700, theme::WHITE), ChildOf(root)));
    let node = Node { position_type: PositionType::Absolute, right: px(0), ..default() };
    let side = commands.spawn((label(heading.count.to_string(), 23.0, 600, theme::MUTED), node, ChildOf(root))).id();
    (root, side)
}

/// A grey circle as a placeholder for a person.
pub fn ghost(commands: &mut Commands, faces: Entity, place: Vec2) -> Entity {
    let circle = pill(at(place.x, place.y, FACE, FACE), AWAY_FACE);
    commands.spawn((circle, Fade(0.0), Pickable::IGNORE, ChildOf(faces))).id()
}

/// A face whose parts can change without building it again.
#[derive(Clone, Copy)]
pub struct Face {
    pub root: Entity,
    pub letter: Entity,
    pub picture: Entity,
    /// Contains the picture, so that it can fade while it also loads.
    pub shade: Entity,
    pub dot: Entity,
}

pub fn face(commands: &mut Commands, layer: Entity, friend: &Friend) -> Face {
    let node = centered(at(0.0, 0.0, FACE, FACE));
    let root = commands.spawn((pill(node, AWAY_FACE), Press::default(), Pickable::IGNORE, ChildOf(layer))).id();
    commands.entity(root).insert(Pose { scale: Vec2::ZERO, ..default() });
    let letter: String = friend.name.chars().take(1).flat_map(char::to_uppercase).collect();
    let letter = commands.spawn((label(letter, 25.0, 700, theme::FAINT), ChildOf(root))).id();
    let shade = commands.spawn((filling(), Fade::default(), Pickable::IGNORE, ChildOf(root))).id();
    let round = Node { border_radius: BorderRadius::MAX, ..filling() };
    let picture = commands.spawn((picture(friend.avatar.clone(), 128, Fit::Cover(1.0), round), ChildOf(shade))).id();
    let spot = Node {
        position_type: PositionType::Absolute,
        right: px(-2),
        bottom: px(-2),
        width: px(21),
        height: px(21),
        border: px(4).all(),
        ..default()
    };
    let dot = (pill(spot, theme::ONLINE), BorderColor::all(Color::NONE), Line(theme::DARK), Pickable::IGNORE);
    let dot = commands.spawn((dot, ChildOf(root))).id();
    commands.entity(dot).insert(Pose { scale: Vec2::ZERO, ..default() });
    Face { root, letter, picture, shade, dot }
}

/// The entities of the content around a face. `top` takes clicks in the open panel.
#[derive(Clone, Copy)]
pub struct Around {
    pub back: Option<Entity>,
    pub light: Option<Entity>,
    pub top: Entity,
    pub art: Option<Entity>,
}

pub fn around(commands: &mut Commands, parts: &Parts, friend: &Friend, spot: &Spot) -> Option<Around> {
    let title = friend.playing.as_ref().map(|playing| playing.title.as_str()).unwrap_or_default();
    match spot.kind {
        Kind::Face => None,
        Kind::Row => {
            // Its left edge is a little left of the face.
            let left = spot.face.x - spot.area.min.x + FACE + 16.0;
            let node = at(0.0, 0.0, spot.area.width(), ROW);
            let top = commands.spawn((node, Pose::default(), Fade(0.0), Pickable::IGNORE, ChildOf(parts.top))).id();
            words(commands, top, at(left, 0.0, 170.0, ROW), (&name(&friend.name), 23.0), (&name(title), 19.0), false);
            let round = Node { border_radius: BorderRadius::all(px(10)), ..at(left + 186.0, 14.0, 44.0, 54.0) };
            let cover = friend.playing.as_ref().and_then(|playing| playing.cover.clone());
            commands.spawn((picture(cover, 128, Fit::Cover(44.0 / 54.0), round), ChildOf(top)));
            Some(Around { back: None, light: None, top, art: None })
        }
        Kind::Card => {
            let node = Node { border_radius: BorderRadius::all(px(spot.radius)), ..at(0.0, 0.0, CARD.x, CARD.y) };
            let fill =
                (node, BackgroundColor(Color::NONE), Paint(CARD_FILL), Pose::default(), Fade(0.0), Pickable::IGNORE);
            let back = commands.spawn((fill, ChildOf(parts.back))).id();
            let column = || at(12.0 + ART.x + 26.0, 0.0, 324.0, CARD.y);
            let (light, top) =
                sides(commands, parts, CARD, column(), (&name(&friend.name), 28.0), (&name(title), 22.0));
            let node = Node {
                border_radius: BorderRadius::all(px(18)),
                overflow: Overflow::clip(),
                ..at(12.0, 12.0, ART.x, ART.y)
            };
            let window = commands.spawn((node, Pickable::IGNORE, ChildOf(top))).id();
            let wide =
                friend.playing.as_ref().and_then(|playing| playing.hero.clone().or_else(|| playing.cover.clone()));
            if wide.is_none() {
                let letter: String = title.chars().take(1).flat_map(char::to_uppercase).collect();
                commands
                    .spawn((centered(filling()), Pickable::IGNORE, ChildOf(window)))
                    .insert((BackgroundColor(Color::NONE), Paint(theme::tint(title))))
                    .with_child(label(letter, 40.0, 700, theme::SOFT));
            }
            let node = Node { border_radius: BorderRadius::all(px(18)), ..filling() };
            let art = commands
                .spawn((picture(wide, 720, Fit::Cover(ART.x / ART.y), node), Pose::at(-ART.x, 0.0), ChildOf(window)))
                .id();
            Some(Around { back: Some(back), light: Some(light), top, art: Some(art) })
        }
        Kind::Cell => {
            let column = at(8.0 + FACE + 16.0, 0.0, CELL.x - 8.0 - FACE - 16.0 - 24.0, CELL.y);
            let (light, top) =
                sides(commands, parts, CELL, column, (&name(&friend.name), 23.0), (friend.status.word(), 19.0));
            Some(Around { back: None, light: Some(light), top, art: None })
        }
    }
}

/// The same text below and above the white plate.
fn sides(
    commands: &mut Commands,
    parts: &Parts,
    size: Vec2,
    column: Node,
    name: (&str, f32),
    below: (&str, f32),
) -> (Entity, Entity) {
    let node = || at(0.0, 0.0, size.x, size.y);
    let light = commands.spawn((node(), Pose::default(), Fade(0.0), Pickable::IGNORE, ChildOf(parts.light))).id();
    words(commands, light, column.clone(), name, below, false);
    let top = commands.spawn((node(), Press::default(), Fade(0.0), ChildOf(parts.top))).id();
    let dark = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((dark, Covered(parts.plate), Pickable::IGNORE, ChildOf(top))).id();
    words(commands, dark, column, name, below, true);
    (light, top)
}

fn words(commands: &mut Commands, parent: Entity, column: Node, name: (&str, f32), below: (&str, f32), dark: bool) {
    let node = Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: px(2),
        overflow: Overflow::clip(),
        ..column
    };
    // Dark letters on white look thinner than white ones on dark.
    let (first, weight, second) =
        if dark { (theme::DARK, 700, theme::QUIET_DARK) } else { (theme::WHITE, 600, theme::MUTED) };
    commands.spawn((node, Pickable::IGNORE, ChildOf(parent))).with_children(|column| {
        column.spawn((label(name.0, name.1, weight, first), Cut::new(name.0)));
        column.spawn((label(below.0, below.1, 500, second), Cut::new(below.0)));
    });
}
