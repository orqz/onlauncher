#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! onlauncher: a controller-first home for every game you own.
mod art;
mod backdrop;
mod input;
#[cfg(debug_assertions)]
mod shots;
mod state;
mod theme;
mod views;
mod worker;

use bevy::{
    prelude::*,
    window::{MonitorSelection, PresentMode, WindowMode},
    winit::{UpdateMode, WinitSettings},
};
use std::time::Duration;
use worker::{Msg, Worker};

fn main() {
    let windowed = std::env::args().any(|a| a == "--windowed");
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "onlauncher".into(),
            present_mode: PresentMode::AutoVsync,
            resolution: (1600, 900).into(),
            mode: if windowed {
                WindowMode::Windowed
            } else {
                WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
            },
            ..default()
        }),
        ..default()
    }))
    // Barely runs while a game is in front.
    .insert_resource(WinitSettings {
        focused_mode: UpdateMode::Continuous,
        unfocused_mode: UpdateMode::reactive_low_power(Duration::from_millis(500)),
    })
    .insert_resource(ClearColor(Color::BLACK))
    .init_resource::<state::App>()
    .init_resource::<Worker>()
    .init_resource::<art::Art>()
    .add_plugins((backdrop::plugin, views::plugin))
    .add_observer(input::click)
    .add_systems(Startup, |mut app: ResMut<state::App>, worker: Res<Worker>| app.rescan(&worker))
    .add_systems(PreUpdate, scale)
    .add_systems(Update, ((input::read, receive).chain().before(views::Draw), theme::reveal.after(views::Draw)));
    #[cfg(debug_assertions)]
    app.add_plugins(shots::plugin);
    app.run();
}

/// Everything is laid out for a 1080-unit tall screen, then scaled to fit.
fn scale(window: Single<&Window>, mut scale: ResMut<UiScale>) {
    let wanted = (window.height() / 1080.0).min(window.width() / 1500.0).max(0.3);
    if (scale.0 - wanted).abs() > 0.001 {
        scale.0 = wanted;
    }
}

fn receive(
    time: Res<Time>,
    worker: Res<Worker>,
    mut app: ResMut<state::App>,
    mut art: ResMut<art::Art>,
    mut images: ResMut<Assets<Image>>,
) {
    for msg in worker.take(4) {
        match msg {
            Msg::Picture(path, picture) => {
                art.store(path, picture, &mut images);
            }
            msg => app.receive(msg),
        }
    }
    app.fetch(&worker);
    if let Some((_, left)) = &mut app.toast {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            app.toast = None;
            app.touch();
        }
    }
}
