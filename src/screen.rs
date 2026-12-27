//! Which monitor onlauncher is on, and how much of it.
use crate::state::App;
use bevy::{
    prelude::*,
    window::{Monitor, MonitorSelection, PrimaryMonitor, WindowMode},
};

/// `--windowed` counts for this run only.
fn asked() -> bool {
    std::env::args().any(|arg| arg == "--windowed")
}

/// How the first window opens. The monitors are not known yet at that point.
pub fn first(windowed: bool) -> WindowMode {
    if windowed || asked() { WindowMode::Windowed } else { WindowMode::BorderlessFullscreen(MonitorSelection::Primary) }
}

type Choice = (bool, Option<String>);

/// Follows the settings, and leaves the window alone as long as they stay the same.
pub fn follow(
    mut app: ResMut<App>,
    monitors: Query<(Entity, &Monitor, Has<PrimaryMonitor>)>,
    came: Query<(), Added<Monitor>>,
    mut gone: RemovedComponents<Monitor>,
    mut window: Single<&mut Window>,
    mut last: Local<Option<Choice>>,
) {
    if gone.read().count() > 0 || !came.is_empty() {
        let mut names: Vec<_> = monitors.iter().filter_map(|(_, monitor, _)| monitor.name.clone()).collect();
        names.sort();
        names.dedup();
        app.settings.monitors = names;
        app.touch();
    }
    if monitors.is_empty() {
        return;
    }
    let comfort = &app.config.comfort;
    let choice = (comfort.windowed, comfort.monitor.clone());
    let before = last.replace(choice.clone());
    let first = before.is_none();
    if before.as_ref() == Some(&choice) {
        return;
    }
    let chosen =
        choice.1.as_ref().and_then(|name| monitors.iter().find(|(_, monitor, _)| monitor.name.as_ref() == Some(name)));
    // It already opened the right way, unless it belongs on another monitor.
    if first && (asked() || choice.0 || chosen.is_none_or(|(.., primary)| primary)) {
        return;
    }
    let monitor = chosen.map_or(MonitorSelection::Primary, |(entity, ..)| MonitorSelection::Entity(entity));
    window.mode = if choice.0 { WindowMode::Windowed } else { WindowMode::BorderlessFullscreen(monitor) };
}
