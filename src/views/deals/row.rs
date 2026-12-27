//! The row of deals, and the white plate that travels along it.
//!
//! Layers from back to front: glass, light words, the plate, then pictures with dark words that show only on the
//! plate. The last one is a curtain that lets cards fade out before they reach the menu.
use super::{BOTTOM, LEFT, Layout, Screen, saving};
use crate::words::count;
use crate::{
    backdrop::{Glass, INSET},
    input::Click,
    motion::{Feel, Spring, Still, snap},
    parts::{Covered, Fade, Fit, Paint, Picture, Pose, Press, at, filling, label, picture, plate},
    state::{Action, App, market::Label},
    theme::{self, text},
    views::home::words::fit,
};
use bevy::{
    prelude::*,
    text::{LineHeight, Strikethrough},
};
use onlauncher_core::{Deal, meta::money};

const CARD: Vec2 = Vec2::new(392.0, 268.0);
const PITCH: f32 = CARD.x + 24.0;
/// How much taller the selected card is.
const GROW: f32 = 16.0;
const EDGE: f32 = 12.0;
const PICTURE: Vec2 = Vec2::new(CARD.x - 2.0 * EDGE, 182.0);
/// Pictures are pressed together this much, which nobody sees, so that less of the logo on them is cut off.
const SQUEEZE: f32 = 0.95;
/// Widest a picture is kept in memory. The store's are 616 or 460 wide.
const PIXELS: u32 = 616;
const GREEN: Color = Color::srgb(0.373, 0.843, 0.529);
/// Below the edge of the window.
const AWAY: f32 = CARD.y + BOTTOM + GROW;
/// Space above the cards for the plate to give and take.
const ROOM: f32 = 40.0;
/// Cards built in one frame. Drawing new letters takes long, so a whole row at once would show.
const BATCH: usize = 2;

struct Card {
    index: usize,
    /// Store address, to notice another list.
    url: String,
    label: Label,
    glass: Entity,
    light: Entity,
    top: Entity,
    /// Picture and what stands in for it.
    frame: Entity,
    picture: Entity,
    /// Way left to its place when the row comes in, and how visible its words are.
    rise: Spring,
    seen: Spring,
    wait: f32,
}

struct Parts {
    glass: Entity,
    light: Entity,
    plate: Entity,
    top: Entity,
    curtain: Entity,
}

/// Stands in for a card while deals are looked up.
struct Blank {
    nodes: [Entity; 2],
    order: f32,
}

#[derive(Default)]
pub struct Memory {
    size: Vec2,
    root: Option<Entity>,
    parts: Option<Parts>,
    cards: Vec<Card>,
    blanks: Vec<Blank>,
    /// Seconds without deals.
    waited: f32,
    /// The plate counts in cards, the rest in units.
    plate: Spring,
    scroll: Spring,
    goal: f32,
    here: Spring,
    selected: usize,
    /// How the first cards come in, until all of them are there.
    entry: Option<Entry>,
    /// How far the whole row has gone down, from 0 to 1, to make room for covers.
    gone: Spring,
    leaving: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Entry {
    /// From below the window.
    Rise,
    /// Where the stand-ins were.
    Appear,
    /// The window changed its size, so nothing moves.
    Stay,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    glass: Res<Glass>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    app: Res<App>,
    mut layout: ResMut<Layout>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut paints: Query<&mut Paint>,
    mut presses: Query<&mut Press>,
    mut pictures: Query<(&mut ImageNode, &mut Picture)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    let resized = memory.size != layout.screen && memory.root.is_some();
    if memory.size != layout.screen {
        if let Some(root) = memory.root.take() {
            commands.entity(root).despawn();
        }
        *memory = Memory { size: layout.screen, waited: memory.waited, ..default() };
    }
    let root = *memory.root.get_or_insert_with(|| {
        // Cut off at the window, not at the screen.
        let node = at(INSET, INSET, layout.screen.x - 2.0 * INSET, layout.screen.y - 2.0 * INSET);
        commands.spawn((Node { overflow: Overflow::clip(), ..node }, Pickable::IGNORE, ChildOf(screen))).id()
    });
    let top = layout.screen.y - BOTTOM - CARD.y;
    let across = ((layout.screen.x - LEFT) / PITCH).ceil() as usize;

    // Covers take its place.
    let away = app.market.covers();
    if away != memory.leaving && memory.parts.is_some() {
        memory.leaving = away;
        // What falls is no longer the list that a click would count in.
        for card in &memory.cards {
            match away {
                true => _ = commands.entity(card.top).insert(Pickable::IGNORE),
                false => _ = commands.entity(card.top).remove::<Pickable>(),
            }
        }
    }
    memory.gone.follow(away as u8 as f32, still.feel(if away { Feel::from(16.0) } else { Feel::from(12.0) }), dt);
    if let Some(parts) = memory.parts.as_ref().filter(|_| away || memory.gone.at != 0.0) {
        let down = Vec2::new(0.0, snap(AWAY * memory.gone.at.max(0.0), layout.unit));
        for part in [parts.glass, parts.light, parts.top] {
            put(&mut commands, &mut poses, part, Pose { at: down, ..default() });
        }
        if away && memory.gone.at < 0.98 {
            if let Ok(old) = poses.get(parts.plate) {
                let at = Vec2::new(old.at.x, down.y);
                put(&mut commands, &mut poses, parts.plate, Pose { at, ..default() });
            }
            return;
        }
    }
    let count = if away { 0 } else { app.sale().len() };
    if count == 0 {
        for card in memory.cards.drain(..) {
            card.despawn(&mut commands);
        }
        if let Some(parts) = memory.parts.take() {
            for part in [parts.glass, parts.light, parts.plate, parts.top, parts.curtain] {
                commands.entity(part).despawn();
            }
        }
        // Answers from the last hour are there at once, and need no stand-ins.
        memory.waited = if app.deals.is_none() && !away { memory.waited + dt } else { 0.0 };
        if memory.waited > 0.25 && memory.blanks.is_empty() {
            memory.blanks = (0..across).map(|index| blank(&mut commands, &glass, root, index, top)).collect();
        }
        if app.deals.is_some() || away {
            memory.blanks.drain(..).for_each(|blank| blank.despawn(&mut commands));
        }
        let now = time.elapsed_secs();
        for blank in &memory.blanks {
            let light = 0.5 + 0.5 * (now * 2.4 - blank.order * 0.55).sin();
            if let Ok(mut paint) = paints.get_mut(blank.nodes[1]) {
                *paint = Paint(theme::WHITE.with_alpha(if still.0 { 0.006 } else { 0.001 + 0.013 * light * light }));
            }
        }
        return;
    }

    let fresh = memory.parts.is_none();
    if fresh {
        (memory.gone, memory.leaving) = (Spring::rest(0.0), false);
    }
    // Cards take over from the stand-ins where they are.
    let in_place = resized || !memory.blanks.is_empty();
    if fresh {
        memory.blanks.drain(..).for_each(|blank| blank.despawn(&mut commands));
        memory.waited = 0.0;
        memory.parts = Some(spawn(&mut commands, &glass, root, top));
        memory.selected = app.deal;
        memory.plate = Spring::rest(app.deal as f32);
        memory.goal = scrolled(app.deal as f32, 0.0, end(count, layout.screen.x));
        memory.scroll = Spring::rest(memory.goal);
        memory.here = Spring::rest((resized || !in_place && !still.0) as u8 as f32);
        memory.entry = Some(match () {
            _ if resized => Entry::Stay,
            _ if in_place || still.0 => Entry::Appear,
            _ => Entry::Rise,
        });
    }
    let Some(parts) = &memory.parts else { return };

    if memory.selected != app.deal {
        layout.travel = if app.deal > memory.selected { 1.0 } else { -1.0 };
        memory.selected = app.deal;
    }
    // Where the plate and the row are going. A far jump starts close by instead of racing past every card.
    let lean = if app.deal_button { 0.0 } else { app.lean.x };
    let target = (app.deal as f32 + lean).clamp(0.0, (count - 1) as f32);
    let near = across as f32 + 1.0;
    memory.plate.at = memory.plate.at.clamp(target - near, target + near);
    memory.plate.follow(target, still.feel(Feel::QUICK), dt);
    memory.goal = scrolled(target, memory.goal, end(count, layout.screen.x));
    memory.scroll.at = memory.scroll.at.clamp(memory.goal - near * PITCH, memory.goal + near * PITCH);
    memory.scroll.follow(memory.goal, still.feel(Feel::from(17.0)), dt);
    let (plate, scroll) = (memory.plate.at, memory.scroll.at);

    let first = ((scroll / PITCH).floor() - 1.0).max(0.0) as usize;
    let last = (first + across + 3).min(count);
    memory.cards.retain(|card| {
        let stays = (first..last).contains(&card.index)
            && app.sale()[card.index].url == card.url
            && app.deal_label(card.index) == card.label;
        if !stays {
            card.despawn(&mut commands);
        }
        stays
    });
    let missing: Vec<usize> =
        (first..last).filter(|index| !memory.cards.iter().any(|card| card.index == *index)).collect();
    for &index in missing.iter().take(BATCH) {
        let mut card = card(&mut commands, &glass, parts, &app.sale()[index], app.deal_label(index), index);
        if let Some(entry) = memory.entry.filter(|entry| *entry != Entry::Stay) {
            card.wait = (index - first) as f32 * 0.03;
            match entry {
                Entry::Rise => card.rise = Spring::rest(AWAY),
                _ => card.seen = Spring::rest(0.0),
            }
        }
        memory.cards.push(card);
    }
    if missing.len() <= BATCH {
        memory.entry = None;
    }

    let mut give = 1.0;
    let mut plate_rise = 0.0;
    for card in &mut memory.cards {
        card.wait -= dt;
        if card.wait <= 0.0 {
            card.rise.follow(0.0, still.feel(Feel::from(12.0)), dt);
            card.seen.follow(1.0, Feel::NORMAL, dt);
        }
        if card.index == app.deal
            && app.deal_tap
            && let Ok(mut press) = presses.get_mut(card.top)
        {
            press.tap();
        }
        let under = 1.0 - (card.index as f32 - plate).abs().min(1.0);
        let under = under * under * (3.0 - 2.0 * under);
        let press = poses.get(card.top).map_or(1.0, |pose| pose.press);
        if card.index == app.deal {
            (give, plate_rise) = (press, card.rise.at);
        }
        let place = Vec2::new(snap(card.index as f32 * PITCH - scroll, layout.unit), card.rise.at);
        for part in [card.glass, card.light, card.top] {
            // The corners of the plate are rounder, so the glass below it has to stay clear of them.
            let scale = Vec2::splat(if part == card.glass { 1.0 - 0.05 * under } else { 1.0 });
            put(&mut commands, &mut poses, part, Pose { at: place, press, scale, ..default() });
        }
        for part in [card.light, card.top] {
            show(&mut commands, &mut fades, part, card.seen.at);
        }

        // The picture grows upwards and shows more of itself, so nothing in it is stretched.
        let height = PICTURE.y + GROW * under;
        let taller =
            Pose { at: Vec2::new(0.0, -GROW * under / 2.0), scale: Vec2::new(1.0, height / PICTURE.y), ..default() };
        put(&mut commands, &mut poses, card.frame, taller);
        if let Ok((_, mut shown)) = pictures.get_mut(card.picture)
            && let Some(path) = app.sale()[card.index].image.as_ref()
            && shown.path() != Some(path)
        {
            shown.set(Some(path.clone()));
        }
        if let Ok((mut node, _)) = pictures.get_mut(card.picture)
            && let Some(size) = images.get(&node.image).map(|image| image.size_f32())
        {
            let part = Some(crop(size, PICTURE.x / height * SQUEEZE));
            if node.rect.is_some() && node.rect != part {
                node.rect = part;
            }
        }
    }

    memory.here.follow(1.0, Feel::NORMAL, dt);
    let x = snap(plate * PITCH - scroll, layout.unit);
    let speed = memory.plate.speed() * PITCH - memory.scroll.speed();
    // Wider at speed, the way it goes.
    let along = (speed.abs() / 14_000.0).min(0.09);
    let shape = Vec2::new(1.0 + along, 1.0 - along * 0.35) * give;
    put(
        &mut commands,
        &mut poses,
        parts.plate,
        Pose { at: Vec2::new(x, plate_rise + AWAY * memory.gone.at.max(0.0)), scale: shape, ..default() },
    );
    show(&mut commands, &mut fades, parts.plate, memory.here.at);
    layout.middle = Vec2::new(LEFT + x + CARD.x / 2.0, top + (CARD.y - GROW) / 2.0);
}

/// The furthest the row goes: the last card ends as far from the right edge as the first one starts from the left.
fn end(count: usize, width: f32) -> f32 {
    (count as f32 * PITCH - (PITCH - CARD.x) - (width - 2.0 * LEFT)).max(0.0)
}

/// Keeps the selected card first or second, so that there is always one to go back to.
fn scrolled(selected: f32, now: f32, end: f32) -> f32 {
    now.clamp((selected - 1.0) * PITCH, selected * PITCH).clamp(0.0, end)
}

/// Moves a part, also one that was spawned in this frame and can't be found yet.
fn put(commands: &mut Commands, poses: &mut Query<&mut Pose>, part: Entity, pose: Pose) {
    match poses.get_mut(part) {
        Ok(mut old) => _ = old.set_if_neq(pose),
        Err(_) => _ = commands.entity(part).insert(pose),
    }
}

fn show(commands: &mut Commands, fades: &mut Query<&mut Fade>, part: Entity, seen: f32) {
    match fades.get_mut(part) {
        Ok(mut old) => _ = old.set_if_neq(Fade(seen)),
        Err(_) => _ = commands.entity(part).insert(Fade(seen)),
    }
}

fn spawn(commands: &mut Commands, glass: &Glass, root: Entity, top: f32) -> Parts {
    // Everything in here is measured from the first card.
    let layer = || at(LEFT - INSET, top - INSET, CARD.x, CARD.y);
    let back = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    let light = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    let node = at(LEFT - INSET, top - INSET - GROW, CARD.x, CARD.y + GROW);
    let plate = commands.spawn((plate(node, 32.0), Fade(0.0), ChildOf(root))).id();
    let front = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    let node = at(0.0, top - INSET - ROOM, LEFT - INSET, ROOM + CARD.y + 6.0);
    let curtain = commands.spawn((glass.curtain(node), ChildOf(root))).id();
    Parts { glass: back, light, plate, top: front, curtain }
}

fn blank(commands: &mut Commands, glass: &Glass, root: Entity, index: usize, top: f32) -> Blank {
    let place = || Node {
        border_radius: BorderRadius::all(px(26)),
        ..at(LEFT - INSET + index as f32 * PITCH, top - INSET, CARD.x, CARD.y)
    };
    let card = commands.spawn((glass.row_card(place()), ChildOf(root))).id();
    let light = (place(), BackgroundColor(Color::NONE), Paint(Color::NONE), Pickable::IGNORE, ChildOf(root));
    Blank { nodes: [card, commands.spawn(light).id()], order: index as f32 }
}

impl Blank {
    fn despawn(self, commands: &mut Commands) {
        self.nodes.into_iter().for_each(|node| commands.entity(node).despawn());
    }
}

impl Card {
    fn despawn(&self, commands: &mut Commands) {
        [self.glass, self.light, self.top].into_iter().for_each(|node| commands.entity(node).despawn());
    }
}

fn card(commands: &mut Commands, glass: &Glass, parts: &Parts, deal: &Deal, label: Label, index: usize) -> Card {
    let whole = || at(0.0, 0.0, CARD.x, CARD.y);
    let node = Node { border_radius: BorderRadius::all(px(26)), ..whole() };
    let back = commands.spawn((glass.row_card(node), ChildOf(parts.glass))).id();
    let light = commands
        .spawn((whole(), Pose::default(), Pickable::IGNORE, ChildOf(parts.light)))
        .with_children(|card| prices(card, deal, &label, false))
        .id();

    let top = commands.spawn((whole(), Press::default(), Click(Action::Pick(index)), ChildOf(parts.top))).id();
    let round = || BorderRadius::all(px(18));
    let node = Node {
        border_radius: round(),
        padding: px(22).all(),
        align_items: AlignItems::FlexEnd,
        ..at(EDGE, EDGE, PICTURE.x, PICTURE.y)
    };
    let tint = theme::tint(&deal.title).mix(&theme::DARK, 0.45);
    let frame = commands
        .spawn((node, BackgroundColor(Color::NONE), Paint(tint), Pose::default(), Pickable::IGNORE, ChildOf(top)))
        .with_children(|frame| {
            if deal.image.is_some() {
                return;
            }
            let (name, size) = fit(&crate::words::name(&deal.title), PICTURE.x - 44.0, &[(34.0, 2), (26.0, 3)]);
            frame.spawn((text(name, size, 700, Color::NONE), LineHeight::RelativeToFont(1.1), Paint(theme::WHITE)));
        })
        .id();
    let node = Node { border_radius: round(), left: px(0), top: px(0), ..filling() };
    let shown = picture(deal.image.clone(), PIXELS, Fit::Cover(PICTURE.x / PICTURE.y), node);
    let picture = commands.spawn((shown, ChildOf(frame))).id();
    commands
        .spawn((Node { overflow: Overflow::clip(), ..filling() }, Covered(parts.plate), Pickable::IGNORE, ChildOf(top)))
        .with_children(|card| prices(card, deal, &label, true));
    Card {
        index,
        url: deal.url.clone(),
        label,
        glass: back,
        light,
        top,
        frame,
        picture,
        rise: Spring::rest(0.0),
        seen: Spring::rest(1.0),
        wait: 0.0,
    }
}

/// The line below the picture, once for the glass and once for the plate.
fn prices(card: &mut ChildSpawnerCommands, deal: &Deal, about: &Label, dark: bool) {
    let node = Node {
        padding: px(6).top(),
        column_gap: px(14),
        align_items: AlignItems::Center,
        ..at(EDGE + 10.0, EDGE + PICTURE.y, PICTURE.x - 20.0, 62.0)
    };
    let (ink, green) = if dark { (theme::DARK, theme::DARK) } else { (theme::WHITE, GREEN) };
    let (now, before) = (money(deal.price, &deal.currency), money(deal.normal_price, &deal.currency));
    card.spawn((node, Pickable::IGNORE)).with_children(|line| {
        let room = count(&now) + count(&before) < 19;
        if !about.note.is_empty() {
            line.spawn(label(about.price.clone().unwrap_or(now), 28.0, 700, ink));
            line.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
            line.spawn(label(about.note.as_str(), 23.0, 600, ink.with_alpha(if dark { 0.85 } else { 0.72 })));
            return;
        }
        line.spawn(label(now, 28.0, 700, ink));
        let Some(saving) = saving(deal) else { return };
        let faint = ink.with_alpha(if dark { 0.75 } else { 0.6 });
        if deal.us_only {
            // Nobody should take a price from another country for their own.
            line.spawn(label("US price", 21.0, 600, faint));
        } else if room {
            line.spawn((label(before, 21.0, 500, faint), Strikethrough));
        }
        line.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
        line.spawn(label(saving, 25.0, 700, green));
    });
}

/// The largest part of a picture, cut from its middle, that has the wanted shape.
fn crop(size: Vec2, shape: f32) -> Rect {
    let part = Vec2::new(size.x.min(size.y * shape), size.y.min(size.x / shape));
    Rect::from_center_size(size / 2.0, part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_card_is_first_or_second_until_the_end() {
        for width in [1500.0, 1920.0, 2580.0] {
            let end = end(24, width);
            let mut at = 0.0;
            for selected in (0..24).chain((0..24).rev()) {
                at = scrolled(selected as f32, at, end);
                let left = selected as f32 * PITCH - at;
                assert!(left >= -0.01 && left + CARD.x <= width - 2.0 * LEFT + 0.01, "{selected} at {left} of {width}");
                assert!(left < PITCH + 0.01 || at == end);
            }
            assert_eq!(at, 0.0);
        }
        assert_eq!(end(2, 2580.0), 0.0);
        assert_eq!(scrolled(1.0, 0.0, 0.0), 0.0);
    }

    #[test]
    fn a_growing_picture_keeps_its_shape() {
        let size = Vec2::new(616.0, 353.0);
        for height in [PICTURE.y, PICTURE.y + GROW] {
            let part = crop(size, PICTURE.x / height);
            assert!((part.width() / part.height() - PICTURE.x / height).abs() < 0.001);
            assert_eq!(part.center(), size / 2.0);
        }
    }
}
