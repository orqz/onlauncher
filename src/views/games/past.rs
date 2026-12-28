//! Earlier searches, next to an empty search.
use super::{BAR, TOP};
use crate::{
    grid::Part,
    input::Click,
    motion::{Feel, Spring},
    parts::{Flow, at, outlined_button},
    state::{Action, App, Tab},
    theme,
    views::{Screen, kit::Kit},
    words::name,
};
use bevy::prelude::*;

/// To the right of the text cursor, the count and the first letters.
const LEFT: f32 = theme::EDGE + 330.0;
const HEIGHT: f32 = 56.0;

#[derive(Default)]
pub struct Past {
    words: Vec<String>,
    row: Option<Entity>,
    /// The buttons and their highlight.
    buttons: Vec<(Entity, Spring)>,
}

pub fn update(app: Res<App>, screens: Query<(Entity, &Screen)>, mut kit: Kit, mut memory: Local<Past>) {
    let memory = &mut *memory;
    let words: Vec<String> = app.past_searches().filter(|_| app.tab == Tab::Search).map(String::from).collect();
    if words != memory.words {
        if let Some(row) = memory.row.take() {
            kit.leave(row, 0, Vec2::new(0.0, -40.0));
        }
        memory.buttons.clear();
        if let Some((screen, _)) =
            screens.iter().find(|(_, screen)| **screen == Screen::Search).filter(|_| !words.is_empty())
        {
            let row = Node { column_gap: px(14), align_items: AlignItems::Center, ..at(LEFT, TOP, 1000.0, BAR) };
            let row = kit
                .commands
                .spawn((row, Flow::arrive(3, Vec2::new(0.0, -150.0)), ZIndex(1), Pickable::IGNORE, ChildOf(screen)))
                .id();
            for (index, words) in words.iter().enumerate() {
                let node = Node { height: px(HEIGHT), padding: px(24).horizontal(), flex_shrink: 0.0, ..default() };
                let button = kit
                    .commands
                    .spawn((outlined_button(&name(words), node), Click(Action::Past(index)), ChildOf(row)))
                    .id();
                memory.buttons.push((button, Spring::rest(0.0)));
            }
            memory.row = Some(row);
        }
        memory.words = words;
    }
    let dt = kit.dt();
    for (index, (button, lit)) in memory.buttons.iter_mut().enumerate() {
        let on = app.grid.part == Part::Past && app.grid.past == index && !app.menu;
        lit.follow(on as u8 as f32, kit.still.feel(Feel::QUICK), dt);
        kit.light_up(*button, lit.at.clamp(0.0, 1.0));
    }
}
