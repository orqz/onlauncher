//! Every place that sells the game, best first, then gifts, editions and bundles in groups of their own. The white
//! plate and the dark text on it work as in the row of deals.
use super::{CARD, Layout, REACH, Root, Screen};
use crate::{
    backdrop::{Glass, Pane, Stage},
    input::Click,
    motion::{Feel, Spring, snap},
    parts::{Covered, Cut, Fade, Icon, Paint, Pose, Press, at, filling, icon, label, plate},
    state::{
        Action, App,
        prices::{Entry, Offer, Part},
    },
    theme::{self, text},
    views::kit::Kit,
    words::count,
};
use bevy::{prelude::*, text::LineHeight};

const TOP: f32 = 230.0;
const HEIGHT: f32 = 116.0;
const GAP: f32 = 14.0;
/// Between the list and the bottom of the screen.
const BOTTOM: f32 = 80.0;
/// Cards fade out over this distance beyond the list.
const BEYOND: f32 = 44.0;
const SIDE: f32 = 30.0;
/// Cards built in one frame, as drawing new letters takes long.
const BATCH: usize = 2;

struct Card {
    top: f32,
    height: f32,
    /// Its number among the entries that can be opened.
    row: Option<usize>,
    /// Glass, light text, and the clickable part with the dark text.
    parts: Vec<Entity>,
    /// The parts that move to the left when it is selected.
    names: Vec<Entity>,
    /// The dark text, which is only visible on the plate.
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
    glass: Res<Glass>,
    layout: Res<Layout>,
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut stage: ResMut<Stage>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let bottom = layout.screen.y - BOTTOM;
    stage.panes[0] = Pane { seen: layout.seen, list: Vec2::new(TOP - 12.0, bottom), fade: BEYOND };
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Price) else { return };
    let Some((root, new)) = memory.root.keep(&app, &layout, screen, &mut kit.commands) else { return };
    if new {
        *memory = Memory { root: std::mem::take(&mut memory.root), ..default() };
        // Glass, light text, the plate, dark text. All positions are relative to the first card.
        let area = || Node {
            overflow: Overflow::clip(),
            ..at(layout.shops() - REACH - 6.0, 0.0, CARD + REACH + 72.0, layout.screen.y)
        };
        let layer = |commands: &mut Commands| commands.spawn((area(), Pickable::IGNORE, ChildOf(root))).id();
        let (back, light) = (layer(&mut kit.commands), layer(&mut kit.commands));
        let middle = layer(&mut kit.commands);
        let node = at(6.0, TOP, CARD + REACH, HEIGHT);
        memory.plate = Some(kit.commands.spawn((plate(node, 34.0), Fade(0.0), ChildOf(middle))).id());
        memory.layers = vec![back, light, layer(&mut kit.commands)];
    }
    let (Some(sheet), Some(plate)) = (&app.shop.sheet, memory.plate) else { return };
    if memory.list != sheet.list {
        // Cards above the first change stay in place.
        let same = memory.list.iter().zip(&sheet.list).take_while(|(old, new)| old == new).count();
        memory.list.clone_from(&sheet.list);
        memory
            .cards
            .drain(same.min(memory.cards.len())..)
            .flat_map(|card| card.parts)
            .for_each(|part| kit.commands.entity(part).despawn());
    }

    for index in (memory.cards.len()..memory.list.len()).take(BATCH) {
        let top = memory.cards.last().map_or(0.0, |card| card.top + card.height + GAP);
        let row = memory.cards.iter().filter(|card| card.row.is_some()).count();
        memory.cards.push(card(&mut kit.commands, &glass, &memory.layers, plate, &memory.list[index], top, row));
    }

    let focused = sheet.part == Part::Shops && !app.menu;
    let selected = memory.cards.iter().find(|card| card.row == Some(sheet.row));
    let (goal, high) = selected.map_or((0.0, HEIGHT), |card| (card.top, card.height));
    let end = memory.cards.last().map_or(0.0, |card| card.top + card.height) - (bottom - TOP);
    // The previous and the next one stay visible, and with the first one everything above it.
    let above = if sheet.row == 0 { 0.0 } else { goal - HEIGHT - GAP };
    let last = memory.cards.iter().filter_map(|card| card.row).next_back() == Some(sheet.row);
    let below = if last { end } else { goal + high + HEIGHT + GAP - (bottom - TOP) };
    let to = memory.scroll.at.clamp(below.min(above), above.max(below)).clamp(0.0, end.max(0.0));
    memory.scroll.follow(to, kit.still.feel(Feel::from(17.0)), dt);
    memory.at.follow(goal, kit.still.feel(Feel::QUICK), dt);
    memory.here.follow(focused as u8 as f32, Feel::QUICK, dt);
    let scroll = memory.scroll.at;

    for card in &mut memory.cards {
        card.come.follow(0.0, kit.still.feel(Feel::NORMAL), dt);
        let y = card.top - scroll;
        let beyond = (TOP + y - bottom + card.height * 0.5).max(-y - card.height * 0.5).max(0.0);
        let come = card.come.at;
        let seen = (1.0 - beyond / BEYOND).clamp(0.0, 1.0) * (1.0 - come / 60.0).clamp(0.0, 1.0);
        let near = 1.0 - ((card.top - memory.at.at).abs() / (HEIGHT + GAP)).min(1.0);
        let under = if card.row.is_some() { near * memory.here.at.clamp(0.0, 1.0) } else { 0.0 };
        let mut press = 1.0;
        if card.row == Some(sheet.row)
            && focused
            && let Some(top) = card.parts.last()
        {
            if sheet.tap {
                kit.tap(*top);
            }
            press = kit.press(*top);
        }
        for (at, part) in card.parts.iter().enumerate() {
            // `Press` changes the last one, and the others follow.
            let size = if at + 1 == card.parts.len() { 1.0 } else { press };
            kit.put(*part, Vec2::new(come, snap(y, layout.unit)), Vec2::splat(size));
            kit.fade(*part, seen);
        }
        if let Some(dark) = card.dark {
            kit.fade(dark, memory.here.at);
        }
        for name in &card.names {
            kit.put(*name, Vec2::new(-REACH * under, 0.0), Vec2::ONE);
        }
    }
    // It extends to the left out of the card.
    let wide = (CARD + REACH * memory.here.at) / (CARD + REACH);
    let at = Vec2::new((CARD + REACH) * (1.0 - wide) / 2.0, snap(memory.at.at - scroll, layout.unit));
    kit.put(plate, at, Vec2::new(wide, 1.0));
    kit.fade(plate, memory.here.at);
}

/// The number of lines for a text at this size. Rather one too many than one too few.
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
        // Text needs a calm background on bright art.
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
    // The width that the price leaves for the name.
    let wide = count(price) as f32 * 16.5;
    let left_by = |wide: f32| CARD - 2.0 * SIDE - 16.0 - wide.max(60.0);
    let beside = left_by(wide + if front > 0.0 { front * 11.5 + 9.0 } else { 0.0 });
    // In long languages "about" goes above the price.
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
    // A long name next to a price in dollars gets smaller letters instead of being cut off.
    let size = if count(&offer.name) as f32 * 15.0 > room && front > 0.0 { 21.0 } else { 25.0 };
    line(commands, left, &crate::words::name(&offer.name), size, 700, ink, room);
    // Three lines need smaller letters, and all of them end before the price.
    let small = if offer.hint.is_empty() { 20.0 } else { 18.0 };
    let mut below = CARD - 2.0 * SIDE - if offer.saving > 0 { 80.0 } else { 60.0 };
    if !offer.note.is_empty() {
        let node = Node { align_items: AlignItems::Center, column_gap: px(5), ..default() };
        let row = commands.spawn((node, Pickable::IGNORE, ChildOf(left))).id();
        // The second of three lines is next to the price, the second of two below it.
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
        let green = if dark { theme::DARK } else { theme::GREEN };
        commands.spawn((label(format!("−{}%", offer.saving), 21.0, 700, green), ChildOf(right)));
    }
    left
}
