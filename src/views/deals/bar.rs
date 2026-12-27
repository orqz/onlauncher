//! The words for the rows of deals, and the buttons for the search and the filters.
use super::{Layout, Screen};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{self, Covered, Fade, Flow, Icon, Inside, Paint, Pose, Press, at, dark_pill, icon, label, plate},
    state::{
        Action, App,
        market::{self, Kind, Part},
    },
    theme,
    views::{differs, home},
};
use bevy::prelude::*;

const TOP: f32 = INSET + 40.0;
const BAR: f32 = 76.0;
const PADDING: f32 = 6.0;
const HEIGHT: f32 = BAR - 2.0 * PADDING;
const GAP: f32 = 16.0;
/// Over this width words fade out at an end of the pill behind which there are more.
const FADE: f32 = 90.0;
/// Width of the profile, which stands at the right end.
const PROFILE: f32 = 356.0;
/// Below this width the two buttons are only icons.
const WIDE: f32 = 2200.0;

#[derive(Clone, PartialEq)]
struct Shown {
    words: Vec<market::Word>,
    search: Option<String>,
    filters: usize,
    open: bool,
    wishes: bool,
    wide: bool,
}

struct Parts {
    root: Entity,
    pill: Entity,
    /// Everything in the pill, which moves when it is wider than there is room.
    inner: Entity,
    /// Cover the ends where there is more.
    ends: [Entity; 2],
    plate: Entity,
    items: Vec<Entity>,
    buttons: [Entity; 2],
}

#[derive(Default)]
pub struct Memory {
    shown: Option<Shown>,
    parts: Option<Parts>,
    x: Spring,
    width: Spring,
    scroll: Spring,
    focus: Spring,
    /// Gone while a search is shown, which belongs to none of the words.
    open: Spring,
    lit: [Spring; 2],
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
    mut poses: Query<&mut Pose>,
    mut paints: Query<&mut Paint>,
    fades: Query<&Fade>,
    mut ends: Query<&mut BackgroundGradient>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Deals) else { return };
    let market = &app.market;
    if market.words.is_empty() {
        return;
    }
    let shown = Shown {
        words: market.words.clone(),
        search: market.search.as_ref().map(|search| search.term.clone()),
        // Free games are few enough to look through.
        filters: if market.search.is_none() && market.kind() == Kind::Free { 0 } else { market.filter.count() },
        open: market.panel.is_some(),
        wishes: market.wishes_open(),
        wide: layout.screen.x >= WIDE,
    };
    if differs(&mut memory.shown, shown) {
        let root = match memory.parts.take() {
            Some(old) => {
                commands.entity(old.root).despawn_related::<Children>();
                old.root
            }
            None => {
                let row = Node { column_gap: px(GAP), ..at(theme::EDGE, TOP, 0.0, BAR) };
                let flow = Flow::arrive(0, Vec2::new(0.0, -150.0));
                commands.spawn((row, flow, ZIndex(1), Pickable::IGNORE, ChildOf(screen))).id()
            }
        };
        let Some(shown) = &memory.shown else { return };
        let parts = spawn(&mut commands, root, shown);
        // Until the new words are measured the plate stays as it was.
        commands.entity(parts.plate).insert((
            Node { border_radius: BorderRadius::MAX, ..at(0.0, 0.0, memory.width.at, HEIGHT) },
            Pose::at(memory.x.at, 0.0),
        ));
        commands.entity(parts.inner).insert(Pose::at(-memory.scroll.at, 0.0));
        memory.parts = Some(parts);
    }
    let Some(parts) = &memory.parts else { return };

    for (index, button) in parts.buttons.into_iter().enumerate() {
        let part = [Part::Search, Part::Filter][index];
        let here = !app.menu && market.part == part;
        memory.lit[index].follow(here as u8 as f32, Feel::QUICK, dt);
        let light = memory.lit[index].at.clamp(0.0, 1.0);
        if let Ok(mut fill) = paints.get_mut(button) {
            fill.set_if_neq(Paint(theme::PILL.mix(&theme::WHITE, light)));
        }
        for part in children.iter_descendants(button).filter(|part| inside.contains(*part)) {
            if let Ok(mut paint) = paints.get_mut(part) {
                paint.set_if_neq(Paint(theme::MUTED.mix(&theme::DARK, light)));
            }
        }
    }

    // Words decide how wide everything is, so this is known one frame after they were made.
    let measure = |part: Entity| sizes.get(part).map_or(0.0, |node| node.size.x) / layout.unit;
    let mut x = 0.0;
    let mut place = None;
    for (index, item) in parts.items.iter().enumerate() {
        let width = measure(*item);
        if width <= 0.0 {
            return;
        }
        if index == market.row {
            place = Some((x, width));
        }
        x += width;
    }
    let Some((at, width)) = place else { return };
    let buttons: f32 = parts.buttons.into_iter().map(|button| measure(button) + GAP).sum();
    let most = layout.screen.x - theme::EDGE - home::EDGE - PROFILE - 2.0 * GAP - buttons - 2.0 * PADDING;
    let room = x.min(most.max(200.0));
    let scroll = snap((at + width / 2.0 - room / 2.0).clamp(0.0, x - room), layout.unit);
    let feel = still.feel(if memory.placed { Feel::QUICK } else { Feel::from(f32::INFINITY) });
    memory.placed = true;
    memory.x.follow(at, feel, dt);
    memory.width.follow(width, feel, dt);
    memory.scroll.follow(scroll, feel, dt);
    let here = !app.menu && market.part == Part::Bar;
    memory.open.follow((here || market.search.is_none()) as u8 as f32, still.feel(Feel::QUICK), dt);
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
    let seen = fades.get(parts.root).map_or(1.0, |fade| fade.0);
    let beyond = [memory.scroll.at, x - room - memory.scroll.at];
    for (side, (end, beyond)) in parts.ends.into_iter().zip(beyond).enumerate() {
        let Ok(mut gradient) = ends.get_mut(end) else { continue };
        let dark = |part: f32| ColorStop::auto(theme::PILL.with_alpha(part * seen * (beyond / FADE).clamp(0.0, 1.0)));
        let stops = vec![dark(0.0), dark(0.75), dark(1.0)];
        let wanted = if side == 0 { LinearGradient::to_left(stops) } else { LinearGradient::to_right(stops) }.into();
        if *gradient != wanted {
            *gradient = wanted;
        }
    }
    let shape = stretch(memory.x.speed()).yx() * (0.95 + 0.05 * memory.focus.at) * memory.open.at;
    home::put(&mut commands, &mut poses, parts.plate, Vec2::new(memory.x.at, 0.0), shape);
    home::put(&mut commands, &mut poses, parts.inner, Vec2::new(-memory.scroll.at, 0.0), Vec2::ONE);
}

fn spawn(commands: &mut Commands, root: Entity, shown: &Shown) -> Parts {
    let node =
        Node { height: px(BAR), padding: px(PADDING).all(), overflow: Overflow::clip(), flex_shrink: 0.0, ..default() };
    let pill = commands.spawn((dark_pill(node), ChildOf(root))).id();
    let node = Node {
        width: percent(100),
        height: px(HEIGHT),
        overflow: Overflow::clip(),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let clip = commands.spawn((node, Pickable::IGNORE, ChildOf(pill))).id();
    let inner = commands.spawn((Node::default(), Pose::default(), Pickable::IGNORE, ChildOf(clip))).id();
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
        let ink = if dark { theme::DARK } else { theme::MUTED };
        for (index, word) in shown.words.iter().enumerate() {
            let mut one = commands.spawn((item(), ChildOf(parent)));
            one.with_child(label(word.name.as_str(), 23.0, 600, ink));
            if word.count > 0 {
                one.with_child(label(word.count.to_string(), 19.0, 600, ink.with_alpha(0.62)));
            }
            if dark {
                one.insert(Pickable::IGNORE);
            } else {
                one.insert((Click(Action::Market(market::Press::Word(index))), Press::default()));
                items.push(one.id());
            }
        }
    };
    layer(commands, inner, false);
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, HEIGHT), HEIGHT / 2.0), ChildOf(inner))).id();
    let dark = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), height: px(HEIGHT), ..default() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(inner))).id();
    layer(commands, dark, true);

    let round = px(HEIGHT / 2.0);
    let ends =
        [(Val::Px(0.0), Val::Auto, BorderRadius::left(round)), (Val::Auto, Val::Px(0.0), BorderRadius::right(round))]
            .map(|(left, right, border_radius)| {
                let node = Node {
                    position_type: PositionType::Absolute,
                    left,
                    right,
                    border_radius,
                    top: px(0),
                    width: px(FADE),
                    height: px(HEIGHT),
                    ..default()
                };
                commands.spawn((node, BackgroundGradient::default(), Pickable::IGNORE, ChildOf(clip))).id()
            });
    let term = shown.search.as_deref().map(|term| {
        let short: String = term.chars().take(18).collect();
        crate::words::name(&if short.len() < term.len() { format!("{}…", short.trim_end()) } else { short })
    });
    let mut button = |words: &str, picture: Icon, press, outlined: bool, count: usize, round: bool| {
        let node = Node {
            height: px(BAR),
            min_width: px(BAR),
            padding: if round && count == 0 {
                UiRect::ZERO
            } else {
                UiRect { left: px(26), right: px(32), ..default() }
            },
            column_gap: px(14),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.0,
            ..default()
        };
        let mut one = commands.spawn((dark_pill(node), Press::default(), Click(Action::Market(press)), ChildOf(root)));
        one.with_child((icon(picture, 28.0, theme::MUTED), Inside));
        if !round {
            one.with_child((label(words, 23.0, 600, theme::MUTED), Inside));
        }
        if count > 0 {
            one.with_child((label(count.to_string(), 23.0, 700, theme::MUTED), Inside));
        }
        if outlined {
            one.insert(parts::Line(theme::WHITE));
        }
        one.id()
    };
    let small = !shown.wide;
    let search = button(
        term.as_deref().unwrap_or("Search"),
        Icon::Search,
        market::Press::Search,
        term.is_some(),
        0,
        small && term.is_none(),
    );
    let filter = match shown.wishes {
        true => button("From Steam", Icon::Download, market::Press::Filter, false, 0, false),
        false => button(
            "Filter",
            Icon::Settings,
            market::Press::Filter,
            shown.open || shown.filters > 0,
            shown.filters,
            small,
        ),
    };
    Parts { root, pill, inner, ends, plate, items, buttons: [search, filter] }
}
