//! The filter panel, left of its results.
use super::Layout;
use crate::{
    backdrop::INSET,
    choices::Mark,
    grid::Part,
    input::Click,
    motion::{Feel, Spring},
    parts::{Flow, at, label, light_up, outlined_button, panel},
    sift::{Button, Line, Spot, Value},
    state::{Action, App, Tab},
    theme,
    views::{
        Screen, differs,
        kit::Kit,
        rows::{End, Row, Rows},
    },
};
use bevy::prelude::*;

/// From the left edge of the usual place of the games.
pub const WIDTH: f32 = 640.0;
pub const GAP: f32 = 36.0;
const TOP: f32 = 158.0;
const PADDING: f32 = 14.0;
const ROW: f32 = 88.0;

struct Parts {
    root: Entity,
    list: Entity,
    end: Entity,
    lines: usize,
    row: f32,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    rows: Rows,
    end: Option<(String, Vec<Button>)>,
    buttons: Vec<Entity>,
    lit: [Spring; 2],
}

pub fn update(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let away = Vec2::new(-70.0, 0.0);
    let Some(sift) = app.grid.sift.as_ref().filter(|_| app.tab == Tab::Search) else {
        if let Some(parts) = memory.parts.take() {
            kit.leave(parts.root, 0, away);
        }
        *memory = default();
        return;
    };
    if memory.parts.as_ref().is_some_and(|parts| parts.lines != sift.lines.len()) {
        // Another panel that was opened at the same moment.
        if let Some(parts) = memory.parts.take() {
            kit.commands.entity(parts.root).despawn();
        }
        *memory = default();
    }
    if memory.parts.is_none() {
        let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
        let count = sift.lines.len();
        let room = layout.screen.y - INSET - TOP - 24.0 - 2.0 * PADDING;
        let row = (room / count as f32).min(ROW);
        let list = (count - 1) as f32 * row;
        let node = Node {
            border_radius: BorderRadius::all(px(44)),
            ..at(theme::EDGE, TOP, WIDTH, count as f32 * row + 2.0 * PADDING)
        };
        let root = kit.commands.spawn((panel(node), Flow::arrive(0, away), ChildOf(screen))).id();
        let inner = WIDTH - 2.0 * PADDING;
        let node = Node { overflow: Overflow::clip(), ..at(PADDING, PADDING, inner, list) };
        let list = kit.commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id();
        let node = Node {
            padding: UiRect { left: px(30), ..default() },
            align_items: AlignItems::Center,
            column_gap: px(10),
            ..at(PADDING, PADDING + (count - 1) as f32 * row, inner, row)
        };
        let end = kit.commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id();
        memory.parts = Some(Parts { root, list, end, lines: count, row });
    }
    let Some(parts) = &memory.parts else { return };

    let here = app.grid.part == Part::Panel && !app.menu && app.choices.is_none();
    let room = Vec2::new(WIDTH - 2.0 * PADDING, (parts.lines - 1) as f32 * parts.row);
    match &sift.list {
        Some(list) => {
            let rows = app.sift_list().into_iter().enumerate().map(|(index, (words, more, chosen))| Row {
                icon: None,
                picture: None,
                words,
                note: String::new(),
                more,
                end: End::Check(if chosen { Mark::On } else { Mark::Off }),
                apart: false,
                click: Action::Sift(Spot::Choice(index)),
            });
            let rows: Vec<Row> = rows.collect();
            memory.rows.draw(
                &mut kit,
                parts.list,
                room,
                parts.row.min(76.0),
                1 + sift.at,
                &rows,
                here.then_some(list.at),
                layout.unit,
            );
        }
        None => {
            let lines = sift.lines.iter().filter(|line| **line != Line::End).enumerate().map(|(index, line)| {
                let (more, end) = match app.sift_value(*line) {
                    Value::Words(words) => (words, End::Arrow),
                    Value::Slider(at, words) => (words, End::Slider(at)),
                    Value::Switch(on) => (String::new(), End::Switch(on)),
                };
                let note = match (line, sift.unknown) {
                    (Line::Length, count @ 1..) => format!("{count} of unknown length"),
                    _ => String::new(),
                };
                Row {
                    icon: None,
                    picture: None,
                    words: line.title().into(),
                    note,
                    more,
                    end,
                    apart: false,
                    click: Action::Sift(Spot::Line(index)),
                }
            });
            let rows: Vec<Row> = lines.collect();
            let focus = Some(sift.at).filter(|at| here && *at < rows.len());
            memory.rows.draw(&mut kit, parts.list, room, parts.row, 0, &rows, focus, layout.unit);
        }
    }

    let words = match app.sift_value(Line::End) {
        Value::Words(words) => words,
        _ => String::new(),
    };
    let (end, buttons) = (parts.end, app.sift_buttons());
    if differs(&mut memory.end, (words.clone(), buttons.clone())) {
        kit.commands.entity(end).despawn_related::<Children>();
        let node = Node { flex_grow: 1.0, ..default() };
        kit.commands.spawn((node, Pickable::IGNORE, ChildOf(end))).with_child(label(words, 23.0, 500, theme::MUTED));
        memory.buttons.clear();
        for (index, button) in buttons.iter().enumerate() {
            let node = Node { height: px(60), padding: px(28).horizontal(), flex_shrink: 0.0, ..default() };
            let button =
                (outlined_button(button.words(), node), Click(Action::Sift(Spot::Button(index))), ChildOf(end));
            memory.buttons.push(kit.commands.spawn(button).id());
        }
    }
    let dt = kit.dt();
    for (index, (button, lit)) in memory.buttons.iter().zip(&mut memory.lit).enumerate() {
        let chosen =
            here && sift.line() == Line::End && sift.list.is_none() && index == sift.end.min(buttons.len() - 1);
        lit.follow(chosen as u8 as f32, Feel::QUICK, dt);
        light_up(*button, lit.at.clamp(0.0, 1.0), &mut kit.paints, &kit.children);
    }
}
