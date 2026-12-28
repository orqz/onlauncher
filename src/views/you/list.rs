//! The games of a period or a day with their time played.
use super::{Layout, root};
use crate::{
    backdrop::{Glass, Pane, Stage, YOUR_PANE},
    input::Click,
    motion::{Feel, Spring},
    parts::{Fade, Picture, at},
    state::{Action, App},
    views::{
        Screen, Slide,
        kit::Kit,
        list::{self, CARD, Card, OUT, PITCH, Travel},
    },
    you::{self, Item, Part},
};
use bevy::prelude::*;

const ROWS: usize = 5;
const HEIGHT: f32 = list::height(ROWS);
/// Cards fade out over this distance beyond the ends of the list.
const BEYOND: f32 = 24.0;
/// The distance that rows come from.
const TRAVEL: f32 = 90.0;
/// New rows per frame.
const AT_ONCE: usize = 2;

struct Row {
    id: String,
    seconds: u64,
    index: usize,
    card: Card,
    cover: Entity,
    /// The parents of the tag, light and dark.
    heads: [Entity; 2],
    /// Remaining distance to its place after the list was sorted again.
    slip: Spring,
    aside: Spring,
    seen: Spring,
    wait: f32,
    leaving: bool,
}

struct Parts {
    root: Entity,
    layers: [Entity; 3],
    plate: Entity,
}

#[derive(Default)]
pub struct Memory {
    made_for: Option<(Layout, u32)>,
    parts: Option<Parts>,
    rows: Vec<Row>,
    travel: Travel,
    /// Short lists are centred.
    lift: Spring,
    here: Spring,
}

pub fn update(
    layout: Res<Layout>,
    glass: Res<Glass>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut app: ResMut<App>,
    mut stage: ResMut<Stage>,
    mut pictures: Query<&mut Picture>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some(screen) = root(&screens) else { return };
    let slide =
        screens.iter().find(|(_, screen, _)| **screen == Screen::You).map_or(Vec2::ZERO, |(.., slide)| slide.place());
    let made_for = Some((*layout, app.you.visits));
    let shelf = app.you.is_shelf();
    if memory.made_for != made_for {
        if let Some(old) = memory.parts.take() {
            kit.commands.entity(old.root).despawn();
        }
        *memory = Memory { made_for, parts: Some(spawn(&mut kit.commands, screen, &layout)), ..default() };
        memory.lift = Spring::rest(lift(if shelf { 0 } else { app.you.items.len() }));
    }
    let Some(parts) = &memory.parts else { return };
    // On a shelf the same items are a row of covers instead.
    let items: &[Item] = if shelf { &[] } else { &app.you.items };
    let count = items.len();
    let selected = app.you.selected.min(count.saturating_sub(1));

    if count > 0
        && let Some(way) = memory.travel.select(selected)
    {
        stage.travel = way;
    }
    memory.travel.follow(&kit, if app.you.part == Part::Games { app.lean.y } else { 0.0 }, count, ROWS);
    if count > 0 {
        memory.lift.follow(lift(count), kit.still.feel(Feel::NORMAL), dt);
    }
    // It leaves together with its text.
    let feel = if count > 0 { Feel::QUICK } else { Feel::GONE };
    memory.here.follow((count > 0) as u8 as f32, feel, dt);
    let lift = memory.lift.at;

    for row in &mut memory.rows {
        match items.iter().position(|item| item.id == row.id) {
            Some(index) => {
                if index != row.index {
                    row.slip.at += (row.index as f32 - index as f32) * PITCH;
                    row.index = index;
                    kit.commands.entity(row.card.top).insert(Click(Action::Pick(index)));
                }
                row.leaving = false;
                if row.seconds != items[index].seconds {
                    row.seconds = items[index].seconds;
                    put_tags(&mut kit.commands, row.heads, row.seconds);
                }
            }
            None => row.leaving = true,
        }
    }
    let range = memory.travel.near(count, ROWS);
    memory.rows.retain(|row| {
        let near = range.contains(&row.index) || row.slip.at.abs() > 1.0;
        let stays = if row.leaving { row.seen.at > 0.01 } else { near };
        if !stays {
            row.card.despawn(&mut kit.commands);
        }
        stays
    });
    let mut made = 0;
    for (index, item) in items.iter().enumerate().take(range.end).skip(range.start) {
        if made == AT_ONCE {
            break;
        }
        if memory.rows.iter().any(|row| row.id == item.id) {
            continue;
        }
        let mut new = row(&mut kit.commands, &glass, parts, &layout, item, index);
        // Rows that appear by scrolling are beyond the end, where they are still invisible.
        new.aside = Spring::rest(if kit.still.0 { 0.0 } else { TRAVEL });
        new.wait = made as f32 * 0.02;
        memory.rows.push(new);
        made += 1;
    }

    let corner = Vec2::new(layout.list, top(&layout)) + slide;
    let mut give = 1.0;
    let mut plate_aside = 0.0;
    for row in &mut memory.rows {
        row.wait -= dt;
        if row.wait <= 0.0 {
            row.aside.follow(if row.leaving { TRAVEL } else { 0.0 }, kit.still.feel(Feel::NORMAL), dt);
            row.slip.follow(0.0, kit.still.feel(Feel::NORMAL), dt);
            let feel = if row.leaving { Feel::GONE } else { Feel::NORMAL };
            row.seen.follow(!row.leaving as u8 as f32, feel, dt);
        }
        if let Some(game) = items.get(row.index).filter(|_| !row.leaving).and_then(|item| app.games.get(item.game?))
            && let Ok(mut picture) = pictures.get_mut(row.cover)
        {
            let path = app.tile(game);
            if picture.path() != path.as_ref() {
                picture.set(path);
            }
        }
        let mut place = memory.travel.place(row.index, lift + row.slip.at, layout.unit);
        place.x = row.aside.at + if row.leaving { 0.0 } else { place.x };
        // The text of the selected game shrinks together with the plate.
        let mut size = 1.0;
        if row.index == selected && !row.leaving {
            (give, plate_aside) = (kit.press(row.card.top), row.aside.at);
            size = kit.press(parts.plate);
        }
        row.card.put(&mut kit, place, size);
        row.card.fade(&mut kit, row.seen.at.clamp(0.0, 1.0) * list::seen(place.y, ROWS));
    }

    let here = memory.here.at.clamp(0.0, 1.0);
    if app.bypass_change_detection().you.tap && !shelf {
        app.bypass_change_detection().you.tap = false;
        kit.tap(parts.plate);
    }
    let (y, shape) = memory.travel.plate(lift, layout.unit);
    let place = Vec2::new(plate_aside - OUT, y);
    kit.put(parts.plate, place, shape * give);
    kit.fade(parts.plate, here);
    let seen = screens.iter().find(|(_, screen, _)| **screen == Screen::You).map_or(0.0, |(.., slide)| slide.seen());
    stage.panes[YOUR_PANE] = Pane { seen: seen * here, list: Vec2::new(corner.y, corner.y + HEIGHT), fade: BEYOND };
    if Screen::of(&app) == Screen::You && count > 0 {
        stage.origin = corner + place + Vec2::new(layout.width + OUT, CARD) / 2.0;
    }
}

fn top(layout: &Layout) -> f32 {
    (layout.screen.y - HEIGHT) / 2.0
}

fn lift(count: usize) -> f32 {
    ROWS.saturating_sub(count.max(1)) as f32 * PITCH / 2.0
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let root =
        commands.spawn((at(layout.list, top(layout), layout.width, HEIGHT), Pickable::IGNORE, ChildOf(screen))).id();
    let (layers, plate) = list::layers(commands, root, layout.width, ROWS);
    commands.entity(plate).insert(Fade(0.0));
    Parts { root, layers, plate }
}

fn put_tags(commands: &mut Commands, heads: [Entity; 2], seconds: u64) {
    for (head, dark) in heads.into_iter().zip([false, true]) {
        list::put_tag(commands, head, Some(&you::time(seconds)), dark);
    }
}

fn row(commands: &mut Commands, glass: &Glass, parts: &Parts, layout: &Layout, item: &Item, index: usize) -> Row {
    let back = glass.pane(YOUR_PANE, list::node(layout.width));
    let card = Card::new(commands, back, parts.layers, parts.plate, layout.width, index);
    let heads = list::words(commands, card, layout.width, &item.title, Some(&you::time(item.seconds)));
    let [cover, _] = list::cover(commands, card, &item.title);
    Row {
        id: item.id.clone(),
        seconds: item.seconds,
        index,
        card,
        cover,
        heads,
        slip: Spring::rest(0.0),
        aside: Spring::rest(0.0),
        seen: Spring::rest(0.0),
        wait: 0.0,
        leaving: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_lists_stand_in_the_middle() {
        assert_eq!((lift(5), lift(9), lift(1)), (0.0, 0.0, 2.0 * PITCH));
    }
}
