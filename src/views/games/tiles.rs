//! The collections: large tiles, each with a fan of the games played last. Its covers become the first of the grid
//! when a collection opens.
use super::{Flight, Layout};
use crate::{
    backdrop::{INSET, Stage},
    grid::{Part, Tile},
    input::{Click, Scroll},
    motion::{Feel, ScrollView, Spring, Still, stretch},
    parts::{
        Covered, Fade, Fit, Flow, Icon, Line, Paint, Picture, Pose, Press, Shade, at, filling, icon, label, picture,
        plate,
    },
    state::{Action, App, Tab},
    theme,
    views::{Screen, home, parts::Cut},
};
use bevy::prelude::*;

/// As drawn for a wide screen. Smaller ones get everything smaller.
const TILE: Vec2 = Vec2::new(520.0, 401.0);
const GAP: f32 = 24.0;
const RADIUS: f32 = 40.0;
const TOP: f32 = 174.0;
const COVER: Vec2 = Vec2::new(184.0, 276.0);
/// Size of the covers at the sides compared to the middle one, and of an open fan to a closed one.
const SIDE: f32 = 150.0 / 184.0;
const OPEN: f32 = 194.0 / 184.0;
const BACK: Color = Color::srgba(0.047, 0.047, 0.059, 0.55);
const GREY: Color = Color::srgb(0.33, 0.33, 0.36);

struct Cover {
    game: String,
    root: Entity,
    picture: Entity,
    /// Way left from where it came from, its size compared to what it should be, and its turn.
    way: [Spring; 3],
    drawn: Rect,
}

struct Shown {
    /// None for the last one, which makes a new collection.
    tile: Option<Tile>,
    index: usize,
    /// The tile itself with its light words, what lies on it, and the dark words.
    parts: [Entity; 2],
    covers: Vec<Cover>,
    open: Spring,
}

#[derive(Default)]
pub struct Memory {
    /// Everything, the tiles, the plate, and what is above it.
    parts: Option<[Entity; 4]>,
    size: Vec2,
    tiles: Vec<Shown>,
    x: Spring,
    y: Spring,
    here: Spring,
    view: ScrollView,
    /// The collection that was open a moment ago.
    open: Option<u32>,
}

/// How many stand side by side, and how large they are compared to the drawing.
fn shape(screen: Vec2, room: f32) -> (usize, f32) {
    let across = match screen.x {
        2400.0.. => 4,
        1500.0.. => 3,
        _ => 2,
    };
    (across, (room - (across - 1) as f32 * GAP) / across as f32 / TILE.x)
}

/// Middle, size and turn of a cover in a fan, from the top left of its tile. `open` goes from 0 to 1.
fn fan(at: usize, count: usize, open: f32) -> (Vec2, f32, f32) {
    let grown = 1.0 + (OPEN - 1.0) * open;
    let turn = (7.0 + 3.0 * open).to_radians();
    let middle = TILE.x / 2.0;
    match (at, count) {
        (0, 2) => (Vec2::new(middle + 52.0, 167.0 + 7.0 * open), 0.94 * grown, turn * 0.5),
        (1, 2) => (Vec2::new(middle - 62.0 - 8.0 * open, 174.0 + 6.0 * open), SIDE * grown, -turn),
        (0, _) => (Vec2::new(middle, 167.0 + 7.0 * open), grown, 0.0),
        (at, _) => {
            let side = if at == 1 { -1.0 } else { 1.0 };
            (Vec2::new(middle + side * (118.0 + 20.0 * open), 177.0 + 6.0 * open), SIDE * grown, side * turn)
        }
    }
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<Layout>,
    scroll: Res<Scroll>,
    screens: Query<(Entity, &Screen)>,
    mut app: ResMut<App>,
    mut flight: ResMut<Flight>,
    mut stage: ResMut<Stage>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut pictures: Query<&mut Picture>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let on = app.grid.in_tiles() && app.tab == Tab::Search;
    if !on {
        if let Some([root, _, plate, _]) = memory.parts.take() {
            // The covers of the one that opens go on in the grid.
            flight.fan.clear();
            let opened = memory
                .tiles
                .iter()
                .find(|shown| shown.tile.as_ref().is_some_and(|tile| Some(tile.id) == app.grid.open));
            for cover in opened.into_iter().flat_map(|shown| &shown.covers).filter(|_| !still.0) {
                flight.fan.insert(cover.game.clone(), cover.drawn);
                commands.entity(cover.root).insert(Fade(0.0));
            }
            if app.grid.open.is_some() && !still.0 && memory.here.at > 0.5 {
                let corner = Vec2::new(memory.x.at, memory.y.at - memory.view.at()) + INSET;
                flight.tile = Some(Rect::from_corners(corner, corner + memory.size));
                commands.entity(plate).insert(Fade(0.0));
            }
            if let Ok(mut flow) = flows.get_mut(root) {
                flow.leave(0, Vec2::new(0.0, if app.grid.open.is_some() { 0.0 } else { -30.0 }));
            }
        }
        *memory = Memory { open: app.grid.open, ..default() };
        return;
    }
    let (across, scale) = shape(layout.screen, layout.room);
    if app.grid.across != across {
        app.grid.across = across;
    }
    let size = TILE * scale;
    let pitch = size + GAP;
    let first = memory.parts.is_none() || memory.size != size;
    if first {
        if let Some([root, ..]) = memory.parts.take() {
            commands.entity(root).despawn();
        }
        let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
        let node = Node {
            position_type: PositionType::Absolute,
            left: px(INSET),
            top: px(INSET),
            right: px(INSET),
            bottom: px(INSET),
            overflow: Overflow::clip(),
            ..default()
        };
        let from = Vec2::new(0.0, if memory.open.is_some() { 0.0 } else { 50.0 });
        let root = commands.spawn((node, Flow::arrive(0, from), Pickable::IGNORE, ChildOf(screen))).id();
        let layer = |commands: &mut Commands| commands.spawn((filling(), Pickable::IGNORE, ChildOf(root))).id();
        let below = layer(&mut commands);
        let plate =
            commands.spawn((plate(at(0.0, 0.0, size.x, size.y), RADIUS * scale), Fade(0.0), ChildOf(root))).id();
        let above = layer(&mut commands);
        memory.parts = Some([root, below, plate, above]);
        (memory.size, memory.tiles) = (size, vec![]);
    }
    let Some([_, below, plate, above]) = memory.parts else { return };

    // The plate, and the row it is in.
    let count = app.grid.tiles.len() + 1;
    let rows = count.div_ceil(across);
    let lead = if TOP + 2.0 * pitch.y <= layout.screen.y - INSET { 1.0 } else { 0.0 };
    let rest = |row: f32| (row - lead).clamp(0.0, (rows as f32 - 1.0 - lead).max(0.0)) * pitch.y;
    if scroll.delta.y != 0.0 && !app.menu && app.choices.is_none() {
        memory.view.scroll(scroll.delta.y, rest(rows as f32));
    }
    let selected = app.grid.tile.min(count - 1);
    let playing = app.grid.part == Part::Tiles;
    let lean = if playing && app.choices.is_none() { app.lean } else { Vec2::ZERO };
    let column = ((selected % across) as f32 + lean.x).clamp(0.0, (across - 1) as f32);
    let row = ((selected / across) as f32 + lean.y).clamp(0.0, (rows - 1) as f32);
    let place = Vec2::new(theme::EDGE + column * pitch.x, TOP + row * pitch.y) - INSET;
    if first {
        (memory.x, memory.y) = (Spring::rest(place.x), Spring::rest(place.y));
        memory.view = ScrollView::rest(rest(row));
    }
    memory.x.follow(place.x, still.feel(Feel::QUICK), dt);
    memory.y.follow(place.y, still.feel(Feel::QUICK), dt);
    memory.view.follow(rest(row), still.feel(Feel::from(17.0)), dt);
    memory.here.follow(playing as u8 as f32, Feel::QUICK, dt);
    let (view, here) = (memory.view.at(), memory.here.at.clamp(0.0, 1.0));
    let corner = Vec2::new(memory.x.at, memory.y.at - view);
    let soft = match memory.x.speed().abs() > memory.y.speed().abs() {
        true => stretch(memory.x.speed() * 0.5).yx(),
        false => stretch(memory.y.speed() * 0.5),
    };
    home::put(&mut commands, &mut poses, plate, corner, soft * (0.95 + 0.05 * here));
    set(&mut fades, plate, here);
    stage.origin = corner + size / 2.0 + INSET;

    // Only those near the screen exist.
    let seen = |index: usize| {
        let top = TOP + (index / across) as f32 * pitch.y - view;
        top + size.y > -pitch.y && top < layout.screen.y + pitch.y * 0.5
    };
    memory.tiles.retain(|shown| {
        let same = shown.index < count && app.grid.tiles.get(shown.index) == shown.tile.as_ref() && seen(shown.index);
        if !same {
            shown.parts.iter().for_each(|part| commands.entity(*part).despawn());
        }
        same
    });
    for index in (0..count).filter(|index| seen(*index)) {
        if memory.tiles.iter().any(|shown| shown.index == index) {
            continue;
        }
        let tile = app.grid.tiles.get(index);
        let mut shown = spawn(&mut commands, [below, plate, above], &app, tile, index, size, scale);
        // Closing a collection folds its first covers back.
        if first && !still.0 && memory.open.is_some() && tile.map(|tile| tile.id) == memory.open {
            let corner = corner_of(index, across, pitch, view);
            let count = shown.covers.len();
            for (at, cover) in shown.covers.iter_mut().enumerate() {
                let Some(from) = flight.cards.get(&cover.game) else { continue };
                let (middle, grown, _) = fan(at, count, 0.0);
                let way = from.center() - INSET - (corner + middle * scale);
                let turn = from.width() / (COVER.x * scale * grown);
                cover.way = [Spring::rest(way.x), Spring::rest(way.y), Spring::rest(turn)];
            }
        }
        memory.tiles.push(shown);
    }
    memory.open = None;

    for shown in &mut memory.tiles {
        let corner = corner_of(shown.index, across, pitch, view);
        // They go before they get below the filters.
        let hidden = ((TOP - INSET - 4.0 - corner.y) / (size.y * 0.6)).clamp(0.0, 1.0);
        for part in shown.parts {
            home::put(&mut commands, &mut poses, part, corner, Vec2::ONE);
            set(&mut fades, part, 1.0 - hidden);
        }
        let chosen = playing && shown.index == selected;
        shown.open.follow(chosen as u8 as f32, still.feel(Feel::POP), dt);
        let count = shown.covers.len();
        for (at, cover) in shown.covers.iter_mut().enumerate() {
            let [x, y, grown] = &mut cover.way;
            x.follow(0.0, still.feel(Feel::NORMAL), dt);
            y.follow(0.0, still.feel(Feel::NORMAL), dt);
            grown.follow(1.0, still.feel(Feel::NORMAL), dt);
            let (middle, by, turn) = fan(at, count, shown.open.at);
            let middle = middle * scale + Vec2::new(x.at, y.at);
            // It turns only once it is near.
            let near = 1.0 - (Vec2::new(x.at, y.at).length() / 300.0).min(1.0);
            let wanted = Pose {
                at: middle - COVER * scale / 2.0,
                scale: Vec2::splat(by * grown.at),
                tilt: turn * near,
                ..default()
            };
            match poses.get_mut(cover.root) {
                Ok(mut pose) => {
                    _ = pose.set_if_neq(Pose { press: pose.press, drift: pose.drift, away: pose.away, ..wanted })
                }
                Err(_) => _ = commands.entity(cover.root).insert(wanted),
            }
            cover.drawn = Rect::from_center_size(corner + middle + INSET, COVER * scale * by * grown.at);
            let path = app.games.iter().find(|game| game.id == cover.game).and_then(|game| app.cover(game));
            if let Ok(mut picture) = pictures.get_mut(cover.picture)
                && picture.path() != path.as_ref()
            {
                picture.set(path);
            }
        }
    }
}

/// The top left of a tile inside the window.
fn corner_of(index: usize, across: usize, pitch: Vec2, view: f32) -> Vec2 {
    let spot = Vec2::new((index % across) as f32, (index / across) as f32);
    Vec2::new(theme::EDGE, TOP - view) + spot * pitch - INSET
}

fn set(fades: &mut Query<&mut Fade>, part: Entity, seen: f32) {
    if let Ok(mut fade) = fades.get_mut(part) {
        fade.set_if_neq(Fade(seen));
    }
}

fn spawn(
    commands: &mut Commands,
    [below, plate, above]: [Entity; 3],
    app: &App,
    tile: Option<&Tile>,
    index: usize,
    size: Vec2,
    scale: f32,
) -> Shown {
    let node = || Node { border_radius: BorderRadius::all(px(RADIUS * scale)), ..at(0.0, 0.0, size.x, size.y) };
    let back =
        (node(), BackgroundColor(Color::NONE), Click(Action::Tile(index)), Press::default(), Fade(1.0), ChildOf(below));
    let back = commands.spawn(back).id();
    match tile {
        Some(_) => _ = commands.entity(back).insert(Paint(BACK)),
        None => {
            let edge = Outline { width: px(1.5), offset: px(-1.5), color: Color::NONE };
            commands.entity(back).insert((Paint(BACK.with_alpha(0.0)), edge, Line(theme::OUTLINE)));
        }
    }
    let top = commands.spawn((node(), Fade(1.0), Pickable::IGNORE, ChildOf(above))).id();
    words(commands, back, tile, [theme::WHITE, theme::SOFT], size, scale);
    let mut covers: Vec<Cover> = vec![];
    if let Some(tile) = tile {
        // The middle one lies on top.
        for &at in tile.fan.iter().rev() {
            covers.push(cover(commands, top, app, at, scale));
        }
        covers.reverse();
    }
    let dark = commands.spawn((filling(), Covered(plate), Pickable::IGNORE, ChildOf(top))).id();
    words(commands, dark, tile, [theme::DARK, GREY], size, scale);
    Shown { tile: tile.cloned(), index, parts: [back, top], covers, open: Spring::rest(0.0) }
}

fn cover(commands: &mut Commands, top: Entity, app: &App, at: usize, scale: f32) -> Cover {
    let game = &app.games[at];
    let size = COVER * scale;
    let round = || BorderRadius::all(px(18.0 * scale));
    let node = Node { border_radius: round(), ..self::at(0.0, 0.0, size.x, size.y) };
    let shadow = BoxShadow::new(Color::NONE, px(0), px(10), px(0), px(26));
    let card = (
        node,
        BackgroundColor(Color::NONE),
        Paint(Color::srgb(0.086, 0.086, 0.106)),
        shadow,
        Shade(0.5),
        Pose::default(),
    );
    let root = commands.spawn((card, Pickable::IGNORE, ChildOf(top))).id();
    if app.cover(game).is_none() {
        let (words, letters) = home::fit(&crate::words::name(&game.title), size.x - 28.0, &[(22.0, 4), (18.0, 6)]);
        let node = Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            padding: px(14).all(),
            ..filling()
        };
        let words =
            (theme::text(words, letters, 700, Color::NONE), TextLayout::justify(Justify::Center), Paint(theme::SOFT));
        commands.spawn((node, Pickable::IGNORE, ChildOf(root))).with_child(words);
    }
    let node = Node { border_radius: round(), ..filling() };
    let picture = commands.spawn((picture(app.cover(game), 320, Fit::Cover(2.0 / 3.0), node), ChildOf(root))).id();
    Cover {
        game: game.id.clone(),
        root,
        picture,
        way: [Spring::rest(0.0), Spring::rest(0.0), Spring::rest(1.0)],
        drawn: Rect::default(),
    }
}

fn words(
    commands: &mut Commands,
    parent: Entity,
    tile: Option<&Tile>,
    [ink, soft]: [Color; 2],
    size: Vec2,
    scale: f32,
) {
    match tile {
        Some(tile) => {
            let node = Node {
                padding: px(32.0 * scale).horizontal(),
                column_gap: px(16),
                align_items: AlignItems::Baseline,
                justify_content: JustifyContent::SpaceBetween,
                ..at(0.0, size.y - 62.0 * scale, size.x, 40.0)
            };
            let name = Node { flex_shrink: 1.0, min_width: px(0), overflow: Overflow::clip(), ..default() };
            let count = if tile.count == 1 { "1 game".into() } else { format!("{} games", tile.count) };
            if tile.count == 0 {
                let middle = Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..at(0.0, 0.0, size.x, 334.0 * scale)
                };
                commands.spawn((middle, Pickable::IGNORE, ChildOf(parent))).with_child(label(
                    "Nothing here yet",
                    22.0,
                    500,
                    soft,
                ));
            }
            commands.spawn((node, Pickable::IGNORE, ChildOf(parent))).with_children(|row| {
                row.spawn((name, Pickable::IGNORE)).with_child((
                    label(crate::words::name(&tile.name), 27.0, 700, ink),
                    Cut::new(crate::words::name(&tile.name)),
                ));
                row.spawn(label(count, 21.0, 500, soft));
            });
        }
        None => {
            let node = Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                column_gap: px(18),
                ..filling()
            };
            commands.spawn((node, Pickable::IGNORE, ChildOf(parent))).with_children(|row| {
                row.spawn(icon(Icon::Add, 34.0, ink));
                row.spawn(label("New collection", 27.0, 700, ink));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_are_as_drawn_and_get_smaller() {
        assert_eq!(shape(Vec2::new(2580.0, 1080.0), 2152.0), (4, 1.0));
        let (across, scale) = shape(Vec2::new(1920.0, 1080.0), 1492.0);
        assert!(across == 3 && (0.9..1.0).contains(&scale));
        assert_eq!(shape(Vec2::new(1440.0, 1080.0), 1012.0).0, 2);
    }

    #[test]
    fn a_fan_stays_on_its_tile() {
        for count in 1..=3 {
            for at in 0..count {
                let (middle, grown, turn) = fan(at, count, 1.0);
                let half = COVER * grown / 2.0;
                let reach = Vec2::new(
                    half.x * turn.cos() + half.y * turn.sin().abs(),
                    half.y * turn.cos() + half.x * turn.sin().abs(),
                );
                assert!(
                    (middle - reach).min_element() > 0.0 && middle.x + reach.x < TILE.x && middle.y + reach.y < 340.0
                );
            }
        }
    }
}
