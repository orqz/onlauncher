//! Every place that sells the game, best first, then gifts, editions and bundles in groups of their own.
//! The white plate and the dark words on it work as in the row of deals.
use super::{CARD, Layout, REACH, Root, Screen};
use crate::words::count;
use crate::{
    backdrop::{Glass, Pane, Stage},
    input::Click,
    motion::{Feel, Spring, Still, snap},
    parts::{Covered, Fade, Icon, Paint, Pose, Press, at, filling, icon, label, plate},
    state::{
        Action, App,
        prices::{Entry, Offer, Part},
    },
    theme::{self, text},
    views::parts::Cut,
};
use bevy::{prelude::*, text::LineHeight};

const TOP: f32 = 230.0;
const HEIGHT: f32 = 116.0;
const GAP: f32 = 14.0;
/// Between the list and the bottom of the screen.
const BOTTOM: f32 = 80.0;
/// Where cards fade out beyond the list.
const BEYOND: f32 = 44.0;
const SIDE: f32 = 30.0;
const GREEN: Color = Color::srgb(0.373, 0.843, 0.529);
/// Cards built in one frame, as drawing new letters takes long.
const BATCH: usize = 2;

struct Card {
    top: f32,
    height: f32,
    /// Its number among those that can be opened.
    row: Option<usize>,
    /// Glass, light words, and the clickable part with the dark words.
    parts: Vec<Entity>,
    /// What moves to the left when it is selected.
    names: Vec<Entity>,
    /// The dark words, which show only on the plate.
    dark: Option<Entity>,
    come: Spring,
}

#[derive(Default)]
pub struct Memory {
    root: Root,
    layers: Vec<Entity>,
    plate: Option<Entity>,
    list: Vec<Entry>,
    cards: Vec<Card>,
    scroll: Spring,
    at: Spring,
    here: Spring,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    glass: Res<Glass>,
    layout: Res<Layout>,
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut stage: ResMut<Stage>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut presses: Query<&mut Press>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let bottom = layout.screen.y - BOTTOM;
    stage.panes[0] = Pane { seen: layout.seen, list: Vec2::new(TOP - 12.0, bottom), fade: BEYOND };
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Price) else { return };
    let Some((root, new)) = memory.root.keep(&app, &layout, screen, &mut commands) else { return };
    if new {
        *memory = Memory { root: std::mem::take(&mut memory.root), ..default() };
        // Glass, light words, the plate, dark words. All are measured from the first card.
        let area = || Node {
            overflow: Overflow::clip(),
            ..at(layout.shops() - REACH - 6.0, 0.0, CARD + REACH + 72.0, layout.screen.y)
        };
        let layer = |commands: &mut Commands| commands.spawn((area(), Pickable::IGNORE, ChildOf(root))).id();
        let (back, light) = (layer(&mut commands), layer(&mut commands));
        let middle = layer(&mut commands);
        let node = at(6.0, TOP, CARD + REACH, HEIGHT);
        memory.plate = Some(commands.spawn((plate(node, 34.0), Fade(0.0), ChildOf(middle))).id());
        memory.layers = vec![back, light, layer(&mut commands)];
    }
    let (Some(sheet), Some(plate)) = (&app.shop.sheet, memory.plate) else { return };
    if memory.list != sheet.list {
        // Whatever stands above the first change stays where it is.
        let same = memory.list.iter().zip(&sheet.list).take_while(|(old, new)| old == new).count();
        memory.list.clone_from(&sheet.list);
        memory
            .cards
            .drain(same.min(memory.cards.len())..)
            .flat_map(|card| card.parts)
            .for_each(|part| commands.entity(part).despawn());
    }

    for index in (memory.cards.len()..memory.list.len()).take(BATCH) {
        let top = memory.cards.last().map_or(0.0, |card| card.top + card.height + GAP);
        let row = memory.cards.iter().filter(|card| card.row.is_some()).count();
        memory.cards.push(card(&mut commands, &glass, &memory.layers, plate, &memory.list[index], top, row));
    }

    let focused = sheet.part == Part::Shops && !app.menu;
    let selected = memory.cards.iter().find(|card| card.row == Some(sheet.row));
    let (goal, high) = selected.map_or((0.0, HEIGHT), |card| (card.top, card.height));
    let end = memory.cards.last().map_or(0.0, |card| card.top + card.height) - (bottom - TOP);
    // The one before and the one after stay in sight, and with the first one everything above it.
    let above = if sheet.row == 0 { 0.0 } else { goal - HEIGHT - GAP };
    let last = memory.cards.iter().filter_map(|card| card.row).next_back() == Some(sheet.row);
    let below = if last { end } else { goal + high + HEIGHT + GAP - (bottom - TOP) };
    let to = memory.scroll.at.clamp(below.min(above), above.max(below)).clamp(0.0, end.max(0.0));
    memory.scroll.follow(to, still.feel(Feel::from(17.0)), dt);
    memory.at.follow(goal, still.feel(Feel::QUICK), dt);
    memory.here.follow(focused as u8 as f32, Feel::QUICK, dt);
    let scroll = memory.scroll.at;

    for card in &mut memory.cards {
        card.come.follow(0.0, still.feel(Feel::NORMAL), dt);
        let y = card.top - scroll;
        let beyond = (TOP + y - bottom + card.height * 0.5).max(-y - card.height * 0.5).max(0.0);
        let come = card.come.at;
        let seen = (1.0 - beyond / BEYOND).clamp(0.0, 1.0) * (1.0 - come / 60.0).clamp(0.0, 1.0);
        let near = 1.0 - ((card.top - memory.at.at).abs() / (HEIGHT + GAP)).min(1.0);
        let under = if card.row.is_some() { near * memory.here.at.clamp(0.0, 1.0) } else { 0.0 };
        let mut press = 1.0;
        if card.row == Some(sheet.row) && focused {
            if sheet.tap
                && let Some(mut part) = card.parts.last().and_then(|top| presses.get_mut(*top).ok())
            {
                part.tap();
            }
            press = card.parts.last().and_then(|top| poses.get(*top).ok()).map_or(1.0, |pose| pose.press);
        }
        for part in &card.parts {
            put(&mut commands, &mut poses, *part, Vec2::new(come, snap(y, layout.unit)), press);
            match fades.get_mut(*part) {
                Ok(mut fade) => _ = fade.set_if_neq(Fade(seen)),
                Err(_) => _ = commands.entity(*part).insert(Fade(seen)),
            }
        }
        if let Some(mut fade) = card.dark.and_then(|dark| fades.get_mut(dark).ok()) {
            fade.set_if_neq(Fade(memory.here.at.clamp(0.0, 1.0)));
        }
        for name in &card.names {
            put(&mut commands, &mut poses, *name, Vec2::new(-REACH * under, 0.0), 1.0);
        }
    }
    if let Ok(mut pose) = poses.get_mut(plate) {
        // It grows to the left out of the card.
        let wide = (CARD + REACH * memory.here.at) / (CARD + REACH);
        let at = Vec2::new((CARD + REACH) * (1.0 - wide) / 2.0, snap(memory.at.at - scroll, layout.unit));
        let wanted = Pose { at, scale: Vec2::new(wide, 1.0), ..*pose };
        pose.set_if_neq(wanted);
    }
    if let Ok(mut fade) = fades.get_mut(plate) {
        fade.set_if_neq(Fade(memory.here.at.clamp(0.0, 1.0)));
    }
}

/// Moves a part, also one that was spawned in this frame and can't be found yet.
fn put(commands: &mut Commands, poses: &mut Query<&mut Pose>, part: Entity, at: Vec2, press: f32) {
    match poses.get_mut(part) {
        Ok(mut old) => {
            // `Press` sets it on the part that is pressed.
            let wanted = Pose { at, press, ..*old };
            old.set_if_neq(wanted);
        }
        Err(_) => _ = commands.entity(part).insert(Pose { at, press, ..default() }),
    }
}

/// How many lines words take at this size. Better one too many than one too few.
fn lines(words: &str, size: f32) -> f32 {
    (count(words) as f32 * size * 0.53 / (CARD - 2.0 * SIDE)).ceil().max(1.0)
}

fn card(
    commands: &mut Commands,
    glass: &Glass,
    layers: &[Entity],
    plate: Entity,
    entry: &Entry,
    top: f32,
    row: usize,
) -> Card {
    let come = Spring::rest(60.0);
    let place = |height: f32| at(REACH + 6.0, TOP, CARD, height);
    let block = |commands: &mut Commands, height: f32, up: f32, words: Vec<(&str, f32, u16, Color)>| {
        let node = Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            padding: UiRect { left: px(SIDE), right: px(SIDE), top: px(up), ..default() },
            ..place(height)
        };
        // Words need something calm behind them on bright art.
        let glass = commands
            .spawn((
                glass.pane(0, Node { border_radius: BorderRadius::all(px(28)), ..place(height) }),
                ChildOf(layers[0]),
            ))
            .id();
        let part = commands.spawn((node, Pickable::IGNORE, ChildOf(layers[1]))).id();
        for (words, size, weight, color) in words {
            commands.spawn((
                text(words, size, weight, Color::NONE),
                LineHeight::RelativeToFont(1.35),
                Paint(color),
                ChildOf(part),
            ));
        }
        Card { top, height, row: None, parts: vec![glass, part], names: vec![], dark: None, come }
    };
    let offer = match entry {
        Entry::Shop(offer) => offer,
        Entry::Head(title, note) => {
            let height = 88.0 + lines(note, 19.0) * 26.0;
            return block(
                commands,
                height,
                22.0,
                vec![(title, 28.0, 700, theme::WHITE), (note, 19.0, 500, theme::SOFT)],
            );
        }
        Entry::Note(note) => {
            return block(commands, lines(note, 19.0) * 26.0 + 40.0, 20.0, vec![(note, 19.0, 500, theme::SOFT)]);
        }
    };
    let node = Node { border_radius: BorderRadius::all(px(28)), ..place(HEIGHT) };
    let back = commands.spawn((glass.pane(0, node), ChildOf(layers[0]))).id();
    let mut names = vec![];
    let light = commands.spawn((place(HEIGHT), Pickable::IGNORE, ChildOf(layers[1]))).id();
    names.push(words(commands, light, offer, false));
    let front = commands.spawn((place(HEIGHT), Press::default(), Click(Action::Pick(row)), ChildOf(layers[2]))).id();
    // Wider than the card, as the plate is.
    let node = Node { overflow: Overflow::clip(), left: px(-REACH), width: px(CARD + REACH), ..filling() };
    let dark = commands.spawn((node, Covered(plate), Fade(0.0), Pickable::IGNORE, ChildOf(front))).id();
    let inner = commands.spawn((at(REACH, 0.0, CARD, HEIGHT), Pickable::IGNORE, ChildOf(dark))).id();
    names.push(words(commands, inner, offer, true));
    Card { top, height: HEIGHT, row: Some(row), parts: vec![back, light, front], names, dark: Some(dark), come }
}

/// The name on the left, which is returned, and the price on the right.
fn words(commands: &mut Commands, card: Entity, offer: &Offer, dark: bool) -> Entity {
    let ink = if dark { theme::DARK } else { theme::WHITE };
    let soft = ink.with_alpha(if dark { 0.85 } else { 0.66 });
    let column = |align| Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: align,
        row_gap: px(4),
        height: percent(100),
        ..default()
    };
    let price = offer.price.as_deref().unwrap_or("Open");
    let front = count(offer.before) as f32;
    // What the price leaves for the name.
    let wide = count(price) as f32 * 16.5;
    let left_by = |wide: f32| CARD - 2.0 * SIDE - 16.0 - wide.max(60.0);
    let beside = left_by(wide + if front > 0.0 { front * 11.5 + 9.0 } else { 0.0 });
    // Some languages need more room, then "about" goes above the price.
    let above = front > 0.0 && count(&offer.name) as f32 * 11.5 > beside;
    let room = if above { left_by(wide.max(front * 10.5)) } else { beside };
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(SIDE),
        width: px(room),
        ..column(AlignItems::FlexStart)
    };
    let left = commands.spawn((node, Pose::default(), Pickable::IGNORE, ChildOf(card))).id();
    let line = |commands: &mut Commands, parent: Entity, words: &str, size: f32, weight, color, room: f32| {
        let node = Node { width: px(room), overflow: Overflow::clip_x(), ..default() };
        let line = commands.spawn((node, Pickable::IGNORE, ChildOf(parent))).id();
        commands.spawn((label(words, size, weight, color), Cut::new(words), ChildOf(line)));
    };
    // A long name next to a price in dollars gets smaller letters rather than an end cut off.
    let size = if count(&offer.name) as f32 * 15.0 > room && front > 0.0 { 21.0 } else { 25.0 };
    line(commands, left, &crate::words::name(&offer.name), size, 700, ink, room);
    // Three lines need smaller letters, and all of them end before the price.
    let small = if offer.hint.is_empty() { 20.0 } else { 18.0 };
    let mut below = CARD - 2.0 * SIDE - if offer.saving > 0 { 80.0 } else { 60.0 };
    if !offer.note.is_empty() {
        let node = Node { align_items: AlignItems::Center, column_gap: px(5), ..default() };
        let row = commands.spawn((node, Pickable::IGNORE, ChildOf(left))).id();
        // The second of three lines stands next to the price, the second of two below it.
        let mut room = if offer.hint.is_empty() { below } else { room + 14.0 };
        if let Some(score) = &offer.score {
            commands.spawn((icon(Icon::StarFilled, 16.0, soft), ChildOf(row)));
            commands
                .spawn((label(score, small, 700, ink), ChildOf(row)))
                .insert(Node { margin: px(5).right(), ..default() });
            room -= 58.0;
        }
        line(commands, row, &offer.note, small, 500, soft, room);
    }
    if !offer.hint.is_empty() {
        below = below.min(CARD - 2.0 * SIDE - 80.0);
        line(commands, left, &offer.hint, small, 600, soft, below);
    }
    let node = Node { position_type: PositionType::Absolute, right: px(SIDE), ..column(AlignItems::FlexEnd) };
    let right = commands.spawn((node, Pickable::IGNORE, ChildOf(card))).id();
    if above {
        commands.spawn((label(offer.before, 19.0, 500, soft), ChildOf(right)));
    }
    let row = commands
        .spawn((
            Node { column_gap: px(9), align_items: AlignItems::Baseline, ..default() },
            Pickable::IGNORE,
            ChildOf(right),
        ))
        .id();
    if front > 0.0 && !above {
        commands.spawn((label(offer.before, 21.0, 500, soft), ChildOf(row)));
    }
    match offer.price {
        Some(_) => commands.spawn((label(price, 30.0, 700, ink), ChildOf(row))),
        None => commands.spawn((label(price, 24.0, 600, soft), ChildOf(row))),
    };
    if offer.saving > 0 {
        let green = if dark { theme::DARK } else { GREEN };
        commands.spawn((label(format!("−{}%", offer.saving), 21.0, 700, green), ChildOf(right)));
    }
    left
}
