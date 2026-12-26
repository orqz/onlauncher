//! Current offers from many stores.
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
    if !changed(&app, &mut seen) || Screen::of(&app) != Screen::Deals {
        return;
    }
    let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    commands.entity(root).despawn_related::<Children>().with_child(text("Deals", 60.0, 700, theme::PAPER));
}
