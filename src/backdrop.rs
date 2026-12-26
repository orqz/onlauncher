//! The full-screen art behind everything, and the switch in the logo.
use crate::{art::Art, state::App, theme, worker::Worker};
use bevy::{
    asset::embedded_asset, prelude::*, reflect::TypePath, render::render_resource::AsBindGroup, shader::ShaderRef,
};

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct Backdrop {
    #[uniform(0)]
    state: Vec4,
    #[uniform(1)]
    has_art: Vec4,
    #[uniform(2)]
    old_tint: Vec4,
    #[uniform(3)]
    new_tint: Vec4,
    #[texture(4)]
    #[sampler(5)]
    old_art: Handle<Image>,
    #[texture(6)]
    #[sampler(7)]
    new_art: Handle<Image>,
}

impl UiMaterial for Backdrop {
    fn fragment_shader() -> ShaderRef {
        "embedded://onlauncher/shaders/backdrop.wesl".into()
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct Mark {
    #[uniform(0)]
    state: Vec4,
}

impl UiMaterial for Mark {
    fn fragment_shader() -> ShaderRef {
        "embedded://onlauncher/shaders/mark.wesl".into()
    }
}

/// Seconds since start, driving the switch-on sequence.
#[derive(Resource, Default)]
pub struct Boot(pub f32);

impl Boot {
    pub fn progress(&self, start: f32, length: f32) -> f32 {
        let t = ((self.0 - start) / length).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// The switch shown large while starting; it travels to the corner.
#[derive(Component)]
struct Logo;

pub fn plugin(app: &mut bevy::app::App) {
    embedded_asset!(app, "shaders/backdrop.wesl");
    embedded_asset!(app, "shaders/mark.wesl");
    app.add_plugins((UiMaterialPlugin::<Backdrop>::default(), UiMaterialPlugin::<Mark>::default()))
        .init_resource::<Boot>()
        .add_systems(Startup, setup)
        .add_systems(Update, (paint, start_up));
}

fn setup(mut commands: Commands, mut backdrops: ResMut<Assets<Backdrop>>, mut marks: ResMut<Assets<Mark>>) {
    commands.spawn(Camera2d);
    let ink = theme::INK.to_linear().to_vec4();
    commands.spawn((
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
        MaterialNode(backdrops.add(Backdrop {
            // Starts with a finished change, ready for the first game.
            state: Vec4::X,
            has_art: Vec4::ZERO,
            old_tint: ink,
            new_tint: ink,
            old_art: default(),
            new_art: default(),
        })),
        Pickable::IGNORE,
        GlobalZIndex(-10),
    ));
    commands.spawn((
        Logo,
        Node {
            position_type: PositionType::Absolute,
            left: px(EDGE_LOGO),
            top: px(44),
            width: px(76),
            height: px(56),
            ..default()
        },
        MaterialNode(marks.add(Mark { state: Vec4::ZERO })),
        UiTransform::default(),
        Pickable::IGNORE,
        GlobalZIndex(20),
    ));
}

const ART_PIXELS: u32 = 3840;
const EDGE_LOGO: f32 = theme::EDGE - 12.0;

fn start_up(
    time: Res<Time>,
    mut boot: ResMut<Boot>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    logo: Single<(&MaterialNode<Mark>, &mut UiTransform), With<Logo>>,
    mut marks: ResMut<Assets<Mark>>,
) {
    if boot.0 > 4.0 {
        return;
    }
    // Capped, so a slow first frame doesn't skip the sequence.
    boot.0 += time.delta_secs().min(0.033);
    let (material, mut transform) = logo.into_inner();
    let away = 1.0 - boot.progress(1.15, 0.75);
    let size = Vec2::new(window.width(), window.height()) / scale.0;
    let offset = size / 2.0 - Vec2::new(EDGE_LOGO + 38.0, 72.0);
    transform.translation = Val2::px(offset.x * away, offset.y * away);
    transform.scale = Vec2::splat(1.0 + 2.6 * away);
    if let Some(mut mark) = marks.get_mut(&material.0) {
        mark.state = Vec4::new(boot.progress(0.55, 0.3), boot.progress(0.0, 0.35), 0.0, 0.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint(
    time: Res<Time>,
    boot: Res<Boot>,
    mut app: ResMut<App>,
    mut art: ResMut<Art>,
    worker: Res<Worker>,
    node: Single<&MaterialNode<Backdrop>>,
    mut materials: ResMut<Assets<Backdrop>>,
    mut shown: Local<String>,
    mut waiting: Local<bool>,
) {
    let Some(mut material) = materials.get_mut(&node.0) else { return };
    let dt = time.delta_secs().min(0.05);
    app.settle += dt;
    // A change that is waiting hurries the current one along, so nothing ever jumps.
    let hurry = if *waiting { 3.5 } else { 1.0 };
    material.state.x = (material.state.x + dt * hurry / 1.1).min(1.0);
    material.state.y = time.elapsed_secs();
    let dim = if app.game().is_none() { app.dim().max(0.8) } else { app.dim() };
    material.state.z = theme::approach(material.state.z, dim, 7.0, dt);
    // The art moves closer together with the game page.
    material.has_art.z = theme::approach(material.has_art.z, app.page_open as u8 as f32, 6.0, dt);
    material.state.w = boot.progress(0.75, 1.1);

    // Wait for the selection to rest, so scrolling past games stays calm.
    if app.settle < 0.16 {
        return;
    }
    let Some(game) = app.game() else { return };
    let path = app.hero(game);
    let picture = path.as_ref().and_then(|p| art.get(p, ART_PIXELS, &worker));
    if app.settle > 0.5 {
        for near in [app.selected.wrapping_sub(1), app.selected + 1] {
            if let Some(path) = app.shown.get(near).and_then(|&i| app.hero(&app.games[i])) {
                art.get(&path, ART_PIXELS, &worker);
            }
        }
    }
    let loading = picture.is_none() && path.as_ref().is_some_and(|p| !art.failed(p));
    let key = format!("{}{}", game.id, picture.is_some());
    *waiting = *shown != key;
    if *waiting && !loading && material.state.x >= 1.0 {
        *waiting = false;
        *shown = key;
        material.old_art = material.new_art.clone();
        material.old_tint = material.new_tint;
        material.has_art.x = material.has_art.y;
        material.new_tint = theme::tint(&game.title).to_linear().to_vec4();
        material.has_art.y = picture.is_some() as u8 as f32;
        material.new_art = picture.unwrap_or_default();
        material.state.x = 0.0;
    }
}
