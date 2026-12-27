#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! onlauncher: a controller-first home for every game you own.
// Systems ask for what they need in their arguments, so both come with Bevy.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]
mod art;
mod aside;
mod backdrop;
mod camera;
mod choices;
mod clock;
mod combo;
mod direct;
#[cfg(any(debug_assertions, feature = "measure"))]
mod frames;
mod friends;
mod grid;
mod input;
mod lock;
mod motion;
mod online;
mod options;
#[cfg(target_os = "linux")]
mod over;
mod owned;
mod parts;
mod picker;
mod quick;
mod rest;
mod review;
mod rumble;
mod saving;
mod screen;
mod settings;
mod sheet;
#[cfg(any(debug_assertions, feature = "measure"))]
mod shots;
mod sift;
mod single;
mod sound;
mod state;
mod stock;
mod theme;
mod trailer;
mod upkeep;
mod views;
mod words;
mod worker;
mod writing;
mod you;

use bevy::{
    prelude::*,
    render::{
        RenderPlugin,
        settings::{MemoryHints, WgpuSettings},
    },
    window::{ExitCondition, PresentMode, PrimaryWindow},
    winit::{UpdateMode, WinitSettings},
};
use std::time::Duration;
use worker::{Msg, Worker};

fn main() {
    if combo::is_watcher() {
        return combo::watch();
    }
    let wanted = single::wanted();
    let Some(bell) = single::claim(wanted.as_deref()) else { return };
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = onlauncher_core::report::write(&format!("{info}\n{}", std::backtrace::Backtrace::force_capture()));
        usual(info);
    }));
    // A game last started from here may be started from its store next.
    let _ = onlauncher_core::overlay::forget();
    let config = onlauncher_core::Config::load();
    onlauncher_core::overlay::tidy();
    onlauncher_core::typing::tidy(false);
    std::thread::spawn(onlauncher_core::autostart::repair);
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
                mode: screen::first(config.comfort.windowed),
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
            direct::plugin,
            camera::plugin,
            views::plugin,
            sound::plugin,
            trailer::plugin,
        ))
        .add_observer(input::click)
        .add_systems(Startup, |mut app: ResMut<state::App>, worker: Res<Worker>| app.rescan(&worker))
        .add_systems(Startup, |worker: Res<Worker>| {
            worker.run(|| Msg::Layout(onlauncher_core::letters::Layout::of_system()))
        })
        .add_systems(Startup, begin)
        .add_systems(PreUpdate, (scale, look, screen::follow.run_if(any_with_component::<Window>)))
        .add_systems(
            Update,
            (
                input::scroll,
                input::notice,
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
        .add_systems(Last, (quit, saving::finish).chain().after(bevy::window::ExitSystems));
    app.world_mut().resource_mut::<state::App>().wanted = wanted;
    aside::plugin(&mut app, bell);
    rest::plugin(&mut app);
    #[cfg(target_os = "linux")]
    over::plugin(&mut app);
    app.configure_sets(Update, views::Draw.run_if(aside::is_here));
    #[cfg(any(debug_assertions, feature = "measure"))]
    app.add_plugins((shots::plugin, frames::plugin));
    app.run();
    onlauncher_core::typing::tidy(true);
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

fn scale(window: Single<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let wanted = fit(window.width(), window.height());
    if (scale.0 - wanted).abs() > 0.001 {
        scale.0 = wanted;
    }
}

/// Opens the screen that the user starts with, and welcomes those who are new.
fn begin(mut app: ResMut<state::App>, worker: Res<Worker>) {
    words::speak(app.config.comfort.language);
    let tab = match app.config.comfort.start {
        onlauncher_core::Start::Home => return welcome(&mut app),
        onlauncher_core::Start::Games => state::Tab::Search,
        onlauncher_core::Start::Deals => state::Tab::Deals,
    };
    app.open_tab(tab, &worker);
}

fn welcome(app: &mut state::App) {
    // Whoever has settings knows their way.
    let new = !onlauncher_core::data_dir().join("config.json").exists();
    if new && !app.config.comfort.welcomed && !onlauncher_core::desk::is_scripted() {
        app.open_sheet(sheet::Page::Tour(0));
    }
}

fn look(
    app: Res<state::App>,
    mut still: ResMut<motion::Still>,
    mut contrast: ResMut<parts::Contrast>,
    mut size: ResMut<theme::TextSize>,
) {
    still.set_if_neq(motion::Still(app.config.reduce_motion));
    contrast.set_if_neq(parts::Contrast(app.config.comfort.contrast));
    size.set_if_neq(theme::TextSize(app.config.comfort.text_size));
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
    app.removed.take_if(|removed| {
        removed.left -= time.delta_secs();
        removed.left <= 0.0
    });
    app.check_saving();
    if app.toast.is_none()
        && !app.loading
        && let Some(words) = onlauncher_core::damage()
    {
        app.say(words);
    }
    if let Some((_, left)) = &mut app.toast {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            app.toast = None;
            app.touch();
        }
    }
}
