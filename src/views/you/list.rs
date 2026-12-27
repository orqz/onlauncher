//! The games of a period or a day with the time that went into them, and the white plate that travels between them.
//! It looks and moves like the list on the home screen.
use super::{Layout, OUT, fade, root};
use crate::{
    backdrop::{Glass, Pane, Stage, YOUR_PANE},
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{Covered, Fade, Fit, Paint, Picture, Pose, Press, at, filling, label, picture, plate, tag},
    state::{Action, App},
    theme,
    views::{Screen, Slide, home, parts::Cut},
    you::{self, Item, Part},
};
use bevy::prelude::*;

const CARD: f32 = 116.0;
const PITCH: f32 = CARD + 14.0;
const ROWS: usize = 5;
const HEIGHT: f32 = ROWS as f32 * PITCH - 14.0;
const COVER: Vec2 = Vec2::new(76.0, 92.0);
/// Over how many units cards fade out beyond the ends of the list.
const BEYOND: f32 = 24.0;
/// The way rows come from.
const TRAVEL: f32 = 90.0;
/// New rows in one frame.
const AT_ONCE: usize = 2;

struct Row {
    id: String,
    seconds: u64,
    index: usize,
    glass: Entity,
    light: Entity,
    top: Entity,
    cover: Entity,
    /// Hold the tag, once light and once dark.
    heads: [Entity; 2],
    /// Way left to its place after the list was rearranged.
    slip: Spring,
    aside: Spring,
    seen: Spring,
    wait: f32,
    leaving: bool,
}

impl Row {
    fn parts(&self) -> [Entity; 3] {
        [self.glass, self.light, self.top]
    }
}

struct Parts {
    root: Entity,
    /// Glass, light words, and covers with dark words. The plate lies between the last two.
    layers: [Entity; 3],
    plate: Entity,
}

#[derive(Default)]
pub struct Memory {
    made_for: Option<(Layout, u32)>,
    parts: Option<Parts>,
    rows: Vec<Row>,
    /// Counted in rows.
    plate: Spring,
    scroll: Spring,
    goal: f32,
    selected: usize,
    /// Short lists stand in the middle.
    lift: Spring,
    here: Spring,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<Layout>,
    glass: Res<Glass>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut app: ResMut<App>,
    mut stage: ResMut<Stage>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut presses: Query<&mut Press>,
    mut pictures: Query<&mut Picture>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some(screen) = root(&screens) else { return };
    let slide =
        screens.iter().find(|(_, screen, _)| **screen == Screen::You).map_or(Vec2::ZERO, |(.., slide)| slide.place());
    let made_for = Some((*layout, app.you.visits));
    let shelf = app.you.is_shelf();
    if memory.made_for != made_for {
        if let Some(old) = memory.parts.take() {
            commands.entity(old.root).despawn();
        }
        *memory = Memory { made_for, parts: Some(spawn(&mut commands, screen, &layout)), ..default() };
        memory.lift = Spring::rest(lift(if shelf { 0 } else { app.you.items.len() }));
    }
    let Some(parts) = &memory.parts else { return };
    // On a shelf the same items stand in a row of covers instead.
    let items: &[Item] = if shelf { &[] } else { &app.you.items };
    let count = items.len();
    let selected = app.you.selected.min(count.saturating_sub(1));

    if selected != memory.selected && count > 0 {
        stage.travel = Vec2::new(0.0, if selected > memory.selected { 1.0 } else { -1.0 });
        memory.selected = selected;
    }
    let lean = if app.you.part == Part::Games { app.lean.y } else { 0.0 };
    let target = (selected as f32 + lean).clamp(0.0, count.saturating_sub(1) as f32);
    let near = ROWS as f32 + 2.0;
    memory.plate.at = memory.plate.at.clamp(target - near, target + near);
    memory.plate.follow(target, still.feel(Feel::QUICK), dt);
    memory.goal = scrolled(target, memory.goal, count);
    memory.scroll.at = memory.scroll.at.clamp(memory.goal - near, memory.goal + near);
    memory.scroll.follow(memory.goal, still.feel(Feel::from(17.0)), dt);
    if count > 0 {
        memory.lift.follow(lift(count), still.feel(Feel::NORMAL), dt);
    }
    // It leaves together with its words.
    let feel = if count > 0 { Feel::QUICK } else { Feel::GONE };
    memory.here.follow((count > 0) as u8 as f32, feel, dt);
    let (plate, scroll, lift) = (memory.plate.at, memory.scroll.at, memory.lift.at);

    for row in &mut memory.rows {
        match items.iter().position(|item| item.id == row.id) {
            Some(index) => {
                if index != row.index {
                    row.slip.at += (row.index as f32 - index as f32) * PITCH;
                    row.index = index;
                    commands.entity(row.top).insert(Click(Action::Pick(index)));
                }
                row.leaving = false;
                if row.seconds != items[index].seconds {
                    row.seconds = items[index].seconds;
                    put_tags(&mut commands, row.heads, row.seconds);
                }
            }
            None => row.leaving = true,
        }
    }
    // Keeps the rows that can be seen, and a spare one at each end.
    let first = (scroll.floor() - 1.0).max(0.0) as usize;
    let end = (scroll.ceil().max(0.0) as usize + ROWS + 1).min(count);
    memory.rows.retain(|row| {
        let near = (first..end).contains(&row.index) || row.slip.at.abs() > 1.0;
        let stays = if row.leaving { row.seen.at > 0.01 } else { near };
        if !stays {
            row.parts().into_iter().for_each(|part| commands.entity(part).despawn());
        }
        stays
    });
    let mut made = 0;
    for (index, item) in items.iter().enumerate().take(end).skip(first) {
        if made == AT_ONCE {
            break;
        }
        if memory.rows.iter().any(|row| row.id == item.id) {
            continue;
        }
        let mut new = row(&mut commands, &glass, parts, &layout, item, index);
        // Those that come from scrolling are beyond the end, where nothing is seen of them yet.
        new.aside = Spring::rest(if still.0 { 0.0 } else { TRAVEL });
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
            row.aside.follow(if row.leaving { TRAVEL } else { 0.0 }, still.feel(Feel::NORMAL), dt);
            row.slip.follow(0.0, still.feel(Feel::NORMAL), dt);
            let feel = if row.leaving { Feel::GONE } else { Feel::NORMAL };
            row.seen.follow(!row.leaving as u8 as f32, feel, dt);
        }
        if let Some(game) = items.get(row.index).filter(|_| !row.leaving).and_then(|item| app.games.get(item.game?))
            && let Ok(mut picture) = pictures.get_mut(row.cover)
        {
            let path = app.cover(game);
            if picture.path() != path.as_ref() {
                picture.set(path);
            }
        }
        // Rows give way to the plate: the one below it slides out, the others move up and down a little.
        let from_plate = row.index as f32 - plate;
        let under = if row.leaving { 0.0 } else { 1.0 - from_plate.abs().min(1.0) };
        let under = under * under * (3.0 - 2.0 * under);
        let room = 7.0 * (from_plate.clamp(-1.0, 1.0) * std::f32::consts::PI).sin();
        let y = lift + (row.index as f32 - scroll) * PITCH + row.slip.at;
        let place = Vec2::new(row.aside.at - OUT * under, snap(y, layout.unit) + room);
        // The words of the selected game give way together with the plate.
        let mut size = 1.0;
        if row.index == selected && !row.leaving {
            (give, plate_aside) = (poses.get(row.top).map_or(1.0, |pose| pose.press), row.aside.at);
            size = poses.get(parts.plate).map_or(1.0, |pose| pose.press);
        }
        home::put(&mut commands, &mut poses, row.top, place, Vec2::splat(size));
        let press = poses.get(row.top).map_or(1.0, |pose| pose.press);
        for part in [row.glass, row.light] {
            home::put(&mut commands, &mut poses, part, place, Vec2::splat(size * press));
        }
        // Words go before the row is past the end of the list. The glass fades in the shader.
        let beyond = (-place.y).max(place.y + CARD - HEIGHT).max(0.0);
        let shown = row.seen.at.clamp(0.0, 1.0) * (1.0 - (beyond - 8.0).max(0.0) / 70.0).clamp(0.0, 1.0);
        fade(&mut commands, &mut fades, row.light, shown);
        fade(&mut commands, &mut fades, row.top, shown);
    }

    let here = memory.here.at.clamp(0.0, 1.0);
    if app.bypass_change_detection().you.tap && !shelf {
        app.bypass_change_detection().you.tap = false;
        if let Ok(mut press) = presses.get_mut(parts.plate) {
            press.tap();
        }
    }
    let y = snap(lift + (plate - scroll) * PITCH, layout.unit);
    let speed = (memory.plate.speed() - memory.scroll.speed()) * PITCH;
    let place = Vec2::new(plate_aside - OUT, y);
    home::put(&mut commands, &mut poses, parts.plate, place, stretch(speed) * give);
    fade(&mut commands, &mut fades, parts.plate, here);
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

/// The first row to show, so that the selected one is never at the very end unless the list ends there.
fn scrolled(selected: f32, now: f32, count: usize) -> f32 {
    let most = count.saturating_sub(ROWS) as f32;
    now.clamp(selected - (ROWS as f32 - 2.0), selected - 1.0).clamp(0.0, most)
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let layer = || at(0.0, 0.0, layout.width, HEIGHT);
    let root =
        commands.spawn((at(layout.list, top(layout), layout.width, HEIGHT), Pickable::IGNORE, ChildOf(screen))).id();
    let [glass, light] = std::array::from_fn(|_| commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id());
    let plate = plate(at(0.0, 0.0, layout.width + OUT, CARD), 26.0);
    let plate = commands.spawn((plate, Fade(0.0), ChildOf(root))).id();
    let top = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    Parts { root, layers: [glass, light, top], plate }
}

fn put_tags(commands: &mut Commands, heads: [Entity; 2], seconds: u64) {
    let colors = [(theme::SOFT, theme::OUTLINE_SOFT), (theme::DARK, theme::OUTLINE_DARK)];
    for (head, (color, outline)) in heads.into_iter().zip(colors) {
        commands.entity(head).despawn_related::<Children>();
        commands.spawn((tag(you::time(seconds), 17.0, color, outline), ChildOf(head)));
    }
}

/// One copy of the words. Returns where the tag goes.
fn words(commands: &mut Commands, parent: Entity, layout: &Layout, title: &str, dark: bool) -> Entity {
    let left = 12.0 + COVER.x + 20.0;
    let column = Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: px(6),
        overflow: Overflow::clip(),
        ..at(left, 0.0, layout.width - left - 20.0, CARD)
    };
    let column = commands.spawn((column, Pickable::IGNORE, ChildOf(parent))).id();
    let head = commands.spawn((Node { flex_shrink: 0.0, ..default() }, Pickable::IGNORE, ChildOf(column))).id();
    // Dark letters on white look thinner than white ones on dark.
    let (color, weight) = if dark { (theme::DARK, 700) } else { (theme::WHITE, 600) };
    let title = crate::words::name(title);
    commands.spawn((label(title.as_str(), 25.0, weight, color), Cut::new(title), ChildOf(column)));
    head
}

fn row(commands: &mut Commands, glass: &Glass, parts: &Parts, layout: &Layout, item: &Item, index: usize) -> Row {
    let card = || at(0.0, 0.0, layout.width, CARD);
    let [glass_layer, light_layer, top_layer] = parts.layers;
    let node = Node { border_radius: BorderRadius::all(px(26)), ..card() };
    let back = commands.spawn((glass.pane(YOUR_PANE, node), ChildOf(glass_layer))).id();
    let light = commands.spawn((card(), Pose::default(), Fade(0.0), Pickable::IGNORE, ChildOf(light_layer))).id();
    let light_head = words(commands, light, layout, &item.title, false);
    let top =
        commands.spawn((card(), Press::default(), Fade(0.0), Click(Action::Pick(index)), ChildOf(top_layer))).id();
    // Shows through until there is a cover, and for games that have none.
    let round = || BorderRadius::all(px(16));
    let place = Node {
        border_radius: round(),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(12.0, 12.0, COVER.x, COVER.y)
    };
    let letter: String = item.title.chars().take(1).flat_map(char::to_uppercase).collect();
    let cover = picture(None, 200, Fit::Cover(COVER.x / COVER.y), Node { border_radius: round(), ..filling() });
    let cover = commands.spawn(cover).id();
    commands
        .spawn((place, BackgroundColor(Color::NONE), Paint(theme::tint(&item.title)), Pickable::IGNORE, ChildOf(top)))
        .with_child(label(letter, 34.0, 700, theme::SOFT))
        .add_child(cover);
    let clip = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((clip, Covered(parts.plate), Pickable::IGNORE, ChildOf(top))).id();
    let dark_head = words(commands, dark, layout, &item.title, true);
    let heads = [light_head, dark_head];
    put_tags(commands, heads, item.seconds);
    Row {
        id: item.id.clone(),
        seconds: item.seconds,
        index,
        glass: back,
        light,
        top,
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
    fn the_list_scrolls_only_when_it_has_to() {
        assert_eq!(scrolled(4.0, 0.0, 5), 0.0);
        assert_eq!(scrolled(3.0, 0.0, 9), 0.0);
        assert_eq!(scrolled(4.0, 0.0, 9), 1.0);
        assert_eq!(scrolled(2.0, 2.0, 9), 1.0);
        assert_eq!(scrolled(8.0, 0.0, 9), 4.0);
        assert_eq!(scrolled(0.0, 0.0, 0), 0.0);
    }

    #[test]
    fn short_lists_stand_in_the_middle() {
        assert_eq!((lift(5), lift(9), lift(1)), (0.0, 0.0, 2.0 * PITCH));
    }
}
