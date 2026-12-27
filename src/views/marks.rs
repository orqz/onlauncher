//! What happens in the moment a game gets a star or goes to another shelf.
use crate::{
    camera::Camera,
    input::Click,
    motion::Still,
    parts::{Drawn, Pop},
    state::{Action, App},
};
use bevy::prelude::*;
use onlauncher_core::Shelf;

/// The game, whether it is a favourite, and its shelf.
type Seen = (String, bool, Shelf);

pub fn mark(
    app: Res<App>,
    still: Res<Still>,
    mut camera: ResMut<Camera>,
    buttons: Query<(Entity, &Click, &UiGlobalTransform, &InheritedVisibility)>,
    children: Query<&Children>,
    icons: Query<(), With<Drawn>>,
    mut commands: Commands,
    mut last: Local<Option<Seen>>,
) {
    let Some(game) = app.front_game() else {
        *last = None;
        return;
    };
    let (starred, shelf) = (app.favourite(game), app.shelf(game));
    if last.as_ref().is_some_and(|(id, star, on)| *id == game.id && *star == starred && *on == shelf) {
        return;
    }
    let before = last.replace((game.id.clone(), starred, shelf));
    // Another game just has other marks.
    let Some((_, star, on)) = before.filter(|(id, ..)| *id == game.id) else { return };
    for (button, Click(action), place, seen) in &buttons {
        let pop: fn() -> Pop = match action {
            Action::Favourite if starred && !star => Pop::jump,
            Action::Shelf if shelf != on && shelf != Shelf::None => Pop::stamp,
            _ => continue,
        };
        if !seen.get() {
            continue;
        }
        for icon in children.iter_descendants(button).filter(|part| icons.contains(*part)) {
            commands.entity(icon).insert(pop());
        }
        // A game that is finished deserves more than a word: it goes through the whole picture.
        if shelf == Shelf::Finished && on != shelf && matches!(action, Action::Shelf) && !still.0 {
            camera.drop_at(place.translation);
        }
    }
}
