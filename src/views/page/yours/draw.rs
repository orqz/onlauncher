//! Draws the third part as `items.rs` describes it. Existing elements stay, so nothing moves without a reason.
use super::{
    super::{FROM, Focus, Motion, Nodes, size},
    Parts, Set,
    items::{self, Item, Side, Wanted},
    place::Plan,
};
use crate::{
    input::Click,
    motion::{Feel, Spring},
    parts::{
        Cut, Fit, Flow, Line, Paint, Pose, Press, Shade, Stars, at, centered, filling, icon, label, picture, pill,
        sized, stars, stars_to_pick, tag,
    },
    state::{Action, App, Spot, Strip},
    theme::{self, text},
    views::kit::moved,
};
use bevy::{ecs::hierarchy::ChildSpawnerCommands, platform::collections::HashMap, prelude::*, text::LineHeight};
use onlauncher_core::{
    achievements::{Achievement, Achievements},
    history::Date,
};
use std::path::PathBuf;

/// New elements per frame, since drawing new letters takes long.
const AT_ONCE: usize = 3;
/// The extra distance that elements further down rise, for each step of their order.
const TRAIL: f32 = 34.0;
/// Colours are mixed in linear light, where white is much more visible than in a design tool, so these are lower.
pub const GLASS: Color = Color::srgba(1.0, 1.0, 1.0, 0.05);
const TRACK: Color = Color::srgba(1.0, 1.0, 1.0, 0.08);
/// Opacity of sessions that are neither in focus nor the longest.
const HALF: f32 = 0.31;
pub const FAINT: Color = Color::srgba(1.0, 1.0, 1.0, 0.57);
/// The same on the white plate.
pub const FAINT_DARK: Color = Color::srgba(0.047, 0.047, 0.059, 0.88);
/// Steam's pictures often have a border, which is cut off by the frame.
const INSIDE: f32 = 1.0 / 1.12;
/// The largest picture of an achievement. All of them are loaded at this size, so that one can turn into another.
const LARGEST: f32 = 120.0;

/// The places of the pictures of achievements, by their index in the answer from Steam. The list continues from them.
#[derive(Resource, Default)]
pub struct Icons(pub HashMap<usize, Rect>);

struct Piece {
    wanted: Wanted,
    /// The node in each layer. The first one can be clicked.
    copies: Vec<Entity>,
    /// The nodes in it that change.
    inner: Vec<Entity>,
    /// Brightness of a session.
    light: f32,
}

#[derive(Default)]
pub struct Memory {
    game: String,
    pieces: Vec<Piece>,
    /// The state the elements were last built for, and whether some are still missing.
    seen: Option<(u64, Vec2)>,
    unfinished: bool,
    /// New elements can only be queried in the frame after they were spawned.
    fresh: bool,
    /// The number of unlocked achievements while it counts up.
    count: Spring,
}

/// The width to load the picture of an achievement at.
pub fn pixels(unit: f32) -> u32 {
    (LARGEST / INSIDE * unit).ceil() as u32
}

pub fn update(
    nodes: Res<Nodes>,
    sizes: Query<&ComputedNode>,
    mut app: ResMut<App>,
    mut motion: ResMut<Motion>,
    mut icons: ResMut<Icons>,
    mut parts: Parts,
    mut rows: Query<&mut Stars>,
    mut shapes: Query<&mut Node>,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    if !motion.open {
        return;
    }
    let dt = parts.kit.dt();
    let Some(game) = app.game() else { return };
    let plan = Plan::new(motion.room.0, app.achievements(game) != Some(&Achievements::None));
    let fits = (plan.row, plan.columns());
    if (app.page.yours.icons, app.page.yours.columns) != fits {
        (app.page.yours.icons, app.page.yours.columns) = fits;
    }
    // Invisible below the open list. Changes are applied when it closes.
    if app.listing() && motion.list.at > 0.99 {
        return;
    }
    let app = &*app;
    let Some(game) = app.game() else { return };

    let new_game = memory.game != motion.game;
    if new_game {
        memory.game.clone_from(&motion.game);
        let old = memory.pieces.drain(..).flat_map(|piece| piece.copies);
        old.for_each(|copy| parts.kit.commands.entity(copy).despawn());
        memory.count = Spring::default();
        memory.seen = None;
    }
    // The first part comes first, and this one is ready before the user gets here.
    let ready = motion.age > 0.6 || motion.deep.at > 0.0;
    let now = Some((app.revision, motion.room.0));
    let changed = memory.seen != now;
    if ready && (changed || memory.unfinished || memory.fresh) {
        memory.seen = now;
        let before = memory.pieces.len();
        let wanted = items::wanted(app, game, &plan, Date::today());
        memory.unfinished = !build(&mut memory.pieces, wanted, &nodes, app, pixels(motion.unit), &mut parts);
        memory.fresh = memory.unfinished || memory.pieces.len() > before;
        icons.0 = memory.pieces.iter().filter_map(|piece| picture_place(&piece.wanted)).collect();
        for piece in &memory.pieces {
            fill(piece, app, &mut parts);
        }
    }

    let deep = motion.deep();
    let here = app.strip == Strip::Yours;
    if deep == 0.0 && !here {
        return;
    }
    let unlocked = app.list_counts()[1] as f32;
    if deep > 0.3 {
        memory.count.follow(unlocked, parts.kit.still.feel(Feel::from(6.5)), dt);
    }
    let away = Vec2::new(0.0, (1.0 - deep) * motion.far);
    let spot = app.spot().filter(|_| here && !app.listing());
    let lit = items::lit(app);
    for piece in &mut memory.pieces {
        for copy in &piece.copies {
            parts.kit.put(*copy, away * piece.wanted.order as f32 * TRAIL, Vec2::ONE);
        }
        let place = piece.wanted.place;
        match &piece.wanted.item {
            Item::Number { .. } => parts.write(piece.inner[0], &(memory.count.at.round() as u32).to_string()),
            Item::Part => {
                if let Ok(mut node) = shapes.get_mut(piece.inner[0]) {
                    let part = memory.count.at / (app.achieved().len().max(1) as f32);
                    // At least as wide as high, or it would not look round. Zero stays empty.
                    let width = if part > 0.0 { (place.width() * part.min(1.0)).max(place.height()) } else { 0.0 };
                    size(&mut node, Vec2::new(width, place.height()), place.height() / 2.0);
                }
            }
            Item::Stars(_) => {
                for copy in &piece.copies {
                    if let Ok(mut row) = rows.get_mut(*copy) {
                        row.bypass_change_detection().set(app.halves());
                    }
                }
            }
            Item::Session => {
                let bright = piece.wanted.spot == Some(Spot::Session(lit)) && !matches!(spot, Some(Spot::Session(_)));
                piece.light = theme::approach(piece.light, if bright { 1.0 } else { HALF }, 14.0, dt);
                parts.kit.paint(piece.copies[0], theme::WHITE.with_alpha(piece.light));
            }
            _ => {}
        }
        let focused = spot.is_some() && piece.wanted.spot == spot;
        if focused && app.page.tap {
            parts.kit.tap(piece.copies[0]);
        }
        let press = parts.give_way(&piece.copies);
        if focused {
            let real = sizes.get(piece.copies[0]).map_or(Vec2::ZERO, |node| node.size / motion.unit.max(0.01));
            let mut focus = focus(&piece.wanted, real, app.page.yours.held.is_some());
            let way = Vec2::new(0.0, motion.rest()) + away * piece.wanted.order as f32 * TRAIL;
            focus.place = moved(focus.place, way);
            motion.focus = Some(Focus { press, ..focus });
        }
    }
}

/// The place of the plate for an element in focus. `real` is its size on the screen, for those that are as wide as
/// their text.
fn focus(wanted: &Wanted, real: Vec2, held: bool) -> Focus {
    let place = wanted.place;
    let measured = Rect::from_corners(place.min, place.min + real.max(Vec2::splat(20.0)));
    let (code, place, radius) = match (&wanted.item, wanted.spot) {
        (Item::Card { .. }, Some(Spot::Rarest)) => (1, place, 30.0),
        (Item::Card { .. }, _) => (0, place, 30.0),
        (Item::All(_), _) => (2, place, place.height() / 2.0),
        (Item::Button(..), Some(Spot::Help)) => (3, measured, 43.0),
        (Item::Button(..), _) => (4, measured, 43.0),
        (Item::Stars(_), _) => {
            let around = Vec2::new(24.0, 9.0);
            // The number of stars is behind them while they are changed.
            let more = Vec2::new(if held { 96.0 } else { 0.0 }, 0.0);
            (5 + held as usize, Rect { min: place.min - around, max: place.max + around + more }, 36.0)
        }
        (Item::Note { .. }, _) => {
            (7, Rect { min: measured.min - Vec2::new(24.0, 14.0), max: measured.max + Vec2::new(24.0, 14.0) }, 28.0)
        }
        (Item::Session, Some(Spot::Session(at))) => (20 + at, place, round(place)),
        (_, Some(Spot::Icon(at))) => (100 + at, place.inflate(8.0), corner(place.width()) + 8.0),
        _ => (8, place, 26.0),
    };
    Focus { item: (Strip::Yours, code), place, radius, press: 1.0 }
}

/// Corner radius of a picture of this width.
pub fn corner(width: f32) -> f32 {
    width * 0.21
}

/// Corner radius of a session.
fn round(place: Rect) -> f32 {
    (place.width() / 2.6).min(12.0).min(place.height() / 2.0)
}

/// The picture in a card.
fn card_picture(place: Rect) -> Rect {
    let corner = place.min + 14.0;
    Rect::from_corners(corner, corner + Vec2::splat(place.height() - 28.0))
}

fn picture_place(wanted: &Wanted) -> Option<(usize, Rect)> {
    match wanted.item {
        Item::Card { at, .. } => Some((at, card_picture(wanted.place))),
        Item::Small { at } => Some((at, wanted.place)),
        _ => None,
    }
}

/// Removes outdated elements and adds a few new ones. True when all of them are there.
fn build(
    pieces: &mut Vec<Piece>,
    wanted: Vec<Wanted>,
    nodes: &Nodes,
    app: &App,
    pixels: u32,
    parts: &mut Parts,
) -> bool {
    pieces.retain_mut(|piece| {
        let same = wanted.iter().find(|wanted| wanted.item == piece.wanted.item && wanted.place == piece.wanted.place);
        if let Some(same) = same {
            if piece.wanted.spot != same.spot
                && let Some(spot) = same.spot
                && !matches!(piece.wanted.item, Item::Stars(_))
            {
                parts.kit.commands.entity(piece.copies[0]).insert(Click(Action::Yours(spot)));
            }
            piece.wanted.spot = same.spot;
            return true;
        }
        piece.copies.iter().for_each(|copy| parts.kit.send_away(*copy, Vec2::ZERO));
        false
    });
    let mut missing = wanted.into_iter().filter(|wanted| {
        !pieces.iter().any(|piece| piece.wanted.item == wanted.item && piece.wanted.place == wanted.place)
    });
    let new: Vec<_> = missing.by_ref().take(AT_ONCE).collect();
    let done = missing.next().is_none();
    for wanted in new {
        let (copies, inner) = spawn(&mut parts.kit.commands, nodes.yours.part, &wanted, app, pixels);
        pieces.push(Piece { wanted, copies, inner, light: HALF });
    }
    done
}

/// Updates texts and pictures that change without a new element.
fn fill(piece: &Piece, app: &App, parts: &mut Parts) {
    match &piece.wanted.item {
        Item::Card { at, .. } | Item::Small { at } => {
            let path = app.achieved().get(*at).and_then(|one| app.page.yours.picture(one));
            if let Ok(mut picture) = parts.pictures.get_mut(piece.inner[0])
                && picture.path() != path
            {
                picture.set(path.cloned());
            }
        }
        Item::Caption => {
            let chosen = match app.spot() {
                Some(Spot::Icon(order)) => app.summary().icons.get(order).copied(),
                _ => None,
            };
            let (name, about) = chosen.map(|at| items::caption(app, at)).unwrap_or_default();
            parts.write(piece.inner[0], &name);
            parts.write(piece.inner[1], &about);
        }
        Item::Score => parts.write(piece.inner[0], &(f32::from(app.halves()) / 2.0).to_string()),
        Item::Note { size } => {
            let words = items::note(app, piece.wanted.place.width(), *size);
            let empty = app.note().is_empty();
            for (inner, color) in piece.inner.iter().zip([theme::WHITE, theme::DARK]) {
                parts.write(*inner, &words);
                parts.kit.paint(*inner, color.with_alpha(if empty { 0.6 } else { 1.0 }));
            }
        }
        _ => {}
    }
}

fn node(place: Rect) -> Node {
    at(place.min.x, place.min.y, place.width(), place.height())
}

/// A row that fills its parent.
fn row(gap: f32, justify: JustifyContent) -> Node {
    Node { column_gap: px(gap), align_items: AlignItems::Center, justify_content: justify, ..filling() }
}

/// Text that may take several lines.
fn paragraph(words: &str, size: f32, weight: u16, height: f32, color: Color) -> impl Bundle {
    (text(words, size, weight, Color::NONE), LineHeight::RelativeToFont(height), Paint(color))
}

/// The picture of an achievement in its frame.
pub fn framed(place: Rect, path: Option<PathBuf>, pixels: u32) -> (impl Bundle, impl Bundle) {
    let radius = BorderRadius::all(px(corner(place.width())));
    let frame = (
        Node { border_radius: radius, ..node(place) },
        BackgroundColor(Color::NONE),
        Paint(theme::CARD),
        Pose::default(),
    );
    (frame, picture(path, pixels, Fit::Middle(INSIDE), Node { border_radius: radius, ..filling() }))
}

/// The parent for the parts of one element in one layer.
fn holder(commands: &mut Commands, layer: Entity, node: Node, order: usize) -> Entity {
    commands.spawn((node, Flow::arrive(order, FROM), Pickable::IGNORE, ChildOf(layer))).id()
}

/// The same for an element that can be clicked.
fn button(commands: &mut Commands, layer: Entity, look: impl Bundle, wanted: &Wanted) -> Entity {
    let click = Click(Action::Yours(wanted.spot.unwrap_or_default()));
    commands.spawn((look, Press::default(), click, Flow::arrive(wanted.order, FROM), ChildOf(layer))).id()
}

/// A row in the centre of its parent, or at one of its ends, with a single text in it.
fn word(commands: &mut Commands, parent: Entity, justify: JustifyContent, word: impl Bundle) -> Entity {
    let row = commands.spawn((row(14.0, justify), Pickable::IGNORE, ChildOf(parent))).id();
    commands.spawn((word, ChildOf(row))).id()
}

/// Returns the nodes in the different layers, and those in them that change later.
fn spawn(commands: &mut Commands, set: Set, wanted: &Wanted, app: &App, pixels: u32) -> (Vec<Entity>, Vec<Entity>) {
    let (place, order) = (wanted.place, wanted.order);
    let quiet = theme::WHITE.with_alpha(0.68);
    // Most elements are texts that can't be clicked.
    let light = |commands: &mut Commands| holder(commands, set.light, node(place), order);
    let copies = match &wanted.item {
        Item::Heading(title, more) => {
            let root = light(commands);
            let row = row(20.0, JustifyContent::SpaceBetween);
            commands.spawn((row, Pickable::IGNORE, ChildOf(root))).with_children(|row| {
                row.spawn(label(*title, 25.0, 700, theme::WHITE));
                row.spawn(label(more.as_str(), 23.0, 600, FAINT));
            });
            vec![root]
        }
        Item::Shape(radius) => {
            let node = Node { border_radius: BorderRadius::all(px(*radius)), ..node(place) };
            let root = holder(commands, set.light, node, order);
            commands.entity(root).insert((BackgroundColor(Color::NONE), Paint(GLASS)));
            vec![root]
        }
        Item::Number { total } => {
            let node = Node { align_items: AlignItems::FlexEnd, column_gap: px(24), ..node(place) };
            let root = holder(commands, set.light, node, order);
            let number = commands.spawn((paragraph("0", 200.0, 800, 0.75, theme::WHITE), ChildOf(root))).id();
            commands.spawn((paragraph(&format!("of {total}"), 36.0, 600, 0.8, quiet), ChildOf(root)));
            return (vec![root], vec![number]);
        }
        Item::Part => {
            let track = (pill(node(place), TRACK), Flow::arrive(order, FROM), Pickable::IGNORE, ChildOf(set.light));
            let root = commands.spawn(track).id();
            let part = pill(at(0.0, 0.0, 0.0, place.height()), theme::WHITE);
            return (vec![root], vec![commands.spawn((part, Pickable::IGNORE, ChildOf(root))).id()]);
        }
        Item::Card { .. } => return card(commands, set, wanted, app, pixels),
        Item::Small { at } => {
            let (frame, image) = framed(place, path(app, *at), pixels);
            let root = button(commands, set.above, frame, wanted);
            return (vec![root], vec![commands.spawn((image, ChildOf(root))).id()]);
        }
        Item::Caption => {
            let root = holder(commands, set.light, Node { overflow: Overflow::clip(), ..node(place) }, order);
            let line = commands.spawn((row(14.0, JustifyContent::FlexStart), Pickable::IGNORE, ChildOf(root))).id();
            let words = [(25.0, 700, theme::WHITE), (21.0, 500, FAINT)]
                .map(|(size, weight, color)| commands.spawn((label("", size, weight, color), ChildOf(line))).id());
            return (vec![root], words.to_vec());
        }
        Item::All(total) => {
            let round = Node { border: px(2).all(), border_radius: BorderRadius::MAX, ..node(place) };
            let line = (BorderColor::all(Color::NONE), Line(theme::WHITE.with_alpha(0.69)));
            let light = button(commands, set.light, (round, BackgroundColor(Color::NONE), line), wanted);
            let dark = holder(commands, set.dark, node(place), order);
            for (root, ink) in [(light, theme::WHITE), (dark, theme::DARK)] {
                word(commands, root, JustifyContent::Center, label(format!("All {total}"), 25.0, 700, ink));
            }
            vec![light, dark]
        }
        Item::Fan(paths) => {
            let root = holder(commands, set.above, node(place), order);
            fan(commands, root, place.height() / 250.0, paths, pixels);
            vec![root]
        }
        Item::Title(words, size) => {
            let root = light(commands);
            commands.spawn((paragraph(words, *size, 800, 1.08, theme::WHITE), ChildOf(root)));
            vec![root]
        }
        Item::Words(words) => {
            let root = light(commands);
            commands.spawn((paragraph(words, 27.0, 500, 1.26, quiet), ChildOf(root)));
            vec![root]
        }
        Item::Button(words, sign) => {
            let node = Node {
                width: auto(),
                padding: UiRect { left: px(32), right: px(44), ..default() },
                column_gap: px(18),
                align_items: AlignItems::Center,
                ..node(place)
            };
            let light = button(commands, set.light, pill(node.clone(), GLASS), wanted);
            let dark = holder(commands, set.dark, node, order);
            for (root, ink, inside) in [(light, theme::WHITE, theme::DARK), (dark, theme::DARK, theme::WHITE)] {
                let circle = centered(sized(44.0, 44.0));
                commands
                    .spawn((pill(circle, ink), Pickable::IGNORE, ChildOf(root)))
                    .with_child(icon(*sign, 30.0, inside));
                commands.spawn((label(*words, 30.0, 800, ink), ChildOf(root)));
            }
            vec![light, dark]
        }
        Item::Stars(size) => {
            let [light, dark] = [(set.light, theme::WHITE), (set.dark, theme::DARK)].map(|(layer, ink)| {
                let row = (stars(app.halves(), *size, ink), Flow::arrive(order, FROM), ChildOf(layer));
                commands.spawn(row).insert(node(place)).id()
            });
            stars_to_pick(commands, light, *size, |halves| Action::Yours(Spot::Star(halves)));
            vec![light, dark]
        }
        Item::Score => {
            let root = holder(commands, set.dark, node(place), order);
            let score = word(commands, root, JustifyContent::FlexStart, label("", 40.0, 800, theme::DARK));
            return (vec![root], vec![score]);
        }
        Item::Note { size } => {
            let node = Node { width: auto(), height: auto(), max_width: px(place.width()), ..node(place) };
            let light = button(commands, set.light, node.clone(), wanted);
            let dark = holder(commands, set.dark, node, order);
            let words = items::note(app, place.width(), *size);
            let inner = [(light, theme::WHITE), (dark, theme::DARK)]
                .map(|(root, ink)| commands.spawn((paragraph(&words, *size, 600, 1.2, ink), ChildOf(root))).id());
            return (vec![light, dark], inner.to_vec());
        }
        Item::Remark(words) => {
            let root = light(commands);
            commands.spawn((paragraph(words, 30.0, 600, 1.2, quiet), ChildOf(root)));
            vec![root]
        }
        Item::Session => {
            let node = Node { border_radius: BorderRadius::all(px(round(place))), ..node(place) };
            let paint = Paint(theme::WHITE.with_alpha(HALF));
            let click = Click(Action::Yours(wanted.spot.unwrap_or_default()));
            let look = (node, BackgroundColor(Color::NONE), paint, click);
            vec![commands.spawn((look, Flow::arrive(order, FROM), ChildOf(set.light))).id()]
        }
        Item::Length(words) => {
            let root = light(commands);
            word(commands, root, JustifyContent::Center, label(words.as_str(), 21.0, 700, theme::WHITE));
            vec![root]
        }
        Item::Day(words, side) => {
            let justify = match side {
                Side::Left => JustifyContent::FlexStart,
                Side::Middle => JustifyContent::Center,
                Side::Right => JustifyContent::FlexEnd,
            };
            let root = light(commands);
            word(commands, root, justify, label(words.as_str(), 19.0, 600, FAINT));
            vec![root]
        }
    };
    (copies, vec![])
}

fn path(app: &App, at: usize) -> Option<PathBuf> {
    app.achieved().get(at).and_then(|one: &Achievement| app.page.yours.picture(one)).cloned()
}

/// An achievement with its picture and text.
fn card(commands: &mut Commands, set: Set, wanted: &Wanted, app: &App, pixels: u32) -> (Vec<Entity>, Vec<Entity>) {
    let Item::Card { at, tag, name, words, tight } = &wanted.item else { return default() };
    let (place, order) = (wanted.place, wanted.order);
    let round = Node { border_radius: BorderRadius::all(px(30)), ..node(place) };
    let light = button(commands, set.light, (round, BackgroundColor(Color::NONE), Paint(GLASS)), wanted);
    let above = holder(commands, set.above, node(place), order);
    let dark = holder(commands, set.dark, node(place), order);
    let spot = moved(card_picture(place), -place.min);
    let left = spot.max.x + if *tight { 14.0 } else { 22.0 };
    for (root, is_dark) in [(light, false), (dark, true)] {
        commands.entity(root).with_children(|card| card_words(card, left, tag, name, words, *tight, is_dark));
    }
    let (frame, image) = framed(spot, path(app, *at), pixels);
    let frame = commands.spawn((frame, Pickable::IGNORE, ChildOf(above))).id();
    (vec![light, above, dark], vec![commands.spawn((image, ChildOf(frame))).id()])
}

fn card_words(
    card: &mut ChildSpawnerCommands,
    left: f32,
    small: &str,
    name: &str,
    words: &str,
    tight: bool,
    dark: bool,
) {
    let (ink, soft, outline) = match dark {
        true => (theme::DARK, FAINT_DARK, theme::OUTLINE_DARK),
        false => (theme::WHITE, FAINT, theme::WHITE.with_alpha(0.4)),
    };
    let column = Node {
        position_type: PositionType::Absolute,
        left: px(left),
        right: px(14),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        overflow: Overflow::clip(),
        ..default()
    };
    card.spawn((column, Pickable::IGNORE)).with_children(|column| {
        // Both copies are equally bold, or the letters would not match.
        column.spawn(tag(small, 17.0, ink.with_alpha(0.999), outline));
        let space = Node { height: px(if tight { 4 } else { 8 }), flex_shrink: 0.0, ..default() };
        column.spawn((space, Pickable::IGNORE));
        column.spawn((label(name, if tight { 22.0 } else { 26.0 }, 700, ink), Cut::new(name)));
        column.spawn((label(words, 20.0, 500, soft), Cut::new(words)));
    });
}

/// Three pictures arranged as a fan.
fn fan(commands: &mut Commands, root: Entity, size: f32, paths: &[PathBuf], pixels: u32) {
    // The middle one is spawned last, so that it is on top.
    for (path, (left, side, turn)) in
        paths.iter().zip([(0.0, 200.0, -8.0_f32), (398.0, 200.0, 8.0), (174.0, 250.0, 0.0)])
    {
        let round = BorderRadius::all(px(corner(side * size)));
        let node =
            Node { border_radius: round, ..at(left * size, (250.0 - side) / 2.0 * size, side * size, side * size) };
        let shadow = BoxShadow::new(Color::NONE, px(0), px(14.0 * size), px(0), px(40.0 * size));
        let pose = Pose { tilt: turn.to_radians(), ..default() };
        // Screenshots are wide, and only their centre is shown.
        let image =
            picture(Some(path.clone()), pixels * 4, Fit::Cover(1.0), Node { border_radius: round, ..filling() });
        commands
            .spawn((
                node,
                BackgroundColor(Color::NONE),
                Paint(theme::CARD),
                shadow,
                Shade(0.5),
                pose,
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .with_child(image);
    }
}
