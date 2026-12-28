//! Draws the list on top of everything else, see `crate::choices`.
use super::{
    Draw,
    kit::Kit,
    rows::{End, Row, Rows, whole},
    unit,
};
use crate::{
    backdrop::INSET,
    choices::Mark,
    input::Click,
    motion::{Feel, Spring},
    parts::{Cut, Fade, Flow, Paint, at, filling, label, panel},
    state::{Action, App},
    theme,
    views::booted,
};
use bevy::prelude::*;

const WIDTH: f32 = 600.0;
const PADDING: f32 = 14.0;
const TITLE: f32 = 76.0;
const ROW: f32 = 72.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, update.in_set(Draw).run_if(booted));
}

struct Parts {
    dark: Entity,
    root: Entity,
    list: Entity,
    room: Vec2,
    title: String,
    height: f32,
}

#[derive(Default)]
struct Memory {
    parts: Option<Parts>,
    /// Kept while it fades out.
    old: Option<Entity>,
    rows: Rows,
    seen: Spring,
}

fn update(app: Res<App>, window: Single<&Window>, scale: Res<UiScale>, mut kit: Kit, mut memory: Local<Memory>) {
    let memory = &mut *memory;
    let dt = kit.dt();
    let below = Vec2::new(0.0, 60.0);
    memory.seen.follow(app.choices.is_some() as u8 as f32, Feel::QUICK, dt);
    if let Some(old) = memory.old {
        kit.fade(old, memory.seen.at);
        if memory.seen.at < 0.01 {
            kit.commands.entity(old).despawn();
            memory.old = None;
        }
    }
    let Some(choices) = &app.choices else {
        if let Some(parts) = memory.parts.take() {
            kit.leave(parts.root, 0, below);
            kit.commands.entity(parts.dark).insert(Pickable::IGNORE);
            memory.old = Some(parts.dark);
            memory.rows = default();
        }
        return;
    };
    let rows = choices.entries.iter().enumerate().map(|(index, entry)| Row {
        icon: Some(entry.icon),
        picture: entry.picture.clone(),
        words: entry.words.clone(),
        note: String::new(),
        more: String::new(),
        end: if entry.mark == Mark::Nothing { End::Nothing } else { End::Check(entry.mark) },
        apart: entry.apart,
        click: Action::Choose(index),
    });
    let rows: Vec<Row> = rows.collect();
    let screen = window.size() / scale.0;
    let height = whole(&rows, ROW).min(screen.y - 2.0 * (INSET + 60.0) - TITLE - 2.0 * PADDING);
    let same = memory.parts.as_ref().is_some_and(|parts| parts.title == choices.title && parts.height == height);
    if !same {
        let old = memory.parts.take();
        if let Some(old) = &old {
            kit.leave(old.root, 0, Vec2::new(-90.0, 0.0));
        }
        if let Some(old) = memory.old.take() {
            kit.commands.entity(old).despawn();
        }
        // A list that follows another comes from the side, like everything that is a level deeper.
        let from = if old.is_some() { Vec2::new(90.0, 0.0) } else { below };
        let dark = old.map_or_else(
            || {
                let shade = (filling(), BackgroundColor(Color::NONE), Paint(Color::BLACK.with_alpha(0.55)), Fade(0.0));
                kit.commands.spawn((shade, Click(Action::Back), GlobalZIndex(21))).id()
            },
            |old| old.dark,
        );
        // A question has to be fully visible. Names of games and collections may be cut off.
        let letters = crate::words::say(&choices.title).chars().count() as f32;
        let wide =
            if choices.games.is_empty() { (letters * 13.5 + 2.0 * PADDING + 60.0).clamp(WIDTH, 800.0) } else { WIDTH };
        let size = Vec2::new(wide, height + TITLE + 2.0 * PADDING);
        let corner = (screen - size) / 2.0;
        let node = Node { border_radius: BorderRadius::all(px(44)), ..at(corner.x, corner.y, size.x, size.y) };
        let root = kit.commands.spawn((panel(node), Flow::arrive(0, from), GlobalZIndex(22))).id();
        // There may be text right below it, and even the usual pill lets white text through.
        kit.commands.entity(root).insert(Paint(theme::PILL.with_alpha(1.0)));
        let inner = wide - 2.0 * PADDING;
        let node = Node {
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..at(PADDING + 30.0, PADDING, inner - 60.0, TITLE)
        };
        let title = (label(choices.title.as_str(), 25.0, 600, theme::MUTED), Cut::new(choices.title.as_str()));
        kit.commands.spawn((node, Pickable::IGNORE, ChildOf(root))).with_child(title);
        let room = Vec2::new(inner, height);
        let node = Node { overflow: Overflow::clip(), ..at(PADDING, PADDING + TITLE, room.x, room.y) };
        let list = kit.commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id();
        memory.rows = default();
        memory.parts = Some(Parts { dark, root, list, room, title: choices.title.clone(), height });
    }
    let Some(parts) = &memory.parts else { return };
    kit.fade(parts.dark, memory.seen.at);
    memory.rows.draw(&mut kit, parts.list, parts.room, ROW, 0, &rows, Some(choices.at), unit(&window, &scale));
}
