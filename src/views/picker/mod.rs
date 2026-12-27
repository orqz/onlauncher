//! "What should I play?": a sentence with three words to change, a row of covers that runs and lands on one game,
//! and that game.
mod ask;
mod result;
mod row;

use super::{Draw, Screen, Slide};
use crate::{
    backdrop::{Boot, Stage},
    motion::{Feel, Spring, Still},
    picker::Step,
    state::App,
};
use bevy::prelude::*;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_plugins(row::plugin).add_systems(
        Update,
        (ask::update, row::update, result::update, stage).chain().in_set(Draw).after(super::switch).run_if(ready),
    );
}

/// Also while the screen is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Picker && slide.seen() > 0.0);
    boot.ready() && (leaving || app.picker.is_some())
}

/// The art behind it is blurred until a game is found, and then comes out of the middle.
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
    // On the way out it stays as it is.
    if let Some(step) = step {
        found.follow((step == Step::Result) as u8 as f32, still.feel(Feel::from(9.0)), time.delta_secs().min(0.05));
        if step == Step::Result {
            (stage.origin, stage.travel) = (window.size() / scale.0 / 2.0, Vec2::ZERO);
        }
    }
    let found = found.at.clamp(0.0, 1.0);
    stage.blur = stage.blur.max(seen * (1.0 - found));
    stage.veil = stage.veil.max(Vec2::new(0.42, 0.3) * seen * (1.0 - found));
    stage.shade = stage.shade.max(1.25 * seen * found);
}
