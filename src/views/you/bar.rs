//! The pill with everything there is to see, and the white plate in it.
use super::{Layout, leave, root};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still, stretch},
    parts::{self, Covered, Flow, Pose, Press, at, dark_pill, label, plate},
    state::{Action, App},
    theme,
    views::{Screen, Slide, differs, home},
    you::{Part, View},
};
use bevy::prelude::*;

const TOP: f32 = INSET + 40.0;
const BAR: f32 = 76.0;
const PADDING: f32 = 6.0;
const HEIGHT: f32 = BAR - 2.0 * PADDING;
/// The thin line between hours and shelves, with the space around it.
const LINE: f32 = 26.0;
/// The first shelf.
const SHELVES: usize = 3;

/// The pill itself.
#[derive(Component)]
pub struct Bar;

struct Parts {
    root: Entity,
    plate: Entity,
    items: Vec<Entity>,
}

#[derive(Default)]
pub struct Memory {
    shown: Option<[usize; 3]>,
    parts: Option<Parts>,
    x: Spring,
    width: Spring,
    focus: Spring,
    /// The plate has a place to move on from.
    placed: bool,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    sizes: Query<&ComputedNode>,
    mut nodes: Query<&mut Node>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let away = Vec2::new(0.0, -150.0);
    if Screen::of(&app) != Screen::You {
        if let Some(parts) = memory.parts.take() {
            leave(&mut flows, parts.root, 0, away);
        }
        *memory = default();
        return;
    }
    let Some(screen) = root(&screens) else { return };
    if differs(&mut memory.shown, app.you.counts) {
        let root = match memory.parts.take() {
            Some(old) => {
                commands.entity(old.root).despawn_related::<Children>();
                old.root
            }
            None => {
                let node =
                    Node { padding: px(PADDING).all(), overflow: Overflow::clip(), ..at(theme::EDGE, TOP, 0.0, BAR) };
                let pill =
                    (dark_pill(Node { width: auto(), ..node }), Flow::arrive(0, away), Bar, ZIndex(1), ChildOf(screen));
                commands.spawn(pill).id()
            }
        };
        let parts = spawn(&mut commands, root, app.you.counts);
        // Until the new words are measured the plate stays as it was.
        commands.entity(parts.plate).insert((
            Node { border_radius: BorderRadius::MAX, ..at(0.0, 0.0, memory.width.at, HEIGHT) },
            Pose::at(memory.x.at, 0.0),
        ));
        memory.parts = Some(parts);
    }
    let Some(parts) = &memory.parts else { return };

    // Words decide how wide the items are, so this is known one frame after they were made.
    let (mut x, mut place) = (0.0, (0.0, 0.0));
    for (index, item) in parts.items.iter().enumerate() {
        let width = sizes.get(*item).map_or(0.0, |node| node.size.x) / layout.unit;
        if width <= 0.0 {
            return;
        }
        if index == SHELVES {
            x += LINE;
        }
        if index == app.you.view.place() {
            place = (x, width);
        }
        x += width;
    }
    let feel = still.feel(if memory.placed { Feel::QUICK } else { Feel::from(f32::INFINITY) });
    memory.placed = true;
    memory.x.follow(place.0, feel, dt);
    memory.width.follow(place.1, feel, dt);
    memory.focus.follow((!app.menu && app.you.part == Part::Bar) as u8 as f32, Feel::QUICK, dt);
    if let Ok(mut plate) = nodes.get_mut(parts.plate)
        && plate.width != px(memory.width.at)
    {
        plate.width = px(memory.width.at);
    }
    let shape = stretch(memory.x.speed()).yx() * (1.0 + 0.05 * memory.focus.at);
    home::put(&mut commands, &mut poses, parts.plate, Vec2::new(memory.x.at, 0.0), shape);
}

fn spawn(commands: &mut Commands, root: Entity, counts: [usize; 3]) -> Parts {
    let node = Node { height: px(HEIGHT), overflow: Overflow::clip(), border_radius: BorderRadius::MAX, ..default() };
    let clip = commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id();
    let line =
        || Node { width: px(2), height: px(28), margin: UiRect::axes(px(12), px(18)), flex_shrink: 0.0, ..default() };
    let item = || Node {
        height: px(HEIGHT),
        padding: px(26).horizontal(),
        column_gap: px(12),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    };
    let mut items = vec![];
    let mut layer = |commands: &mut Commands, parent: Entity, dark: bool| {
        let color = if dark { theme::DARK } else { theme::MUTED };
        for (index, view) in View::ALL.into_iter().enumerate() {
            if index == SHELVES {
                let color = theme::WHITE.with_alpha(if dark { 0.0 } else { 0.15 });
                commands.spawn((parts::pill(line(), color), Pickable::IGNORE, ChildOf(parent)));
            }
            // Both copies are equally bold, or the letters would not lie on each other.
            let mut spawned = commands.spawn((item(), ChildOf(parent)));
            spawned.with_child(label(view.name(), 23.0, 600, color));
            let count = index.checked_sub(SHELVES).map_or(0, |shelf| counts[shelf]);
            if count > 0 {
                spawned.with_child(label(
                    count.to_string(),
                    19.0,
                    600,
                    color.with_alpha(if dark { 0.75 } else { 0.62 }),
                ));
            }
            if dark {
                spawned.insert(Pickable::IGNORE);
            } else {
                spawned.insert((Click(Action::Filter(index)), Press::default()));
                items.push(spawned.id());
            }
        }
    };
    layer(commands, clip, false);
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, HEIGHT), HEIGHT / 2.0), ChildOf(clip))).id();
    let dark = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), height: px(HEIGHT), ..default() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(clip))).id();
    layer(commands, dark, true);
    Parts { root, plate, items }
}
