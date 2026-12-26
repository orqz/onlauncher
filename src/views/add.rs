//! A small file browser for adding games, ROM folders and emulators.
use super::{Draw, Screen, changed};
use crate::{
    state::App,
    theme::{self, text},
};
use bevy::prelude::*;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, draw.in_set(Draw));
}

fn draw(app: Res<App>, screens: Query<(Entity, &Screen)>, mut commands: Commands, mut seen: Local<u64>) {
    if !changed(&app, &mut seen) || Screen::of(&app) != Screen::Add {
        return;
    }
    let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    commands.entity(root).despawn_related::<Children>().with_child(text("Add", 60.0, 700, theme::PAPER));
}
