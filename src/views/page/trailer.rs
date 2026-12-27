//! A trailer as large as the window. Like a screenshot in `viewer.rs`, it grows out of the first one on the page and
//! goes back there.
use super::{
    Motion, Nodes,
    place::mix,
    shots::{EMPTY, RADIUS, SHAPE, live, pixels},
    size,
    viewer::{ARROW, WINDOW, whole},
};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{
        Fade, Fit, Flow, Icon, Paint, Picture, Pose, Press, at, crop, dark_pill, filling, icon, label, main_button,
        picture, pill,
    },
    state::{Action, App, Stage},
    theme::{self, approach},
    trailer::Player,
};
use bevy::{prelude::*, ui::LayoutConfig, window::CursorMoved};

/// Seconds after a press or a move of the mouse until the controls fade out.
const AWAKE: f32 = 2.5;
/// Waiting shorter than this is not worth showing.
const PATIENCE: f32 = 0.4;
/// How much of the picture is left behind the words when it can't be played.
const DIM: f32 = 0.22;
const LINE: f32 = 5.0;
/// Distance of the line from the edges of the picture.
const SIDE: f32 = 64.0;
const DOT: f32 = 13.0;

struct Parts {
    root: Entity,
    shade: Entity,
    /// An empty card, the first screenshot, and the trailer itself.
    card: Entity,
    poster: Entity,
    screen: Entity,
    controls: Entity,
    /// How much was seen, and the part of it that is filled.
    line: Entity,
    done: Entity,
    paused: Entity,
    dots: [Entity; 3],
    center: Entity,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    /// 0 is the place on the page, 1 the whole window.
    open: Spring,
    /// How visible the trailer, the controls, the sign for a pause and the dots are.
    seen: f32,
    controls: f32,
    paused: f32,
    dots: f32,
    poster: f32,
    /// Seconds since something was pressed or moved, and since it began to wait.
    calm: f32,
    waited: f32,
    presses: u32,
    failed: bool,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    app: Res<App>,
    player: Res<Player>,
    images: Res<Assets<Image>>,
    mut pointer: MessageReader<CursorMoved>,
    mut places: Query<(&mut Node, &mut Pose, &mut Fade)>,
    // The layers, which never move.
    mut layers: Query<&mut Fade, Without<Pose>>,
    mut posters: Query<&mut Picture>,
    mut screens: Query<&mut ImageNode, Without<Picture>>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let moved = pointer.read().count() > 0;
    let dt = time.delta_secs().min(0.05);
    let trailer = app.trailer.as_ref().filter(|_| motion.open);
    if let Some(trailer) = trailer
        && memory.parts.is_none()
    {
        let first = app.game().and_then(|game| app.detail(game)?.screenshots.first().cloned());
        let parts = spawn(&mut commands, nodes.viewer, &motion, first);
        *memory = Memory { parts: Some(parts), poster: 1.0, presses: trailer.presses, ..default() };
        return;
    }
    let Some(parts) = &memory.parts else { return };
    memory.open.follow(trailer.is_some() as u8 as f32, Feel::from(if trailer.is_some() { 13.0 } else { 16.0 }), dt);
    let open = memory.open.at.clamp(0.0, 1.0);
    if trailer.is_none() && open < 0.004 {
        commands.entity(parts.root).despawn();
        memory.parts = None;
        return;
    }

    if let Some(picture) = trailer.and(player.picture.as_ref())
        && let Ok(mut screen) = screens.get_mut(parts.screen)
        && screen.image != *picture
    {
        screen.image = picture.clone();
    }
    let stage = trailer.map(|trailer| trailer.stage);
    let failed = stage == Some(Stage::Failed);
    if failed && !memory.failed {
        memory.failed = true;
        sorry(&mut commands, parts.center);
    }

    // On the way back it turns into the screenshot that is on the page.
    let ready = player.picture.is_some() && !failed;
    memory.seen = match trailer {
        Some(_) => approach(memory.seen, ready as u8 as f32, 9.0, dt),
        None => memory.seen.min((open * 2.0 - 0.6).max(0.0)),
    };
    memory.poster = approach(memory.poster, if failed { DIM } else { 1.0 }, 9.0, dt);
    memory.waited = if stage == Some(Stage::Loading) { memory.waited + dt } else { 0.0 };
    memory.dots = approach(memory.dots, (memory.waited > PATIENCE) as u8 as f32, 9.0, dt);
    let paused = trailer.is_some_and(|trailer| trailer.paused) && stage == Some(Stage::Playing);
    memory.paused = approach(memory.paused, paused as u8 as f32, 16.0, dt);
    let presses = trailer.map_or(memory.presses, |trailer| trailer.presses);
    let pressed = std::mem::replace(&mut memory.presses, presses) != presses;
    memory.calm = if moved || pressed || paused || failed { 0.0 } else { memory.calm + dt };
    memory.controls = approach(memory.controls, (memory.calm < AWAKE) as u8 as f32, 10.0, dt);

    let window = motion.room.0;
    let small = live(&motion, 0);
    let natural =
        screens.get(parts.screen).ok().and_then(|screen| images.get(&screen.image)).map(|image| image.size_f32());
    let natural = natural.filter(|size| size.min_element() > 1.0);
    let shape = natural.map_or(SHAPE, |size| size.x / size.y);
    for (entity, shape, seen) in
        [(parts.card, SHAPE, memory.poster), (parts.poster, SHAPE, memory.poster), (parts.screen, shape, memory.seen)]
    {
        let full = whole(window, shape);
        let (place, seen, radius) = match still.0 {
            true => (full, seen * open, WINDOW),
            false => (mix(small, full, open), seen, RADIUS + (WINDOW - RADIUS) * open),
        };
        if let Ok((mut node, mut pose, mut fade)) = places.get_mut(entity) {
            size(&mut node, place.size(), radius);
            let corner = place.min + INSET;
            if pose.at != corner {
                pose.at = corner;
            }
            fade.set_if_neq(Fade(seen));
        }
        let now = place.width() / place.height().max(1.0);
        if let Ok(mut poster) = posters.get_mut(entity) {
            poster.bypass_change_detection().resize(pixels(full, motion.unit), now);
        }
        if entity == parts.screen
            && let (Some(natural), Ok(mut screen)) = (natural, screens.get_mut(entity))
        {
            let part = Some(crop(natural, now));
            if screen.rect != part {
                screen.rect = part;
            }
        }
    }

    let beat = time.elapsed_secs() * 5.0;
    let dots = [0.0, 1.0, 2.0].map(|late| memory.dots * open * (0.55 + 0.45 * (beat - late * 0.9).sin()));
    for (entity, seen) in [(parts.shade, open), (parts.controls, (open * 2.0 - 1.0).max(0.0) * memory.controls)] {
        if let Ok(mut fade) = layers.get_mut(entity) {
            fade.set_if_neq(Fade(seen));
        }
    }
    for (entity, seen) in parts.dots.into_iter().zip(dots).chain([(parts.paused, open * memory.paused)]) {
        if let Ok((_, _, mut fade)) = places.get_mut(entity) {
            fade.set_if_neq(Fade(seen));
        }
    }
    // The line is stretched, as a change of its size would lay out the screen again in every frame.
    let full = whole(window, shape);
    let wide = full.width() - 2.0 * SIDE;
    if let Ok((mut node, _, mut fade)) = places.get_mut(parts.line) {
        let place = (px(INSET + full.min.x + SIDE), px(wide), px(INSET + window.y - full.max.y + 44.0));
        if (node.left, node.width, node.bottom) != place {
            (node.left, node.width, node.bottom) = place;
        }
        fade.set_if_neq(Fade(memory.seen));
    }
    if memory.controls > 0.0
        && trailer.is_some()
        && let Ok((_, mut pose, _)) = places.get_mut(parts.done)
    {
        let part = player.part.max(0.0001);
        pose.set_if_neq(Pose {
            at: Vec2::new((part - 1.0) * wide / 2.0, 0.0),
            scale: Vec2::new(part, 1.0),
            ..default()
        });
    }
}

fn spawn(commands: &mut Commands, viewer: Entity, motion: &Motion, first: Option<std::path::PathBuf>) -> Parts {
    let root = commands.spawn((filling(), Click(Action::Accept), ChildOf(viewer))).id();
    let shade = (filling(), BackgroundColor(Color::NONE), Paint(theme::GROUND), Fade(0.0), Pickable::IGNORE);
    let shade = commands.spawn((shade, ChildOf(root))).id();

    let place = live(motion, 0);
    let node = || Node { border_radius: BorderRadius::all(px(RADIUS)), ..at(0.0, 0.0, place.width(), place.height()) };
    let rest = || {
        let pose = Pose::at(place.min.x + INSET, place.min.y + INSET);
        (pose, LayoutConfig { use_rounding: false }, Pickable::IGNORE, ChildOf(root))
    };
    let card = commands.spawn((node(), BackgroundColor(Color::NONE), Paint(EMPTY), Fade(1.0), rest())).id();
    let (pose, layout, _, parent) = rest();
    let poster = picture(first, (super::place::SMALL.x * motion.unit).ceil() as u32, Fit::Cover(SHAPE), node());
    let poster = commands.spawn((poster, pose, layout, Fade(1.0), parent)).id();
    let screen = ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() };
    let screen = commands.spawn((screen, node(), Paint(Color::WHITE), Fade(0.0), rest())).id();

    let controls = commands.spawn((filling(), Fade(0.0), Pickable::IGNORE, ChildOf(root))).id();
    let line = Node { position_type: PositionType::Absolute, height: px(LINE), ..default() };
    let line =
        commands.spawn((pill(line, theme::DARK.with_alpha(0.6)), Fade(0.0), Pickable::IGNORE, ChildOf(controls))).id();
    let done = commands.spawn((pill(filling(), theme::WHITE), Fade(1.0), Pickable::IGNORE, ChildOf(line))).id();
    let round = |large: f32| Node {
        width: px(large),
        height: px(large),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let corner =
        Node { position_type: PositionType::Absolute, right: px(INSET + 28.0), top: px(INSET + 28.0), ..round(ARROW) };
    commands.spawn((dark_pill(corner), Press::default(), Click(Action::Back), ChildOf(controls))).with_child(icon(
        Icon::Close,
        34.0,
        theme::WHITE,
    ));

    let middle = Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..filling() };
    let center = commands.spawn((middle.clone(), Pickable::IGNORE, ChildOf(root))).id();
    let paused = commands
        .spawn((dark_pill(round(112.0)), Fade(0.0), Pickable::IGNORE, ChildOf(center)))
        .with_child(icon(Icon::Pause, 50.0, theme::WHITE))
        .id();
    let row = commands.spawn((Node { column_gap: px(DOT), ..middle }, Pickable::IGNORE, ChildOf(root))).id();
    let dots = [0; 3].map(|_| {
        let dot = Node { width: px(DOT), height: px(DOT), ..default() };
        commands.spawn((pill(dot, theme::WHITE), Fade(0.0), Pickable::IGNORE, ChildOf(row))).id()
    });
    Parts { root, shade, card, poster, screen, controls, line, done, paused, dots, center }
}

/// Says that it does not work, and offers the way that always does.
fn sorry(commands: &mut Commands, center: Entity) {
    let column = Node {
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(34),
        ..default()
    };
    let column = commands.spawn((column, Pickable::IGNORE, ChildOf(center))).id();
    let up = Vec2::new(0.0, 40.0);
    let words = label("This trailer can't be played here", 34.0, 700, theme::WHITE);
    commands.spawn((words, Flow::arrive(0, up), ChildOf(column)));
    let button = (main_button("Open in browser", Icon::Out), Click(Action::Accept), Flow::arrive(2, up));
    commands.spawn((button, ChildOf(column)));
}
