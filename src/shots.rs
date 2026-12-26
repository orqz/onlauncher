//! Takes screenshots from a script, to check the look without touching a controller.
//!
//! `ONLAUNCHER_SHOTS` is a list such as `wait:3,shot:/tmp/a.png,right,accept,shot:/tmp/b.png`.
//! `ONLAUNCHER_GAMES` can name a JSON file with games to show in place of the real library.
use crate::{
    state::{Action, App, Strip, Tab},
    worker::{Msg, Worker},
};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use std::collections::VecDeque;

#[derive(Resource)]
struct Script {
    steps: VecDeque<String>,
    wait: f32,
}

pub fn plugin(app: &mut bevy::app::App) {
    let Ok(script) = std::env::var("ONLAUNCHER_SHOTS") else { return };
    app.insert_resource(Script { steps: script.split(',').map(String::from).collect(), wait: 0.0 })
        .add_systems(PreUpdate, (games, step).chain());
}

/// Swaps the games in once the real scan is done, so it can't replace them.
fn games(mut app: ResMut<App>, mut done: Local<bool>) {
    if *done || app.loading {
        return;
    }
    *done = true;
    let Some(path) = std::env::var_os("ONLAUNCHER_GAMES") else { return };
    let games = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    app.receive(Msg::Library(games.expect("ONLAUNCHER_GAMES must be a JSON list of games")));
}

fn step(
    time: Res<Time<Real>>,
    worker: Res<Worker>,
    mut script: ResMut<Script>,
    mut app: ResMut<App>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    script.wait -= time.delta_secs();
    if script.wait > 0.0 {
        return;
    }
    let Some(step) = script.steps.pop_front() else {
        exit.write(AppExit::Success);
        return;
    };
    let (name, value) = step.split_once(':').unwrap_or((&step, ""));
    // Long enough for a screenshot to be written, or for the interface to settle.
    script.wait = 0.4;
    let action = match name {
        "wait" => {
            script.wait = value.parse().unwrap_or(1.0);
            return;
        }
        "shot" => {
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(value.to_owned()));
            return;
        }
        "say" => return app.say(value),
        "left" => Action::Left,
        "right" => Action::Right,
        "up" => Action::Up,
        "down" => Action::Down,
        "accept" => Action::Accept,
        "back" => Action::Back,
        "view" => Action::PickOn(Strip::Screenshots, value.parse().unwrap_or(0)),
        "filter" => Action::Filter(value.parse().unwrap_or(0)),
        "library" => Action::Open(Tab::Library),
        "deals" => Action::Open(Tab::Deals),
        "add" => Action::Open(Tab::Add),
        _ => return error!("Unknown step {step}"),
    };
    // `right:0.05` moves on sooner, to catch animations half way.
    if name != "filter" {
        script.wait = value.parse().unwrap_or(script.wait);
    }
    app.act(action, &worker);
}
