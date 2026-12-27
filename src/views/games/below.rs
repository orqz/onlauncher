//! What stands below the games or in their place: the way to the settings, and what to do when there is nothing.
use super::{GAP, Kind, Layout};
use crate::{
    backdrop::INSET,
    grid::{Filter, Part},
    input::Click,
    motion::{Feel, Spring},
    parts::{
        Fade, Flow, Icon, Paint, Pose, at, dark_pill, label, light_up, main_button,
        prompt::{Prompt, prompt},
        second_button,
    },
    sift::Spot,
    state::{Action, App, Tab},
    theme,
    views::{Screen, differs, home},
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::pad::Place;

const HEIGHT: f32 = 66.0;

#[derive(Default)]
pub struct Hint {
    shown: Option<Option<&'static str>>,
    part: Option<Entity>,
    lit: Spring,
    seen: Spring,
}

pub fn hint(
    time: Res<Time>,
    app: Res<App>,
    layout: Res<Layout>,
    place: Res<super::grid::Bottom>,
    screens: Query<(Entity, &Screen)>,
    children: Query<&Children>,
    mut paints: Query<&mut Paint>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut commands: Commands,
    mut memory: Local<Hint>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let words = app.grid_hint();
    if differs(&mut memory.shown, words) {
        if let Some(old) = memory.part.take() {
            commands.entity(old).despawn();
        }
        let screen = screens.iter().find(|(_, screen)| **screen == Screen::Search);
        if let (Some(words), Some((screen, _))) = (words, screen) {
            let node = Node { justify_content: JustifyContent::FlexEnd, ..at(layout.left, 0.0, layout.room, HEIGHT) };
            let around = commands.spawn((node, Pose::default(), Fade(0.0), Pickable::IGNORE, ChildOf(screen))).id();
            commands.entity(around).with_child((second_button(words, Icon::Add), Click(Action::Open(Tab::Settings))));
            memory.part = Some(around);
            memory.seen = Spring::rest(0.0);
        }
    }
    let Some(part) = memory.part else { return };
    memory.lit.follow((app.grid.part == Part::Hint && !app.menu) as u8 as f32, Feel::QUICK, dt);
    if let Some(button) = children.iter_descendants(part).next() {
        light_up(button, memory.lit.at.clamp(0.0, 1.0), &mut paints, &children);
    }
    let y = match layout.kind {
        Kind::Row => layout.screen.y - INSET - HEIGHT - 2.0,
        _ => place.0 + GAP - 10.0,
    };
    let here = Screen::of(&app) == Screen::Search && y < layout.screen.y - INSET - HEIGHT;
    memory.seen.follow(here as u8 as f32, Feel::QUICK, dt);
    home::put(&mut commands, &mut poses, part, Vec2::new(0.0, y), Vec2::ONE);
    if let Ok(mut fade) = fades.get_mut(part) {
        fade.set_if_neq(Fade(memory.seen.at.clamp(0.0, 1.0)));
    }
}

/// What the words in an empty screen say, and what its button does.
type Empty = (String, Option<(&'static str, Icon, Action)>);

fn reason(app: &App) -> Option<Empty> {
    if !app.grid.shown.is_empty() || app.grid.in_tiles() || Screen::of(app) != Screen::Search {
        return None;
    }
    Some(match &app.grid.search {
        _ if app.games.is_empty() && app.loading => ("Looking for your games".into(), None),
        _ if app.games.is_empty() => {
            ("Add your first game".into(), Some(("Add games", Icon::Add, Action::Open(Tab::Add))))
        }
        Some(wanted) => (format!("No game called {}", crate::words::name(wanted.trim())), None),
        None if app.grid.sift.is_some() => ("No game fits".into(), None),
        None if app.grid.count() > 0 => {
            ("No game fits".into(), Some(("Clear the filters", Icon::Again, Action::Sift(Spot::Clear))))
        }
        None if app.grid.filter == Filter::All => ("Nothing here yet".into(), None),
        None => ("Nothing here yet".into(), Some(("All games", Icon::Home, Action::Filter(0)))),
    })
}

#[derive(Default)]
pub struct Nothing {
    shown: Option<Option<Empty>>,
    part: Option<Entity>,
}

pub fn empty(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut memory: Local<Nothing>,
) {
    let now = reason(&app);
    if !differs(&mut memory.shown, now.clone()) {
        return;
    }
    if let Some(mut flow) = memory.part.take().and_then(|part| flows.get_mut(part).ok()) {
        flow.leave(0, Vec2::new(0.0, -30.0));
    }
    let Some((words, button)) = now else { return };
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
    let node = Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        row_gap: px(38),
        ..at(layout.left, layout.screen.y * 0.36, layout.room, 300.0)
    };
    let part = commands.spawn((node, Flow::arrive(1, Vec2::new(0.0, 40.0)), Pickable::IGNORE, ChildOf(screen))).id();
    // It may be about a long search.
    let (words, size) = home::fit(&words, layout.room, &[(52.0, 1), (40.0, 2)]);
    let words = (theme::text(words, size, 700, Color::NONE), LineHeight::RelativeToFont(1.2), Paint(theme::WHITE));
    let shape = (
        TextLayout::new(Justify::Center, LineBreak::WordOrCharacter),
        Node { max_width: px(layout.room), ..default() },
    );
    commands.entity(part).with_child((words, shape));
    if let Some((words, icon, action)) = button {
        commands.entity(part).with_child((main_button(words, icon), Click(action)));
    }
    memory.part = Some(part);
}

/// Words, and the sign of the button that does it.
type Signs = Vec<(Option<Prompt>, String)>;

/// What the buttons do while games are being chosen, and the way back after a collection was deleted.
pub fn signs(
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut shown: Local<(Signs, Option<Entity>)>,
) {
    let on = Screen::of(&app) == Screen::Search && app.choices.is_none();
    let sign = |place, words: &str| (Some(app.prompt(place)), words.to_owned());
    let now: Signs = match (&app.grid.marks, &app.removed) {
        (Some(marks), _) if on => match marks.into {
            Some(_) => {
                vec![sign(Place::Bottom, "Choose"), sign(Place::SmallRight, "Done"), sign(Place::Right, "Cancel")]
            }
            None => vec![
                sign(Place::Bottom, "Choose"),
                sign(Place::Left, "Shelves and collections"),
                sign(Place::Right, "Done"),
            ],
        },
        (_, Some(removed)) if on && app.grid.in_tiles() => {
            vec![
                (None, format!("{} is deleted", crate::words::name(&removed.collection.1.name))),
                sign(Place::Left, "Undo"),
            ]
        }
        _ => vec![],
    };
    if shown.0 == now {
        return;
    }
    let below = Vec2::new(0.0, 90.0);
    if let Some(mut old) = shown.1.take().and_then(|old| flows.get_mut(old).ok()) {
        old.leave(0, below);
    }
    if !now.is_empty()
        && let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search)
    {
        let row = Node {
            position_type: PositionType::Absolute,
            bottom: px(INSET + 30.0),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        };
        let node = Node {
            height: px(66),
            padding: px(30).horizontal(),
            column_gap: px(14),
            align_items: AlignItems::Center,
            ..default()
        };
        let row = commands.spawn((row, Flow::arrive(0, below), ZIndex(3), Pickable::IGNORE, ChildOf(screen))).id();
        let pill = commands.spawn((dark_pill(node), Pickable::IGNORE, ChildOf(row))).id();
        for (index, (button, words)) in now.iter().enumerate() {
            if let Some(button) = button {
                let around = Node { margin: px(if index > 0 { 18 } else { 0 }).left(), ..default() };
                commands.spawn((around, Pickable::IGNORE, ChildOf(pill))).with_child(prompt(
                    *button,
                    34.0,
                    theme::WHITE,
                ));
            }
            commands.entity(pill).with_child(label(words.as_str(), 23.0, 600, theme::WHITE));
        }
        shown.1 = Some(row);
    }
    shown.0 = now;
}
