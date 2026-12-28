//! Runs the systems of a screen without a window or graphics card.
use super::Screen;
use crate::state;
use bevy::prelude::*;

pub fn stage(state: state::App, screen: Screen) -> App {
    let mut app = App::new();
    app.insert_resource(state)
        .init_resource::<Time>()
        .init_resource::<UiScale>()
        .init_resource::<crate::motion::Still>()
        .init_resource::<Assets<Image>>()
        .init_resource::<crate::art::Art>()
        .init_resource::<crate::input::Scroll>()
        .init_resource::<crate::worker::Worker>();
    app.add_systems(Last, super::kit::tidy);
    app.world_mut().spawn(Window { resolution: (1920, 1080).into(), ..default() });
    app.world_mut().spawn((screen, Node::default()));
    app
}

pub fn run(app: &mut App, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
        app.update();
    }
}
