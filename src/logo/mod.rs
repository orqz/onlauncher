//! The logo: in its corner, on the window, and in the start-up animation. Its files are here and in `assets/logo`.
//!
//! The cat is a placeholder. A replacement needs a `spawn` that draws it, and a start-up animation.
mod story;

use crate::{
    backdrop::Boot,
    input::Click,
    motion::Still,
    parts::{Exit, Pose, Press, at},
    state::{Action, App, Tab},
    views::{Draw, shell},
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    ecs::{lifecycle::HookContext, world::DeferredWorld},
    prelude::*,
    reflect::TypePath,
    render::{
        RenderApp,
        render_resource::{AsBindGroup, Extent3d, PipelineCache, ShaderType, TextureDimension, TextureFormat},
    },
    shader::ShaderRef,
};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use story::{Cast, Story};

pub const SIZE: f32 = 76.0;
/// Size of one unit of the drawing in the corner, and units of the canvas around it.
const UNIT: f32 = 38.0 / 186.0;
const CANVAS: f32 = 560.0;
/// From the centre of the drawing to that of the circle.
const BELOW: f32 = 40.0;

#[derive(Component)]
#[require(Mark)]
struct Logo;

/// A node that shows the logo.
#[derive(Component, Default)]
#[component(on_add = draw)]
pub struct Mark;

#[derive(Resource)]
struct Drawing(Handle<Cat>);

fn draw(mut world: DeferredWorld, place: HookContext) {
    let Some(cat) = world.get_resource::<Drawing>().map(|drawing| drawing.0.clone()) else { return };
    if let Some(mut node) = world.get_mut::<Node>(place.entity) {
        (node.width, node.height) = (px(SIZE), px(SIZE));
    }
    let canvas = CANVAS * UNIT;
    let from = (SIZE - canvas) / 2.0;
    let drawing = (at(from, from - BELOW * UNIT, canvas, canvas), MaterialNode(cat), Pickable::IGNORE);
    world.commands().entity(place.entity).with_child(drawing);
}

#[derive(ShaderType, Clone, Copy, PartialEq, Debug, Default)]
struct Look {
    body: Vec4,
    head: Vec4,
    paws: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Cat {
    #[uniform(0)]
    look: Look,
    #[texture(1)]
    #[sampler(2)]
    shapes: Handle<Image>,
}

impl UiMaterial for Cat {
    fn fragment_shader() -> ShaderRef {
        "embedded://onlauncher/logo/cat.wesl".into()
    }
}

/// Whether the graphics card has everything that is on screen.
static DRAWN: AtomicBool = AtomicBool::new(false);

pub fn is_drawn() -> bool {
    DRAWN.load(Relaxed)
}

pub fn plugin(app: &mut bevy::app::App) {
    embedded_asset!(app, "cat.wesl");
    app.add_plugins(UiMaterialPlugin::<Cat>::default())
        .add_systems(Startup, spawn)
        .add_systems(Update, act.in_set(Draw))
        .add_systems(Update, set_window_icon);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(ExtractSchedule, |pipelines: Res<PipelineCache>| {
            DRAWN.store(pipelines.waiting_pipelines().next().is_none(), Relaxed);
        });
    }
}

fn picture(file: &[u8]) -> image::RgbaImage {
    image::load_from_memory(file).map(|picture| picture.into_rgba8()).unwrap_or_default()
}

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut cats: ResMut<Assets<Cat>>) {
    let shapes = picture(include_bytes!("../../assets/logo/cat.png"));
    let size = Extent3d { width: shapes.width().max(1), height: shapes.height().max(1), depth_or_array_layers: 1 };
    // These are distances and not colours, so no colour space applies.
    let shapes = Image::new(
        size,
        TextureDimension::D2,
        shapes.into_raw(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    let cat = cats.add(Cat { look: Look::default(), shapes: images.add(shapes) });
    commands.insert_resource(Drawing(cat));
    let node = at(shell::EDGE, shell::TOP, SIZE, SIZE);
    let node = Node { border_radius: BorderRadius::MAX, ..node };
    let button = (Logo, node, Pose::default(), Press::default(), Click(Action::Open(Tab::Library)));
    commands.spawn((button, Exit::towards(0, Vec2::new(0.0, -200.0)), GlobalZIndex(20)));
}

fn act(
    time: Res<Time>,
    boot: Res<Boot>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut pose: Single<&mut Pose, With<Logo>>,
    drawing: Res<Drawing>,
    mut cats: ResMut<Assets<Cat>>,
    mut app: ResMut<App>,
    mut story: Local<Story>,
) {
    let screen = window.size() / scale.0;
    let cue = story.go_on(&boot, still.0, time.delta_secs().min(0.033));
    if cue.is_some() {
        app.bypass_change_detection().cue = cue;
    }
    let Cast { look, place, size } = story.cast(screen);
    let corner = Vec2::new(shell::EDGE, shell::TOP) + SIZE / 2.0;
    let wanted = Pose { at: place - corner, scale: Vec2::splat(size), ..**pose };
    pose.set_if_neq(wanted);
    if cats.get(&drawing.0).is_some_and(|cat| cat.look != look)
        && let Some(mut cat) = cats.get_mut(&drawing.0)
    {
        cat.look = look;
    }
}

/// Sets the window icon on systems where the program does that. On Wayland the desktop takes it from the app menu.
fn set_window_icon(new: Query<Entity, Added<bevy::window::RawHandleWrapper>>, _main: bevy::ecs::system::NonSendMarker) {
    for window in &new {
        let icon = picture(include_bytes!("../../assets/logo/icon.png"));
        let (width, height) = icon.dimensions();
        let Ok(icon) = winit::window::Icon::from_rgba(icon.into_raw(), width, height) else { return };
        bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
            if let Some(window) = windows.get_window(window) {
                window.set_window_icon(Some(icon));
            }
        });
    }
}
