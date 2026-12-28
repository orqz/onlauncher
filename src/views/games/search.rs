//! The search text, and the letters to type it with a controller.
use super::{BAR, KEYS, Layout, TOP};
use crate::{
    grid::{self, Part},
    input::Click,
    motion::{Feel, Spring, snap, stretch},
    parts::{Covered, Fade, Flow, Icon, Press, at, centered, dark_pill, filling, icon, label, pill, plate},
    rest::Calm,
    state::{Action, App, Tab},
    theme,
    views::{Screen, kit::Kit},
    words::{name, say},
};
use bevy::prelude::*;

const PADDING: f32 = 6.0;
const SPACE: f32 = 140.0;
const KEY: f32 = BAR - 2.0 * PADDING;
const ABOVE: Vec2 = Vec2::new(0.0, -150.0);

#[derive(Default)]
pub struct Field {
    /// The row, the text, the cursor, and the count.
    parts: Option<[Entity; 4]>,
    typed: String,
    age: f32,
}

pub fn field(
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut texts: Query<&mut Text>,
    mut kit: Kit,
    mut memory: Local<Field>,
) {
    let Some(typed) = app.grid.search.as_ref().filter(|_| app.tab != Tab::Library) else {
        if let Some(parts) = memory.parts.take() {
            kit.leave(parts[0], 0, ABOVE);
        }
        return;
    };
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
    let found = match (app.grid.shown.len(), typed.trim().is_empty()) {
        (0, _) => String::new(),
        (count, _) => crate::words::games(count),
    };
    let Some([_, words, caret, count]) = memory.parts else {
        let row = Node { column_gap: px(22), align_items: AlignItems::Center, ..at(theme::EDGE, TOP, 1400.0, BAR) };
        let row = kit.commands.spawn((row, Flow::arrive(1, ABOVE), ZIndex(1), Pickable::IGNORE, ChildOf(screen))).id();
        kit.commands.spawn((icon(Icon::Search, 46.0, theme::WHITE), ChildOf(row)));
        let line = Node { column_gap: px(8), align_items: AlignItems::Center, ..default() };
        let line = kit.commands.spawn((line, Pickable::IGNORE, ChildOf(row))).id();
        let words = kit.commands.spawn((label(name(typed), 62.0, 800, theme::WHITE), ChildOf(line))).id();
        let caret = Node { width: px(4), height: px(58), ..default() };
        let caret =
            kit.commands.spawn((pill(caret, theme::WHITE), Fade(1.0), Calm, Pickable::IGNORE, ChildOf(line))).id();
        let place = Node { margin: px(16).left(), ..default() };
        let count = kit
            .commands
            .spawn((label(found, 25.0, 600, theme::WHITE.with_alpha(0.85)), ChildOf(row)))
            .insert(place)
            .id();
        memory.parts = Some([row, words, caret, count]);
        memory.typed.clone_from(typed);
        return;
    };
    if let Ok(mut text) = texts.get_mut(words) {
        // A space at the end has no width of its own.
        let shown = typed.replace(' ', "\u{a0}");
        text.set_if_neq(Text(shown));
    }
    if let Ok(mut text) = texts.get_mut(count) {
        text.set_if_neq(Text(say(&found)));
    }
    // The cursor stays visible while somebody types, and blinks softly after that.
    memory.age += kit.time.delta_secs();
    if memory.typed != *typed {
        memory.typed.clone_from(typed);
        memory.age = 0.0;
    }
    let seen = 0.55 + 0.75 * (memory.age.max(0.4) * 5.0 + 0.6).sin();
    kit.fade(caret, seen);
}

#[derive(Default)]
pub struct Keys {
    /// The pill, the plate in it, and the dark letters.
    parts: Option<[Entity; 3]>,
    room: f32,
    x: Spring,
    width: Spring,
    seen: Spring,
    typed: usize,
}

/// Left edge and width of a key.
fn key(index: usize, room: f32) -> (f32, f32) {
    let letters = (grid::KEYS - 2) as f32;
    let pitch = (room - 2.0 * PADDING - SPACE - KEY) / letters;
    let size = pitch.min(KEY);
    match index {
        index if index + 2 < grid::KEYS => (index as f32 * pitch + (pitch - size) / 2.0, size),
        index if index + 2 == grid::KEYS => (letters * pitch, SPACE),
        _ => (letters * pitch + SPACE, KEY),
    }
}

pub fn keys(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    mut nodes: Query<&mut Node>,
    mut kit: Kit,
    mut memory: Local<Keys>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let (x, width) = key(app.grid.key, layout.room);
    let Some(typed) = app.grid.search.as_ref().filter(|_| app.tab != Tab::Library) else {
        if let Some(parts) = memory.parts.take() {
            kit.leave(parts[0], 0, ABOVE);
        }
        return;
    };
    if memory.room != layout.room
        && let Some([old, ..]) = memory.parts.take()
    {
        kit.commands.entity(old).despawn();
    }
    let Some([_, plate, dark]) = memory.parts else {
        let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
        memory.room = layout.room;
        memory.parts = Some(spawn(&mut kit.commands, screen, layout.room));
        (memory.x, memory.width) = (Spring::rest(x), Spring::rest(width));
        (memory.seen, memory.typed) = (Spring::rest(0.0), typed.len());
        return;
    };
    memory.x.follow(snap(x, layout.unit), kit.still.feel(Feel::QUICK), dt);
    memory.width.follow(width, kit.still.feel(Feel::QUICK), dt);
    let here = app.grid.part == Part::Keys && !app.menu && app.gamepad;
    memory.seen.follow(here as u8 as f32, Feel::QUICK, dt);
    if std::mem::replace(&mut memory.typed, typed.len()) != typed.len() {
        kit.tap(plate);
    }
    if let Ok(mut node) = nodes.get_mut(plate)
        && node.width != px(memory.width.at)
    {
        node.width = px(memory.width.at);
    }
    let shape = stretch(memory.x.speed() * 1.6).yx() * (0.8 + 0.2 * memory.seen.at);
    kit.put(plate, Vec2::new(memory.x.at, 0.0), shape);
    for part in [plate, dark] {
        kit.fade(part, memory.seen.at);
    }
}

fn spawn(commands: &mut Commands, screen: Entity, room: f32) -> [Entity; 3] {
    let bar = Node { overflow: Overflow::clip(), ..at(theme::EDGE, KEYS, room, BAR) };
    let bar = commands.spawn((dark_pill(bar), Flow::arrive(2, ABOVE), ZIndex(1), ChildOf(screen))).id();
    let inside = || at(PADDING, PADDING, room - 2.0 * PADDING, KEY);
    let layer = |commands: &mut Commands, parent: Entity, dark: bool| {
        let color = if dark { theme::DARK } else { theme::WHITE.with_alpha(0.8) };
        for index in 0..grid::KEYS {
            let (left, width) = key(index, room);
            let node = centered(at(left, 0.0, width, KEY));
            let mut key = commands.spawn((node, ChildOf(parent)));
            if dark {
                key.insert(Pickable::IGNORE);
            } else {
                key.insert((Click(Action::Key(index)), Press::default()));
            }
            match grid::KEYS - index {
                1 => key.with_child(icon(Icon::Erase, 30.0, color)),
                2 => key.with_child(label("Space", 22.0, 700, color)),
                _ => key.with_child(label(char::from(b'A' + index as u8).to_string(), 26.0, 700, color)),
            };
        }
    };
    let light = commands.spawn((inside(), Pickable::IGNORE, ChildOf(bar))).id();
    layer(commands, light, false);
    let holder = commands.spawn((inside(), Pickable::IGNORE, ChildOf(bar))).id();
    let plate = commands.spawn((plate(at(0.0, 0.0, KEY, KEY), KEY / 2.0), Fade(0.0), ChildOf(holder))).id();
    let dark = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((dark, Covered(plate), Fade(0.0), Pickable::IGNORE, ChildOf(holder))).id();
    layer(commands, dark, true);
    [bar, plate, dark]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_fill_the_bar_without_touching() {
        for room in [1072.0, 1492.0, 2152.0] {
            let mut end = 0.0;
            for index in 0..grid::KEYS {
                let (left, width) = key(index, room);
                assert!(left >= end - 0.01 && width > 24.0, "{index} in {room}");
                end = left + width;
            }
            assert!((end - (room - 2.0 * PADDING)).abs() < 0.1);
        }
    }
}
