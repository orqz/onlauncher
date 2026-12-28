//! "What should I play?": a sentence with three words to change, a row of covers that spins and stops at one game, and
//! that game.
mod ask;
mod result;
mod row;

use super::{Draw, Screen, Slide};
use crate::{
    backdrop::Stage,
    motion::{Feel, Spring, Still, passed},
    picker::Step,
    state::App,
    views::drawn,
};
use bevy::prelude::*;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_plugins(row::plugin).add_systems(
        Update,
        (ask::update, row::update, result::update, stage)
            .chain()
            .in_set(Draw)
            .after(super::switch)
            .run_if(drawn(Screen::Picker)),
    );
}

/// The art behind it is blurred until a game is found, and then opens from the centre.
fn stage(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(&Screen, &Slide)>,
    mut stage: ResMut<Stage>,
    mut found: Local<Spring>,
) {
    let seen = screens.iter().find(|(screen, _)| **screen == Screen::Picker).map_or(0.0, |(_, slide)| slide.seen());
    let step = app.picker.as_ref().map(|picker| picker.step);
    // While the screen leaves, it stays as it is.
    if let Some(step) = step {
        found.follow((step == Step::Result) as u8 as f32, still.feel(Feel::from(9.0)), passed(&time));
        if step == Step::Result {
            (stage.origin, stage.travel) = (window.size() / scale.0 / 2.0, Vec2::ZERO);
        }
    }
    let found = found.at.clamp(0.0, 1.0);
    stage.blur = stage.blur.max(seen * (1.0 - found));
    stage.veil = stage.veil.max(Vec2::new(0.42, 0.3) * seen * (1.0 - found));
    stage.shade = stage.shade.max(1.25 * seen * found);
}
