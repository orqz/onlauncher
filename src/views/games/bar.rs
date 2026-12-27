//! The filters with their counts, and the button that opens the search.
use super::{BAR, Layout, TOP};
use crate::{
    grid::Part,
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{self, Covered, Flow, Icon, Inside, Line, Paint, Pose, Press, at, dark_pill, icon, label, plate},
    state::{Action, App, Tab},
    theme,
    views::{Screen, differs, home},
};
use bevy::prelude::*;

const PADDING: f32 = 6.0;
const HEIGHT: f32 = BAR - 2.0 * PADDING;
/// The thin line between two kinds of filters, with the space around it.
const LINE: f32 = 26.0;
/// Width of the profile, which stands at the right end.
const PROFILE: f32 = 356.0;
const SPACE: f32 = 16.0;

struct Parts {
    root: Entity,
    pill: Entity,
    /// Everything in the pill, which moves when it is wider than there is room.
    inner: Entity,
    plate: Entity,
    items: Vec<Entity>,
    search: Entity,
    sifter: Entity,
}

#[derive(Default)]
pub struct Memory {
    shown: Option<(Vec<(String, usize, u8)>, usize)>,
    parts: Option<Parts>,
    x: Spring,
    width: Spring,
    scroll: Spring,
    focus: Spring,
    lit: Spring,
    sift: Spring,
    edge: Spring,
    /// The plate has a place to move on from.
    placed: bool,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    sizes: Query<&ComputedNode>,
    children: Query<&Children>,
    inside: Query<(), With<Inside>>,
    mut nodes: Query<&mut Node>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut paints: Query<&mut Paint>,
    mut lines: Query<&mut Line>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let away = Vec2::new(0.0, -150.0);
    // The covers fly home without it.
    if app.grid.search.is_some() || app.games.is_empty() || app.tab == Tab::Library {
        if let Some(mut flow) = memory.parts.take().and_then(|parts| flows.get_mut(parts.root).ok()) {
            flow.leave(0, away);
        }
        *memory = default();
        return;
    }
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
    let filters = words(&app);
    if differs(&mut memory.shown, (filters.clone(), app.grid.count())) {
        let root = match memory.parts.take() {
            Some(old) => {
                commands.entity(old.root).despawn_related::<Children>();
                old.root
            }
            None => {
                let row = Node { column_gap: px(SPACE), ..at(theme::EDGE, TOP, 0.0, BAR) };
                commands.spawn((row, Flow::arrive(0, away), ZIndex(1), Pickable::IGNORE, ChildOf(screen))).id()
            }
        };
        let parts = spawn(&mut commands, root, &filters, app.grid.count());
        // Until the new words are measured the plate stays as it was.
        commands.entity(parts.plate).insert((
            Node { border_radius: BorderRadius::MAX, ..at(0.0, 0.0, memory.width.at, HEIGHT) },
            Pose::at(memory.x.at, 0.0),
        ));
        commands.entity(parts.inner).insert(Pose::at(-memory.scroll.at, 0.0));
        memory.parts = Some(parts);
    }
    let Some(parts) = &memory.parts else { return };

    // Words decide how wide the filters are, so this is known one frame after they were made.
    let mut x = 0.0;
    let mut place = None;
    for (index, item) in parts.items.iter().enumerate() {
        let width = sizes.get(*item).map_or(0.0, |node| node.size.x) / layout.unit;
        if width <= 0.0 {
            return;
        }
        if index > 0 && filters[index].2 != filters[index - 1].2 {
            x += LINE;
        }
        if filters.len() == 1 || filters[index].0 == app.grid.filter.name() {
            place = Some((x, width));
        }
        x += width;
    }
    let Some((at, width)) = place else { return };
    // Their words are longer in some languages.
    let buttons: f32 = [parts.search, parts.sifter]
        .iter()
        .filter_map(|part| sizes.get(*part).ok())
        .map(|node| node.size.x / layout.unit)
        .sum();
    let most = layout.screen.x - theme::EDGE - home::EDGE - PROFILE - buttons - 3.0 * SPACE - 2.0 * PADDING;
    let room = x.min(most);
    let scroll = snap((at + width / 2.0 - room / 2.0).clamp(0.0, x - room), layout.unit);
    let feel = still.feel(if memory.placed { Feel::QUICK } else { Feel::from(f32::INFINITY) });
    memory.placed = true;
    memory.x.follow(at, feel, dt);
    memory.width.follow(width, feel, dt);
    memory.scroll.follow(scroll, feel, dt);
    let here = !app.menu && app.grid.part == Part::Filters;
    memory.focus.follow(here as u8 as f32, Feel::QUICK, dt);
    if let Ok(mut pill) = nodes.get_mut(parts.pill)
        && pill.width != px(room + 2.0 * PADDING)
    {
        pill.width = px(room + 2.0 * PADDING);
    }
    if let Ok(mut plate) = nodes.get_mut(parts.plate)
        && plate.width != px(memory.width.at)
    {
        plate.width = px(memory.width.at);
    }
    let grown = 1.0 + 0.05 * memory.focus.at;
    let shape = stretch(memory.x.speed()).yx() * grown;
    home::put(&mut commands, &mut poses, parts.plate, Vec2::new(memory.x.at, 0.0), shape);
    home::put(&mut commands, &mut poses, parts.inner, Vec2::new(-memory.scroll.at, 0.0), Vec2::ONE);

    let lit = !app.menu && app.grid.part == Part::Search;
    memory.lit.follow(lit as u8 as f32, Feel::QUICK, dt);
    let light = memory.lit.at.clamp(0.0, 1.0);
    let lit = !app.menu && app.grid.part == Part::Sifter;
    memory.sift.follow(lit as u8 as f32, Feel::QUICK, dt);
    memory.edge.follow(app.grid.sift.is_some() as u8 as f32, Feel::QUICK, dt);
    let edge = memory.edge.at.clamp(0.0, 1.0);
    if let Ok(mut line) = lines.get_mut(parts.sifter) {
        line.set_if_neq(Line(theme::PILL_EDGE.mix(&theme::WHITE, edge)));
    }
    for (button, light, rest) in [
        (parts.search, light, theme::MUTED),
        (parts.sifter, memory.sift.at.clamp(0.0, 1.0), theme::MUTED.mix(&theme::WHITE, edge)),
    ] {
        if let Ok(mut fill) = paints.get_mut(button) {
            fill.set_if_neq(Paint(theme::PILL.mix(&theme::WHITE, light)));
        }
        for part in children.iter_descendants(button).filter(|part| inside.contains(*part)) {
            if let Ok(mut paint) = paints.get_mut(part) {
                paint.set_if_neq(Paint(rest.mix(&theme::DARK, light)));
            }
        }
    }
}

/// The filters, or in their place what is shown instead: an open collection, or how many games are chosen.
fn words(app: &App) -> Vec<(String, usize, u8)> {
    if let Some(marks) = &app.grid.marks {
        return vec![("Chosen".into(), marks.games.len(), 0)];
    }
    if let Some(open) = app.grid.open.and_then(|id| app.config.library.collection(id)) {
        return vec![(crate::words::name(&open.name), app.grid.shown.len(), 0)];
    }
    app.grid.filters.iter().map(|(filter, count)| (filter.name().to_owned(), *count, filter.kind())).collect()
}

fn spawn(commands: &mut Commands, root: Entity, filters: &[(String, usize, u8)], count: usize) -> Parts {
    let node =
        Node { height: px(BAR), padding: px(PADDING).all(), overflow: Overflow::clip(), flex_shrink: 0.0, ..default() };
    let pill = commands.spawn((dark_pill(node), ChildOf(root))).id();
    let node = Node { height: px(HEIGHT), overflow: Overflow::clip(), border_radius: BorderRadius::MAX, ..default() };
    let clip = commands.spawn((Node { width: percent(100), ..node }, Pickable::IGNORE, ChildOf(pill))).id();
    let inner = commands.spawn((Node::default(), Pose::default(), Pickable::IGNORE, ChildOf(clip))).id();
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
    let layer = |commands: &mut Commands, parent: Entity, dark: bool, items: &mut Vec<Entity>| {
        let (name_color, count_color) = match dark {
            true => (theme::DARK, theme::DARK.with_alpha(0.6)),
            false => (theme::MUTED, theme::MUTED.with_alpha(0.62)),
        };
        for (index, (name, count, kind)) in filters.iter().enumerate() {
            if index > 0 && filters[index - 1].2 != *kind {
                let color = theme::WHITE.with_alpha(if dark { 0.0 } else { 0.15 });
                commands.spawn((parts::pill(line(), color), Pickable::IGNORE, ChildOf(parent)));
            }
            // Both copies are equally bold, or the letters would not lie on each other.
            let words = children![
                label(name.as_str(), 23.0, 600, name_color),
                label(count.to_string(), 19.0, 600, count_color),
            ];
            let mut item = commands.spawn((item(), words, ChildOf(parent)));
            if dark {
                item.insert(Pickable::IGNORE);
            } else {
                // The name of an open collection leads nowhere.
                item.insert(Press::default());
                if filters.len() > 1 {
                    item.insert(Click(Action::Filter(index)));
                }
                items.push(item.id());
            }
        }
    };
    layer(commands, inner, false, &mut items);
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, HEIGHT), HEIGHT / 2.0), ChildOf(inner))).id();
    let dark = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), height: px(HEIGHT), ..default() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(inner))).id();
    layer(commands, dark, true, &mut items);

    let node = || Node {
        height: px(BAR),
        padding: UiRect { left: px(26), right: px(32), ..default() },
        column_gap: px(14),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    };
    let words = children![
        (icon(Icon::Search, 28.0, theme::MUTED), Inside),
        (label("Search", 23.0, 600, theme::MUTED), Inside),
    ];
    let search =
        commands.spawn((dark_pill(node()), Press::default(), Click(Action::Search), words, ChildOf(root))).id();
    let words =
        children![(icon(Icon::Sift, 28.0, theme::MUTED), Inside), (label("Filter", 23.0, 600, theme::MUTED), Inside),];
    let sifter = (
        dark_pill(Node {
            padding: UiRect { left: px(26), right: px(if count > 0 { 24 } else { 32 }), ..default() },
            ..node()
        }),
        Press::default(),
    );
    let sifter = commands.spawn((sifter, Click(Action::View), words, ChildOf(root))).id();
    if count > 0 {
        let node = Node {
            width: px(36),
            height: px(36),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        };
        // Dark around it, so that it stays a circle while the button is white.
        let number = (
            parts::pill(node, theme::WHITE),
            BoxShadow::new(theme::DARK.with_alpha(0.3), px(0), px(0), px(1.5), px(0)),
        );
        commands.spawn((number, Pickable::IGNORE, ChildOf(sifter))).with_child(label(
            count.to_string(),
            21.0,
            700,
            theme::DARK,
        ));
    }
    Parts { root, pill, inner, plate, items, search, sifter }
}
