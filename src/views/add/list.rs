//! The list of folders and files, and the white plate that moves through it.
//!
//! Every folder has a sheet of rows. Opening a folder pushes the old sheet out to the left while the new one comes in
//! from the right, and going back is the reverse. The plate stays and moves to its new row.
use super::{
    Layout, Screen,
    words::{self, Item},
};
use crate::{
    backdrop::{Glass, Pane, Stage, YOUR_PANE as PANES},
    motion::{Feel, Spring},
    parts::{Fade, Flow, Paint, Pose, at, centered, icon},
    state::{App, Question},
    theme,
    views::{
        Slide,
        kit::Kit,
        list::{self, CARD, COVER, Card, END, INSET, OUT, PITCH, Travel, WORDS, put_tag, scrolled},
    },
};
use bevy::prelude::*;
use std::path::PathBuf;

/// Visible rows.
const ROWS: usize = 6;
pub const HEIGHT: f32 = list::height(ROWS);
/// Rows fade out over this distance beyond the list, to show that there are more.
const BEYOND: f32 = 74.0;
/// How far a sheet moves when it comes or goes.
const TRAVEL: f32 = 300.0;
const STEP: f32 = 0.022;
/// Top of the name without a tag, and with one.
const ALONE: f32 = 43.0;
const BELOW: f32 = 62.0;

struct Row {
    index: usize,
    item: Item,
    card: Card,
    /// The light and the dark copy of the name and tag.
    names: [Entity; 2],
    heads: [Entity; 2],
    tagged: Spring,
    /// Remaining distance when it comes in, or the distance when it leaves.
    aside: Spring,
    wait: f32,
    /// Its position without `aside`.
    place: Vec2,
}

struct Sheet {
    /// The parents of the rows in the glass, the light and the top layer.
    layers: [Entity; 3],
    pane: usize,
    rows: Vec<Row>,
    seen: Spring,
    /// The side the rows come from, until all of them are there, and the time since then.
    coming: Option<f32>,
    age: f32,
    /// The direction it leaves in. None while it is in use.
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
    travel: Travel,
    /// Short lists are centred.
    lift: f32,
    revision: u64,
}

pub fn update(
    layout: Res<Layout>,
    glass: Res<Glass>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut app: ResMut<App>,
    mut stage: ResMut<Stage>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _, slide)) = screens.iter().find(|(_, s, _)| **s == Screen::Add) else { return };
    if memory.layout != Some(*layout) {
        if let Some(old) = memory.parts.take() {
            kit.commands.entity(old.root).despawn();
        }
        *memory = Memory { layout: Some(*layout), parts: Some(spawn(&mut kit.commands, screen, &layout)), ..default() };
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
        // The number of glass panes is limited.
        while memory.sheets.len() >= PANES {
            remove(&mut kit.commands, &memory.sheets.remove(0).layers);
        }
        let lift = (ROWS.saturating_sub(count)) as f32 * PITCH / 2.0;
        let goal = scrolled(selected as f32, selected as f32 - 1.0, count, ROWS);
        // The plate continues from its place on the screen.
        memory.travel.plate.at = match memory.shown {
            Some(_) => (memory.lift - lift) / PITCH + memory.travel.plate.at - memory.travel.scroll.at + goal,
            None => selected as f32,
        };
        memory.lift = lift;
        memory.travel = Travel { plate: memory.travel.plate, ..Travel::rest(selected, goal) };
        memory.pane = (memory.pane + 1) % PANES;
        let layers = parts.layers.map(|layer| {
            kit.commands.spawn((at(0.0, 0.0, layout.width, HEIGHT), Fade(0.0), Pickable::IGNORE, ChildOf(layer))).id()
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

    if let Some(way) = memory.travel.select(selected) {
        stage.travel = way;
    }
    memory.travel.follow(&kit, app.lean.y, count, ROWS);

    let changed = std::mem::replace(&mut memory.revision, app.revision) != app.revision;
    if let Some(sheet) = memory.sheets.last_mut() {
        let near = memory.travel.near(count, ROWS);
        sheet.rows.retain(|row| {
            let stays = near.contains(&row.index);
            if !stays {
                row.card.despawn(&mut kit.commands);
            }
            stays
        });
        // Building a row takes a moment, so they are spread over a few frames.
        let mut room = 2;
        sheet.age += dt;
        for index in near.clone() {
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
                let mut row = row(&mut kit.commands, &glass, parts.plate, sheet, &layout, item, index);
                if let Some(way) = sheet.coming.filter(|_| !kit.still.0) {
                    row.aside = Spring::rest(way * TRAVEL);
                    row.wait = (index - near.start) as f32 * STEP - sheet.age;
                }
                sheet.rows.push(row);
                continue;
            };
            let row = &mut sheet.rows[old];
            if row.item == item {
                continue;
            }
            if row.item.name != item.name || row.item.icon != item.icon {
                // Another file replaced it.
                let (aside, wait) = (row.aside, row.wait);
                row.card.despawn(&mut kit.commands);
                let new = self::row(&mut kit.commands, &glass, parts.plate, sheet, &layout, item, index);
                sheet.rows[old] = Row { aside, wait, ..new };
                continue;
            }
            for (dark, head) in row.heads.into_iter().enumerate() {
                if let Some(child) = put_tag(&mut kit.commands, head, item.tag.as_deref(), dark == 1) {
                    kit.commands.entity(child).insert(Flow::arrive(1, Vec2::ZERO));
                }
            }
            row.item = item;
        }
        if sheet.rows.len() == near.len() {
            sheet.coming = None;
        }
    }

    let current = memory.sheets.len().saturating_sub(1);
    let here = slide.seen();
    let top = layout.top + slide.place().y;
    for (at, sheet) in memory.sheets.iter_mut().enumerate() {
        let (goal, feel) = if sheet.leaving.is_some() { (0.0, Feel::from(26.0)) } else { (1.0, Feel::from(16.0)) };
        sheet.seen.follow(goal, feel, dt);
        let seen = sheet.seen.at.clamp(0.0, 1.0);
        for layer in [sheet.layers[1], sheet.layers[2]] {
            kit.fade(layer, seen);
        }
        stage.panes[sheet.pane] = Pane { seen: seen * here, list: Vec2::new(top, top + HEIGHT), fade: BEYOND };
        for row in &mut sheet.rows {
            row.wait -= dt;
            if row.wait <= 0.0 {
                let feel = if sheet.leaving.is_some() { Feel::from(14.0) } else { Feel::NORMAL };
                row.aside.follow(sheet.leaving.unwrap_or(0.0), kit.still.feel(feel), dt);
            }
            row.tagged.follow(row.item.tag.is_some() as u8 as f32, kit.still.feel(Feel::NORMAL), dt);
            for name in row.names {
                kit.put(name, Vec2::new(0.0, ALONE + (BELOW - ALONE) * row.tagged.at), Vec2::ONE);
            }
            if at == current {
                row.place = memory.travel.place(row.index, memory.lift, layout.unit);
            }
            // The text of the selected row shrinks together with the plate.
            let selected = at == current && row.index == selected;
            let size = if selected { kit.press(parts.plate) } else { 1.0 };
            let place = row.place + Vec2::new(row.aside.at, 0.0);
            row.card.put(&mut kit, place, size);
            row.card.fade(&mut kit, list::seen(place.y, ROWS));
        }
    }
    memory.sheets.retain_mut(|sheet| {
        let stays = sheet.leaving.is_none() || sheet.seen.at > 0.01;
        if !stays {
            remove(&mut kit.commands, &sheet.layers);
        }
        stays
    });

    if app.bypass_change_detection().browse.tap == Some(None) {
        app.bypass_change_detection().browse.tap = None;
        kit.tap(parts.plate);
    }
    let row = memory.sheets.last().and_then(|sheet| sheet.rows.iter().find(|row| row.index == selected));
    let give = row.and_then(|row| kit.poses.get(row.card.top).ok()).map_or(1.0, |pose| pose.press);
    let (y, shape) = memory.travel.plate(memory.lift, layout.unit);
    let shape = if count == 0 { Vec2::ZERO } else { shape * give };
    kit.put(parts.plate, Vec2::new(-OUT, y), shape);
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

fn remove(commands: &mut Commands, parts: &[Entity]) {
    parts.iter().for_each(|part| commands.entity(*part).despawn());
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let root =
        commands.spawn((at(layout.left, layout.top, layout.width, HEIGHT), Pickable::IGNORE, ChildOf(screen))).id();
    let (layers, plate) = list::layers(commands, root, layout.width, ROWS);
    Parts { root, layers, plate }
}

/// One copy of the icon and text of a row. Returns the parent for the tag, and the name.
fn copy(commands: &mut Commands, parent: Entity, layout: &Layout, item: &Item, dark: bool) -> (Entity, Entity) {
    let tile = Node { border_radius: BorderRadius::all(px(16)), ..centered(at(INSET, INSET, COVER.x, COVER.y)) };
    let color = if dark { theme::DARK } else { theme::WHITE.with_alpha(0.03) };
    commands
        .spawn((tile, BackgroundColor(Color::NONE), Paint(color), Pickable::IGNORE, ChildOf(parent)))
        .with_child(icon(item.icon, 38.0, theme::WHITE));
    let room = Node { overflow: Overflow::clip(), ..at(WORDS, 0.0, layout.width - WORDS - END, CARD) };
    let room = commands.spawn((room, Pickable::IGNORE, ChildOf(parent))).id();
    let head = Node { position_type: PositionType::Absolute, top: px(25), ..default() };
    let head = commands.spawn((head, Pickable::IGNORE, ChildOf(room))).id();
    put_tag(commands, head, item.tag.as_deref(), dark);
    let line = Node { overflow: Overflow::clip(), ..at(0.0, 0.0, layout.width - WORDS - END, 32.0) };
    let name = commands
        .spawn((line, Pose::default(), Pickable::IGNORE, ChildOf(room)))
        .with_child(list::name(&item.name, dark))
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
    let back = glass.pane(sheet.pane, list::node(layout.width));
    let card = Card::new(commands, back, sheet.layers, plate, layout.width, index);
    let light = copy(commands, card.light, layout, &item, false);
    let dark = copy(commands, card.dark, layout, &item, true);
    Row {
        index,
        card,
        names: [light.1, dark.1],
        heads: [light.0, dark.0],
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
        input::Click,
        state::{Action, Entry, Row as Line, Tab},
        views::testing::{run, stage},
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
        app.init_resource::<Stage>().insert_resource(Glass::default());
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
