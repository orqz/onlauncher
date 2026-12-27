#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! onlauncher: a controller-first home for every game you own.
// Systems ask for what they need in their arguments, so both come with Bevy.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]
mod art;
mod aside;
mod backdrop;
mod clock;
#[cfg(any(debug_assertions, feature = "measure"))]
mod frames;
mod friends;
mod grid;
mod input;
mod motion;
mod online;
#[cfg(target_os = "linux")]
mod over;
mod owned;
mod parts;
mod quick;
mod rest;
mod rumble;
mod settings;
#[cfg(any(debug_assertions, feature = "measure"))]
mod shots;
mod single;
mod sound;
mod state;
mod theme;
mod trailer;
mod views;
mod worker;
mod writing;
mod you;

use bevy::{
    prelude::*,
    render::{
        RenderPlugin,
        settings::{MemoryHints, WgpuSettings},
    },
    window::{ExitCondition, MonitorSelection, PresentMode, WindowMode},
    winit::{UpdateMode, WinitSettings},
};
use std::time::Duration;
use worker::{Msg, Worker};

fn main() {
    let windowed = std::env::args().any(|a| a == "--windowed");
    let Some(bell) = single::claim() else { return };
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = onlauncher_core::report::write(&format!("{info}\n{}", std::backtrace::Backtrace::force_capture()));
        usual(info);
    }));
    // A game last started from here may be started from its store next.
    let _ = onlauncher_core::overlay::forget();
    let mut app = App::new();
    let mut plugins = DefaultPlugins
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: "onlauncher".into(),
                // Desktops find the icon by this.
                name: Some("onlauncher".into()),
                // Never tears, not even when a frame is late.
                present_mode: PresentMode::Fifo,
                resolution: (1600, 900).into(),
                mode: if windowed {
                    WindowMode::Windowed
                } else {
                    WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
                },
                ..default()
            }),
            // Closing the window to make room for a game is not the end; `aside` tells the two apart.
            exit_condition: ExitCondition::DontExit,
            ..default()
        })
        // Takes graphics memory in small steps instead of large blocks that a game could use.
        .set(RenderPlugin {
            render_creation: WgpuSettings { memory_hints: MemoryHints::MemoryUsage, ..default() }.into(),
            ..default()
        });
    // A script plays by itself. The controller next to this PC may be in use for something else.
    if onlauncher_core::desk::is_scripted() {
        plugins = plugins.disable::<bevy::gilrs::GilrsPlugin>();
    }
    app.add_plugins(plugins)
        // Barely runs while a game is in front.
        .insert_resource(WinitSettings {
            focused_mode: UpdateMode::Continuous,
            unfocused_mode: UpdateMode::reactive_low_power(Duration::from_millis(500)),
        })
        .insert_resource(ClearColor(theme::GROUND))
        .init_resource::<state::App>()
        .init_resource::<Worker>()
        .init_resource::<input::Scroll>()
        .init_resource::<friends::Friends>()
        .init_resource::<online::Online>()
        .add_plugins((
            theme::plugin,
            motion::plugin,
            art::plugin,
            parts::plugin,
            backdrop::plugin,
            views::plugin,
            sound::plugin,
            trailer::plugin,
        ))
        .add_observer(input::click)
        .add_systems(Startup, |mut app: ResMut<state::App>, worker: Res<Worker>| app.rescan(&worker))
        .add_systems(Startup, |worker: Res<Worker>| {
            worker.run(|| Msg::Layout(onlauncher_core::letters::Layout::of_system()))
        })
        .add_systems(PreUpdate, (scale, reduce_motion))
        .add_systems(
            Update,
            (
                input::scroll,
                input::write,
                input::read,
                receive,
                settings::tend,
                quick::tend,
                writing::tend,
                state::prices::tend,
                online::update,
                rumble::follow,
            )
                .chain()
                .before(views::Draw),
        )
        .add_systems(Last, quit);
    aside::plugin(&mut app, bell);
    rest::plugin(&mut app);
    #[cfg(target_os = "linux")]
    over::plugin(&mut app);
    app.configure_sets(Update, views::Draw.run_if(aside::is_here));
    #[cfg(any(debug_assertions, feature = "measure"))]
    app.add_plugins((shots::plugin, frames::plugin));
    app.run();
}

fn quit(app: Res<state::App>, mut exit: MessageWriter<AppExit>) {
    if app.quit {
        exit.write(AppExit::Success);
    }
}

/// Everything is laid out for a 1080-unit tall screen, then scaled to fit.
fn fit(width: f32, height: f32) -> f32 {
    (height / 1080.0).min(width / 1500.0).max(0.3)
}

fn scale(window: Single<&Window>, mut scale: ResMut<UiScale>) {
    let wanted = fit(window.width(), window.height());
    if (scale.0 - wanted).abs() > 0.001 {
        scale.0 = wanted;
    }
}

fn reduce_motion(app: Res<state::App>, mut still: ResMut<motion::Still>) {
    still.set_if_neq(motion::Still(app.config.reduce_motion));
}

fn receive(
    time: Res<Time>,
    worker: Res<Worker>,
    mut app: ResMut<state::App>,
    mut art: ResMut<art::Art>,
    mut online: ResMut<online::Online>,
    mut friends: ResMut<friends::Friends>,
    mut images: ResMut<Assets<Image>>,
) {
    for msg in worker.take(4) {
        match msg {
            Msg::Picture(key, picture) => {
                art.store(key, picture, &mut images);
            }
            Msg::FriendArt(appid, art) => online.art(appid, art, &mut friends, &app),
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
