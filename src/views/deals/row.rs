//! The row of deals, and the white plate that moves along it.
//!
//! Layers from back to front: glass, light text, the plate, then pictures with dark text that is only visible on the
//! plate. On top is a curtain where cards fade out before they reach the menu.
use super::{BOTTOM, LEFT, Layout, Screen, saving};
use crate::{
    backdrop::{Glass, INSET},
    input::Click,
    motion::{Feel, Spring, smooth, snap},
    parts::{Covered, Fade, Fit, Paint, Picture, Pose, Press, at, crop, filling, fit, label, picture, plate},
    state::{Action, App, market::Label},
    theme::{self, text},
    views::kit::Kit,
    words::count,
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
/// Pictures are squeezed this much, which is not noticeable, so that less of the logo on them is cut off.
const SQUEEZE: f32 = 0.95;
/// The largest width of a picture in memory. The store's are 616 or 460 wide.
const PIXELS: u32 = 616;
/// Below the edge of the window.
const AWAY: f32 = CARD.y + BOTTOM + GROW;
/// Space above the cards for the overshoot of the plate.
const ROOM: f32 = 40.0;
/// Cards built in one frame. Drawing new letters takes long, so a whole row at once would drop frames.
const BATCH: usize = 2;

struct Card {
    index: usize,
    /// Address in the store, to notice another list.
    url: String,
    label: Label,
    glass: Entity,
    light: Entity,
    top: Entity,
    /// The picture and its replacement.
    frame: Entity,
    picture: Entity,
    /// Remaining distance when the row comes in, and the opacity of its text.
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

/// A placeholder for a card while deals are loading.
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
    /// The plate is measured in cards, the rest in units.
    plate: Spring,
    scroll: Spring,
    goal: f32,
    here: Spring,
    selected: usize,
    /// The animation of the first cards, until all of them are there.
    entry: Option<Entry>,
    /// How far the whole row has moved down, from 0 to 1, to make room for covers.
    gone: Spring,
    leaving: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Entry {
    /// From below the window.
    Rise,
    /// In place of the placeholders.
    Appear,
    /// The size of the window changed, so nothing moves.
    Stay,
}

pub fn update(
    glass: Res<Glass>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    app: Res<App>,
    mut layout: ResMut<Layout>,
    mut pictures: Query<(&mut ImageNode, &mut Picture)>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    let resized = memory.size != layout.screen && memory.root.is_some();
    if memory.size != layout.screen {
        if let Some(root) = memory.root.take() {
            kit.commands.entity(root).despawn();
        }
        *memory = Memory { size: layout.screen, waited: memory.waited, ..default() };
    }
    let root = *memory.root.get_or_insert_with(|| {
        // Clipped at the window, not at the screen.
        let node = at(INSET, INSET, layout.screen.x - 2.0 * INSET, layout.screen.y - 2.0 * INSET);
        kit.commands.spawn((Node { overflow: Overflow::clip(), ..node }, Pickable::IGNORE, ChildOf(screen))).id()
    });
    let top = layout.screen.y - BOTTOM - CARD.y;
    let across = ((layout.screen.x - LEFT) / PITCH).ceil() as usize;

    // The grid of covers replaces it.
    let away = app.market.covers();
    if away != memory.leaving && memory.parts.is_some() {
        memory.leaving = away;
        // Cards that leave are no longer part of the list, so they can't be clicked.
        for card in &memory.cards {
            match away {
                true => _ = kit.commands.entity(card.top).insert(Pickable::IGNORE),
                false => _ = kit.commands.entity(card.top).remove::<Pickable>(),
            }
        }
    }
    memory.gone.follow(away as u8 as f32, kit.still.feel(if away { Feel::from(16.0) } else { Feel::from(12.0) }), dt);
    if let Some(parts) = memory.parts.as_ref().filter(|_| away || memory.gone.at != 0.0) {
        let down = Vec2::new(0.0, snap(AWAY * memory.gone.at.max(0.0), layout.unit));
        for part in [parts.glass, parts.light, parts.top] {
            kit.put(part, down, Vec2::ONE);
        }
        if away && memory.gone.at < 0.98 {
            if let Ok(old) = kit.poses.get(parts.plate) {
                let at = Vec2::new(old.at.x, down.y);
                kit.put(parts.plate, at, Vec2::ONE);
            }
            return;
        }
    }
    let count = if away { 0 } else { app.sale().len() };
    if count == 0 {
        for card in memory.cards.drain(..) {
            card.despawn(&mut kit.commands);
        }
        if let Some(parts) = memory.parts.take() {
            for part in [parts.glass, parts.light, parts.plate, parts.top, parts.curtain] {
                kit.commands.entity(part).despawn();
            }
        }
        // Deals from the last hour are there at once, and need no placeholders.
        memory.waited = if app.deals.is_none() && !away { memory.waited + dt } else { 0.0 };
        if memory.waited > 0.25 && memory.blanks.is_empty() {
            memory.blanks = (0..across).map(|index| blank(&mut kit.commands, &glass, root, index, top)).collect();
        }
        if app.deals.is_some() || away {
            memory.blanks.drain(..).for_each(|blank| blank.despawn(&mut kit.commands));
        }
        let now = kit.time.elapsed_secs();
        for blank in &memory.blanks {
            let light = 0.5 + 0.5 * (now * 2.4 - blank.order * 0.55).sin();
            let light = if kit.still.0 { 0.006 } else { 0.001 + 0.013 * light * light };
            kit.paint(blank.nodes[1], theme::WHITE.with_alpha(light));
        }
        return;
    }

    let fresh = memory.parts.is_none();
    if fresh {
        (memory.gone, memory.leaving) = (Spring::rest(0.0), false);
    }
    // Cards appear in place of the placeholders.
    let in_place = resized || !memory.blanks.is_empty();
    if fresh {
        memory.blanks.drain(..).for_each(|blank| blank.despawn(&mut kit.commands));
        memory.waited = 0.0;
        memory.parts = Some(spawn(&mut kit.commands, &glass, root, top));
        memory.selected = app.deal;
        memory.plate = Spring::rest(app.deal as f32);
        memory.goal = scrolled(app.deal as f32, 0.0, end(count, layout.screen.x));
        memory.scroll = Spring::rest(memory.goal);
        memory.here = Spring::rest((resized || !in_place && !kit.still.0) as u8 as f32);
        memory.entry = Some(match () {
            _ if resized => Entry::Stay,
            _ if in_place || kit.still.0 => Entry::Appear,
            _ => Entry::Rise,
        });
    }
    let Some(parts) = &memory.parts else { return };

    if memory.selected != app.deal {
        layout.travel = if app.deal > memory.selected { 1.0 } else { -1.0 };
        memory.selected = app.deal;
    }
    // The targets of the plate and the row. A far jump starts close to its target instead of passing every card.
    let lean = if app.deal_button { 0.0 } else { app.lean.x };
    let target = (app.deal as f32 + lean).clamp(0.0, (count - 1) as f32);
    let near = across as f32 + 1.0;
    memory.plate.at = memory.plate.at.clamp(target - near, target + near);
    memory.plate.follow(target, kit.still.feel(Feel::QUICK), dt);
    memory.goal = scrolled(target, memory.goal, end(count, layout.screen.x));
    memory.scroll.at = memory.scroll.at.clamp(memory.goal - near * PITCH, memory.goal + near * PITCH);
    memory.scroll.follow(memory.goal, kit.still.feel(Feel::from(17.0)), dt);
    let (plate, scroll) = (memory.plate.at, memory.scroll.at);

    let first = ((scroll / PITCH).floor() - 1.0).max(0.0) as usize;
    let last = (first + across + 3).min(count);
    memory.cards.retain(|card| {
        let stays = (first..last).contains(&card.index)
            && app.sale()[card.index].url == card.url
            && app.deal_label(card.index) == card.label;
        if !stays {
            card.despawn(&mut kit.commands);
        }
        stays
    });
    let missing: Vec<usize> =
        (first..last).filter(|index| !memory.cards.iter().any(|card| card.index == *index)).collect();
    for &index in missing.iter().take(BATCH) {
        let mut card = card(&mut kit.commands, &glass, parts, &app.sale()[index], app.deal_label(index), index);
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
            card.rise.follow(0.0, kit.still.feel(Feel::from(12.0)), dt);
            card.seen.follow(1.0, Feel::NORMAL, dt);
        }
        if card.index == app.deal && app.deal_tap {
            kit.tap(card.top);
        }
        let under = smooth(1.0 - (card.index as f32 - plate).abs());
        let press = kit.press(card.top);
        if card.index == app.deal {
            (give, plate_rise) = (press, card.rise.at);
        }
        let place = Vec2::new(snap(card.index as f32 * PITCH - scroll, layout.unit), card.rise.at);
        // The corners of the plate are rounder, so the glass below it has to be smaller.
        kit.put(card.glass, place, Vec2::splat(press * (1.0 - 0.05 * under)));
        kit.put(card.light, place, Vec2::splat(press));
        kit.put(card.top, place, Vec2::ONE);
        for part in [card.light, card.top] {
            kit.fade(part, card.seen.at);
        }

        // The picture grows upwards and shows more of itself, so nothing in it is stretched.
        let height = PICTURE.y + GROW * under;
        kit.put(card.frame, Vec2::new(0.0, -GROW * under / 2.0), Vec2::new(1.0, height / PICTURE.y));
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
    // Stretched in the direction of movement at high speed.
    let along = (speed.abs() / 14_000.0).min(0.09);
    let shape = Vec2::new(1.0 + along, 1.0 - along * 0.35) * give;
    kit.put(parts.plate, Vec2::new(x, plate_rise + AWAY * memory.gone.at.max(0.0)), shape);
    kit.fade(parts.plate, memory.here.at);
    layout.middle = Vec2::new(LEFT + x + CARD.x / 2.0, top + (CARD.y - GROW) / 2.0);
}

/// The largest scroll distance: the last card ends as far from the right edge as the first one starts from the left.
fn end(count: usize, width: f32) -> f32 {
    (count as f32 * PITCH - (PITCH - CARD.x) - (width - 2.0 * LEFT)).max(0.0)
}

/// Keeps the selected card first or second, so that the previous one is visible.
fn scrolled(selected: f32, now: f32, end: f32) -> f32 {
    now.clamp((selected - 1.0) * PITCH, selected * PITCH).clamp(0.0, end)
}

fn spawn(commands: &mut Commands, glass: &Glass, root: Entity, top: f32) -> Parts {
    // All positions in here are relative to the first card.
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
    let (ink, green) = if dark { (theme::DARK, theme::DARK) } else { (theme::WHITE, theme::GREEN) };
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
            // A price from another country must be marked as such.
            line.spawn(label("US price", 21.0, 600, faint));
        } else if room {
            line.spawn((label(before, 21.0, 500, faint), Strikethrough));
        }
        line.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
        line.spawn(label(saving, 25.0, 700, green));
    });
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
}
