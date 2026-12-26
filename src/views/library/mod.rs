//! The library: one row of covers, with the selected game above it.
mod filters;
mod header;
mod row;
mod words;

use super::{BOTTOM, Draw, Screen};
use crate::{backdrop::Boot, state::App};
use bevy::prelude::*;

/// Size of the selected cover, and of the others.
const LARGE: Vec2 = Vec2::new(256.0, 384.0);
const SMALL: Vec2 = Vec2::new(172.0, 258.0);
const ROW_BOTTOM: f32 = BOTTOM + 28.0;
const HEADER_BOTTOM: f32 = ROW_BOTTOM + LARGE.y + 30.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(PostStartup, setup).add_systems(
        Update,
        (row::update, header::update, header::fade, filters::list, filters::slide).chain().in_set(Draw).run_if(visible),
    );
}

fn visible(app: Res<App>) -> bool {
    Screen::of(&app) == Screen::Library
}

fn setup(screens: Query<(Entity, &Screen)>, mut commands: Commands) {
    let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Library) else { return };
    commands.entity(root).with_children(|root| {
        row::spawn(root);
        header::spawn(root);
        filters::spawn(root);
    });
}

/// Time to animate by. Nothing moves until the start-up sequence shows the screen.
fn step(time: &Time, boot: &Boot) -> f32 {
    if boot.0 < 1.6 { 0.0 } else { time.delta_secs().min(0.05) }
}

/// Notices when the library comes back after another screen, by the frames it missed.
fn returned(time: &Time, last: &mut f32) -> bool {
    let now = time.elapsed_secs();
    let gap = now - std::mem::replace(last, now);
    gap > time.delta_secs() * 1.5 + 0.001
}
