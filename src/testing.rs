//! Helpers for tests all over the app.
use crate::{
    state::{Action, App},
    worker::Worker,
};
use onlauncher_core::{Game, LaunchTarget, Source};

/// Presses one button after the other.
pub fn go(app: &mut App, actions: &[Action]) {
    actions.iter().for_each(|&action| app.act(action, &Worker::default()));
}

pub fn game(id: &str, title: &str, source: Source) -> Game {
    Game::new(id, title, source, LaunchTarget::Uri(String::new()))
}
