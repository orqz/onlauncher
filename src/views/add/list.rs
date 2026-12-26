//! The list of folders and files, and the white plate that travels through it.
//!
//! A row is in layers, from back to front: the glass, the light words, the plate, and the dark words that only show
//! where the plate is. Every folder has a sheet of rows. Going into a folder pushes the old sheet out to the left while
//! the new one comes in from the right, and going back is the reverse. The plate stays and glides to its new row.
use super::{
    Layout, Screen, put,
    words::{self, Item},
};
use crate::{
    backdrop::{Glass, PANES, Pane, Stage},
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{Covered, Fade, Flow, Paint, Pose, Press, at, filling, icon, label, plate, tag},
    state::{Action, App, Question},
    theme,
    views::{Slide, parts::Cut},
};
use bevy::prelude::*;
use std::path::PathBuf;

const CARD: f32 = 116.0;
const GAP: f32 = 14.0;
const PITCH: f32 = CARD + GAP;
/// How far the selected row stands out to the left.
pub const OUT: f32 = 36.0;
/// Rows that fit.
const ROWS: usize = 6;
pub const HEIGHT: f32 = ROWS as f32 * PITCH - GAP;
const ICON: Vec2 = Vec2::new(76.0, 92.0);
/// Rows fade out over this distance beyond the list, so that one can tell there are more.
const BEYOND: f32 = 74.0;
/// How far a sheet travels when it comes or goes.
const TRAVEL: f32 = 300.0;
const STEP: f32 = 0.022;
/// Place of the name by itself, and below a tag.
const ALONE: f32 = 43.0;
const BELOW: f32 = 62.0;

struct Row {
    index: usize,
    item: Item,
    glass: Entity,
    light: Entity,
    top: Entity,
    /// The light and the dark copy of what changes.
    names: [Entity; 2],
    heads: [Entity; 2],
    tagged: Spring,
    /// Way left to come in, or gone to leave.
    aside: Spring,
    wait: f32,
    /// Where it is without `aside`.
    place: Vec2,
}

struct Sheet {
    /// Hold the rows in the glass, the light and the top layer.
    layers: [Entity; 3],
    pane: usize,
    rows: Vec<Row>,
    seen: Spring,
    /// The side the rows come from, until all of them are there, and for how long already.
    coming: Option<f32>,
    age: f32,
    /// Where it goes. None while it is in use.
    leaving: Option<f32>,
}

struct Parts {
    root: Entity,
    layers: [Entity; 3],
    plate: Entity,
}

#[derive(Default)]
pub struct Memory {
    layout: Option<Layout>,
    parts: Option<Parts>,
    /// The last one is in use.
    sheets: Vec<Sheet>,
    shown: Option<(Option<PathBuf>, Option<Question>)>,
    pane: usize,
    /// Where the plate is and how far the list has scrolled, counted in rows.
    plate: Spring,
    scroll: Spring,
    goal: f32,
    selected: usize,
    /// Short lists stand in the middle.
    lift: f32,
    revision: u64,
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
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some((screen, _, slide)) = screens.iter().find(|(_, s, _)| **s == Screen::Add) else { return };
    if memory.layout != Some(*layout) {
        if let Some(old) = memory.parts.take() {
            commands.entity(old.root).despawn();
        }
        *memory = Memory { layout: Some(*layout), parts: Some(spawn(&mut commands, screen, &layout)), ..default() };
    }
    let Some(parts) = &memory.parts else { return };

    let (count, selected) = (words::count(&app), words::selected(&app));
    let page = (app.folder.clone(), app.question.clone());
    let fresh = memory.shown.as_ref() != Some(&page);
    let way = memory.shown.as_ref().filter(|_| fresh).map_or(0.0, |old| direction(old, &page));
    if fresh {
        for old in &mut memory.sheets {
            old.leaving.get_or_insert(-way * TRAVEL);
            for (order, row) in old.rows.iter_mut().enumerate() {
                row.wait = order as f32 * 0.008;
            }
        }
        // Glass has only so many panes.
        while memory.sheets.len() >= PANES {
            remove(&mut commands, &memory.sheets.remove(0).layers);
        }
        let lift = (ROWS.saturating_sub(count)) as f32 * PITCH / 2.0;
        let goal = scrolled(selected as f32, selected as f32 - 1.0, count);
        // The plate goes on from where it is on the screen.
        memory.plate.at = match memory.shown {
            Some(_) => (memory.lift - lift) / PITCH + memory.plate.at - memory.scroll.at + goal,
            None => selected as f32,
        };
        (memory.lift, memory.goal, memory.scroll, memory.selected) = (lift, goal, Spring::rest(goal), selected);
        memory.pane = (memory.pane + 1) % PANES;
        let layers = parts.layers.map(|layer| {
            commands.spawn((at(0.0, 0.0, layout.width, HEIGHT), Fade(0.0), Pickable::IGNORE, ChildOf(layer))).id()
        });
        memory.sheets.push(Sheet {
            layers,
            pane: memory.pane,
            rows: vec![],
            seen: default(),
            coming: Some(way),
            age: 0.0,
            leaving: None,
        });
        if way != 0.0 {
            stage.travel = Vec2::new(-way, 0.0);
        }
        memory.shown = Some(page);
    }

    if selected != memory.selected {
        stage.travel = Vec2::new(0.0, if selected > memory.selected { 1.0 } else { -1.0 });
        memory.selected = selected;
    }
    // A far jump starts close by instead of racing past every row.
    let last = count.saturating_sub(1) as f32;
    let target = (selected as f32 + app.lean.y).clamp(0.0, last);
    let near = ROWS as f32 + 2.0;
    memory.plate.at = memory.plate.at.clamp(target - near, target + near);
    memory.plate.follow(target, still.feel(Feel::QUICK), dt);
    memory.goal = scrolled(target, memory.goal, count);
    memory.scroll.at = memory.scroll.at.clamp(memory.goal - near, memory.goal + near);
    memory.scroll.follow(memory.goal, still.feel(Feel::from(17.0)), dt);
    let (plate, scroll) = (memory.plate.at, memory.scroll.at);

    let changed = std::mem::replace(&mut memory.revision, app.revision) != app.revision;
    if let Some(sheet) = memory.sheets.last_mut() {
        // Keeps the rows that can be seen, and a spare one at each end.
        let first = (scroll.floor() - 1.0).max(0.0) as usize;
        let end = (scroll.ceil().max(0.0) as usize + ROWS + 1).min(count);
        sheet.rows.retain(|row| {
            let stays = (first..end).contains(&row.index);
            if !stays {
                remove(&mut commands, &[row.glass, row.light, row.top]);
            }
            stays
        });
        // Building a row takes a moment, so they are spread over a few frames.
        let mut room = 2;
        sheet.age += dt;
        for index in first..end {
            let old = sheet.rows.iter().position(|row| row.index == index);
            if old.is_some() && !changed {
                continue;
            }
            let Some(item) = words::item(&app, index) else { continue };
            let Some(old) = old else {
                if room == 0 {
                    continue;
                }
                room -= 1;
                let mut row = row(&mut commands, &glass, parts.plate, sheet, &layout, item, index);
                if let Some(way) = sheet.coming.filter(|_| !still.0) {
                    row.aside = Spring::rest(way * TRAVEL);
                    row.wait = (index - first) as f32 * STEP - sheet.age;
                }
                sheet.rows.push(row);
                continue;
            };
            let row = &mut sheet.rows[old];
            if row.item == item {
                continue;
            }
            if row.item.name != item.name || row.item.icon != item.icon {
                // Another file took its place.
                let (aside, wait) = (row.aside, row.wait);
                remove(&mut commands, &[row.glass, row.light, row.top]);
                let new = self::row(&mut commands, &glass, parts.plate, sheet, &layout, item, index);
                sheet.rows[old] = Row { aside, wait, ..new };
                continue;
            }
            for (dark, head) in row.heads.into_iter().enumerate() {
                if let Some(child) = put_tag(&mut commands, head, &item, dark == 1) {
                    commands.entity(child).insert(Flow::arrive(1, Vec2::ZERO));
                }
            }
            row.item = item;
        }
        if sheet.rows.len() == end - first {
            sheet.coming = None;
        }
    }

    let current = memory.sheets.len().saturating_sub(1);
    let here = slide.seen();
    let top = layout.top + slide.place().y;
    stage.panes = default();
    for (at, sheet) in memory.sheets.iter_mut().enumerate() {
        let (goal, feel) = if sheet.leaving.is_some() { (0.0, Feel::from(26.0)) } else { (1.0, Feel::from(16.0)) };
        sheet.seen.follow(goal, feel, dt);
        let seen = sheet.seen.at.clamp(0.0, 1.0);
        for layer in [sheet.layers[1], sheet.layers[2]] {
            if let Ok(mut fade) = fades.get_mut(layer) {
                fade.set_if_neq(Fade(seen));
            }
        }
        stage.panes[sheet.pane] = Pane { seen: seen * here, list: Vec2::new(top, top + HEIGHT), fade: BEYOND };
        for row in &mut sheet.rows {
            row.wait -= dt;
            if row.wait <= 0.0 {
                let feel = if sheet.leaving.is_some() { Feel::from(14.0) } else { Feel::NORMAL };
                row.aside.follow(sheet.leaving.unwrap_or(0.0), still.feel(feel), dt);
            }
            row.tagged.follow(row.item.tag.is_some() as u8 as f32, still.feel(Feel::NORMAL), dt);
            for name in row.names {
                put(
                    &mut commands,
                    &mut poses,
                    name,
                    Vec2::new(0.0, ALONE + (BELOW - ALONE) * row.tagged.at),
                    Vec2::ONE,
                    0.0,
                );
            }
            if at == current {
                // Rows give way to the plate: the one below it slides out, the others move up and down a little.
                let from_plate = row.index as f32 - plate;
                let under = 1.0 - from_plate.abs().min(1.0);
                let under = under * under * (3.0 - 2.0 * under);
                let room = 7.0 * (from_plate.clamp(-1.0, 1.0) * std::f32::consts::PI).sin();
                let y = memory.lift + (row.index as f32 - scroll) * PITCH;
                row.place = Vec2::new(-OUT * under, snap(y, layout.unit) + room);
            }
            let press = poses.get(row.top).map_or(1.0, |pose| pose.press);
            // The words of the selected row give way together with the plate.
            let selected = at == current && row.index == selected;
            let size = if selected { poses.get(parts.plate).map_or(1.0, |pose| pose.press) } else { 1.0 };
            let place = row.place + Vec2::new(row.aside.at, 0.0);
            put(&mut commands, &mut poses, row.top, place, Vec2::splat(size), 0.0);
            for part in [row.glass, row.light] {
                put(&mut commands, &mut poses, part, place, Vec2::splat(size * press), 0.0);
            }
            let beyond = (-place.y).max(place.y + CARD - HEIGHT).max(0.0);
            let shown = Fade((1.0 - (beyond - 8.0).max(0.0) / BEYOND).clamp(0.0, 1.0));
            for part in [row.light, row.top] {
                match fades.get_mut(part) {
                    Ok(mut fade) => _ = fade.set_if_neq(shown),
                    Err(_) => _ = commands.entity(part).insert(shown),
                }
            }
        }
    }
    memory.sheets.retain_mut(|sheet| {
        let stays = sheet.leaving.is_none() || sheet.seen.at > 0.01;
        if !stays {
            remove(&mut commands, &sheet.layers);
        }
        stays
    });

    if app.bypass_change_detection().browse.tap == Some(None) {
        app.bypass_change_detection().browse.tap = None;
        if let Ok(mut press) = presses.get_mut(parts.plate) {
            press.tap();
        }
    }
    let row = memory.sheets.last().and_then(|sheet| sheet.rows.iter().find(|row| row.index == selected));
    let give = row.and_then(|row| poses.get(row.top).ok()).map_or(1.0, |pose| pose.press);
    let y = snap(memory.lift + (plate - scroll) * PITCH, layout.unit);
    let speed = (memory.plate.speed() - memory.scroll.speed()) * PITCH;
    let shape = if count == 0 { Vec2::ZERO } else { stretch(speed) * give };
    put(&mut commands, &mut poses, parts.plate, Vec2::new(-OUT, y), shape, 0.0);
    if Screen::of(&app) == Screen::Add {
        stage.origin = Vec2::new(layout.left - OUT + (layout.width + OUT) / 2.0, layout.top + y + CARD / 2.0);
    }
}

/// 1 when the new list comes from the right, -1 from the left.
fn direction(old: &(Option<PathBuf>, Option<Question>), new: &(Option<PathBuf>, Option<Question>)) -> f32 {
    let step = |question: &Option<Question>| match question {
        None => 0,
        Some(Question::EmulatorConsole(_)) => 2,
        Some(_) => 1,
    };
    let back = match (step(&new.1) - step(&old.1), &old.0, &new.0) {
        (0, Some(old), Some(new)) => old.starts_with(new),
        (0, _, new) => new.is_none(),
        (steps, ..) => steps < 0,
    };
    if back { -1.0 } else { 1.0 }
}

/// The first row to show, so that the selected one is never at the very end unless the list ends there.
fn scrolled(selected: f32, now: f32, count: usize) -> f32 {
    let most = count.saturating_sub(ROWS) as f32;
    now.clamp(selected - (ROWS as f32 - 2.0), selected - 1.0).clamp(0.0, most)
}

fn remove(commands: &mut Commands, parts: &[Entity]) {
    parts.iter().for_each(|part| commands.entity(*part).despawn());
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let root =
        commands.spawn((at(layout.left, layout.top, layout.width, HEIGHT), Pickable::IGNORE, ChildOf(screen))).id();
    let mut layer = || commands.spawn((at(0.0, 0.0, layout.width, HEIGHT), Pickable::IGNORE, ChildOf(root))).id();
    let (glass, light) = (layer(), layer());
    let plate = commands.spawn((plate(at(0.0, 0.0, layout.width + OUT, CARD), 26.0), ChildOf(root))).id();
    let top = commands.spawn((at(0.0, 0.0, layout.width, HEIGHT), Pickable::IGNORE, ChildOf(root))).id();
    Parts { root, layers: [glass, light, top], plate }
}

/// Puts the tag of a row in its place and returns what was spawned.
fn put_tag(commands: &mut Commands, head: Entity, item: &Item, dark: bool) -> Option<Entity> {
    commands.entity(head).despawn_related::<Children>();
    let words = item.tag.as_ref()?;
    let colors = if dark { (theme::DARK, theme::OUTLINE_DARK) } else { (theme::SOFT, theme::OUTLINE_SOFT) };
    Some(commands.spawn((tag(words, 17.0, colors.0, colors.1), ChildOf(head))).id())
}

/// One copy of the icon and words of a row. Returns where the tag goes, and the name.
fn copy(commands: &mut Commands, parent: Entity, layout: &Layout, item: &Item, dark: bool) -> (Entity, Entity) {
    let tile = Node {
        border_radius: BorderRadius::all(px(16)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(12.0, 12.0, ICON.x, ICON.y)
    };
    let color = if dark { theme::DARK } else { theme::WHITE.with_alpha(0.03) };
    commands
        .spawn((tile, BackgroundColor(Color::NONE), Paint(color), Pickable::IGNORE, ChildOf(parent)))
        .with_child(icon(item.icon, 38.0, theme::WHITE));
    let left = 12.0 + ICON.x + 20.0;
    let room = Node { overflow: Overflow::clip(), ..at(left, 0.0, layout.width - left - 20.0, CARD) };
    let room = commands.spawn((room, Pickable::IGNORE, ChildOf(parent))).id();
    let head = Node { position_type: PositionType::Absolute, top: px(25), ..default() };
    let head = commands.spawn((head, Pickable::IGNORE, ChildOf(room))).id();
    put_tag(commands, head, item, dark);
    let (color, weight) = if dark { (theme::DARK, 700) } else { (theme::WHITE, 600) };
    let line = Node { overflow: Overflow::clip(), ..at(0.0, 0.0, layout.width - left - 20.0, 32.0) };
    let name = commands
        .spawn((line, Pose::default(), Pickable::IGNORE, ChildOf(room)))
        .with_child((label(item.name.as_str(), 25.0, weight, color), Cut::new(item.name.as_str())))
        .id();
    (head, name)
}

fn row(
    commands: &mut Commands,
    glass: &Glass,
    plate: Entity,
    sheet: &Sheet,
    layout: &Layout,
    item: Item,
    index: usize,
) -> Row {
    let card = || at(0.0, 0.0, layout.width, CARD);
    let node = Node { border_radius: BorderRadius::all(px(26)), ..card() };
    let back = commands.spawn((glass.pane(sheet.pane, node), ChildOf(sheet.layers[0]))).id();
    let light = commands.spawn((card(), Pose::default(), Pickable::IGNORE, ChildOf(sheet.layers[1]))).id();
    let light_copy = copy(commands, light, layout, &item, false);
    let top = commands.spawn((card(), Press::default(), Click(Action::Pick(index)), ChildOf(sheet.layers[2]))).id();
    let clip = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((clip, Covered(plate), Pickable::IGNORE, ChildOf(top))).id();
    let dark_copy = copy(commands, dark, layout, &item, true);
    Row {
        index,
        glass: back,
        light,
        top,
        names: [light_copy.1, dark_copy.1],
        heads: [light_copy.0, dark_copy.0],
        tagged: Spring::rest(item.tag.is_some() as u8 as f32),
        item,
        aside: Spring::rest(0.0),
        wait: 0.0,
        place: Vec2::ZERO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::{Entry, Row as Line, Tab},
        views::parts::tests::{run, stage},
    };

    #[test]
    fn lists_come_from_the_side_they_lie_on() {
        let place = |folder: Option<&str>, question| (folder.map(PathBuf::from), question);
        let (root, inner) = (place(Some("/cakes"), None), place(Some("/cakes/old"), None));
        assert_eq!((direction(&place(None, None), &root), direction(&root, &place(None, None))), (1.0, -1.0));
        assert_eq!((direction(&root, &inner), direction(&inner, &root)), (1.0, -1.0));
        let asked = place(Some("/cakes"), Some(Question::GameOrEmulator("/cakes/x".into())));
        let next = place(Some("/cakes"), Some(Question::EmulatorConsole("/cakes/x".into())));
        assert_eq!((direction(&root, &asked), direction(&asked, &next), direction(&next, &root)), (1.0, 1.0, -1.0));
    }

    #[test]
    fn only_rows_in_view_exist() {
        let mut state = App { tab: Tab::Add, folder: Some("/cakes".into()), ..default() };
        state.rows =
            (0..500).map(|i| Line::Entry(Entry { path: format!("/cakes/{i}.iso").into(), folder: false })).collect();
        let mut app = stage(state, Screen::Add);
        app.init_resource::<Stage>().init_resource::<Still>().insert_resource(Glass::default());
        app.insert_resource(Layout::new(Vec2::new(1920.0, 1080.0), 1.0));
        let root = app.world_mut().query_filtered::<Entity, With<Screen>>().single(app.world()).unwrap();
        app.world_mut().entity_mut(root).insert(Slide::default());
        app.add_systems(Update, update);
        let rows = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            let mut rows: Vec<_> = world
                .query::<&Click>()
                .iter(world)
                .filter_map(|click| match click.0 {
                    Action::Pick(index) => Some(index),
                    _ => None,
                })
                .collect();
            rows.sort();
            rows
        };
        run(&mut app, 1.0);
        assert_eq!(rows(&mut app), (0..7).collect::<Vec<_>>());
        let mut state = app.world_mut().resource_mut::<App>();
        state.row = 499;
        state.touch();
        run(&mut app, 2.0);
        assert_eq!(rows(&mut app), (493..500).collect::<Vec<_>>());

        // A question replaces the list, and quick changes leave nothing behind.
        for _ in 0..5 {
            for question in [Some(Question::GameOrEmulator("/cakes/499.iso".into())), None] {
                let mut state = app.world_mut().resource_mut::<App>();
                state.question = question;
                state.touch();
                run(&mut app, 0.02);
            }
        }
        run(&mut app, 1.0);
        assert_eq!(rows(&mut app), (493..500).collect::<Vec<_>>());
    }
}
