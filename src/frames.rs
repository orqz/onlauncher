//! Writes down how long every frame took and what happened in it, to find what makes the interface stutter.
//!
//! `ONLAUNCHER_FRAMES=/tmp/frames.csv` turns it on. The step `case:name` in a screenshot script names the rows after it.
use crate::state;
use bevy::{
    diagnostic::DiagnosticsStore,
    prelude::*,
    render::{Render, RenderApp, RenderSystems, diagnostic::RenderDiagnosticsPlugin, view::window::prepare_windows},
    text::TextLayoutInfo,
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};

/// What the rows are about, such as `idle`.
#[derive(Resource, Default)]
pub struct Case(pub String);

#[derive(Resource)]
struct Log {
    file: BufWriter<File>,
    begun: Instant,
    /// Time since the frame before, in milliseconds.
    between: f32,
    entities: i64,
    revision: u64,
}

/// Microseconds the render world worked, and waited for the screen. It runs beside the main world.
static RENDER: AtomicU64 = AtomicU64::new(0);
static WAIT: AtomicU64 = AtomicU64::new(0);
static STARTED: Mutex<[Option<Instant>; 2]> = Mutex::new([None; 2]);

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Case>();
    let Some(path) = std::env::var_os("ONLAUNCHER_FRAMES") else { return };
    let mut file = match File::create(&path) {
        Ok(file) => BufWriter::new(file),
        Err(error) => return error!("Can't write {}: {error}", path.display()),
    };
    let _ = writeln!(
        file,
        "case,between_ms,main_ms,render_ms,wait_ms,gpu_ms,seen_dt_ms,pictures,atlases,texts,entities,changed"
    );
    let log = Log { file, begun: Instant::now(), between: 0.0, entities: 0, revision: 0 };
    app.insert_resource(log)
        .add_plugins(RenderDiagnosticsPlugin)
        .add_systems(First, begin.before(bevy::time::TimeSystems))
        .add_systems(Last, end);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(
            Render,
            (
                (|| start(0)).before(RenderSystems::ExtractCommands),
                (|| start(1)).before(prepare_windows).after(RenderSystems::ExtractCommands),
                (|| stop(1, &WAIT)).after(prepare_windows).before(RenderSystems::Render),
                (|| stop(0, &RENDER)).after(RenderSystems::PostCleanup),
            ),
        );
    }
}

fn start(which: usize) {
    if let Ok(mut started) = STARTED.lock() {
        started[which] = Some(Instant::now());
    }
}

fn stop(which: usize, total: &AtomicU64) {
    if let Some(start) = STARTED.lock().ok().and_then(|mut started| started[which].take()) {
        total.store(start.elapsed().as_micros() as u64, Relaxed);
    }
}

fn begin(mut log: ResMut<Log>) {
    let now = Instant::now();
    log.between = (now - log.begun).as_secs_f32() * 1000.0;
    log.begun = now;
}

fn end(
    mut log: ResMut<Log>,
    case: Res<Case>,
    time: Res<Time>,
    app: Res<state::App>,
    diagnostics: Res<DiagnosticsStore>,
    mut events: MessageReader<AssetEvent<Image>>,
    texts: Query<(), Changed<TextLayoutInfo>>,
    entities: Query<Entity>,
) {
    let main = log.begun.elapsed().as_secs_f32() * 1000.0;
    let (mut pictures, mut atlases) = (0, 0);
    for event in events.read() {
        pictures += matches!(event, AssetEvent::Added { .. }) as u32;
        // Only the pages that hold letters ever change.
        atlases += matches!(event, AssetEvent::Modified { .. }) as u32;
    }
    let entities = entities.iter().len() as i64;
    let spans = diagnostics.iter().filter(|d| d.path().as_str().ends_with("elapsed_gpu"));
    let gpu: f64 = spans.filter_map(|d| d.value()).sum();
    let wait = WAIT.load(Relaxed) as f32 / 1000.0;
    let render = RENDER.load(Relaxed) as f32 / 1000.0 - wait;
    let (between, before, revision) = (log.between, log.entities, log.revision);
    let dt = time.delta_secs() * 1000.0;
    let _ = writeln!(
        log.file,
        "{},{between:.3},{main:.3},{render:.3},{wait:.3},{gpu:.3},{dt:.3},{pictures},{atlases},{},{},{}",
        case.0,
        texts.iter().count(),
        entities - before,
        (revision != app.revision) as u8,
    );
    log.entities = entities;
    log.revision = app.revision;
}
