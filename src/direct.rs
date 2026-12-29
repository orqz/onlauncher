//! Draws the interface directly to the screen.
//!
//! Bevy draws into a texture first and copies that to the screen, for effects that this app doesn't use. While the
//! graphics card saves power the copy alone takes half a frame, and the first movement after a rest stutters.
use bevy::{
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::{CameraRenderGraph, ExtractedCamera},
        render_phase::ViewSortedRenderPhases,
        render_resource::RenderPassDescriptor,
        renderer::{RenderContext, ViewQuery},
        view::{ExtractedView, ViewTarget, create_surfaces},
    },
    ui_render::{TransparentUi, UiCameraView},
};

/// The render steps for a camera that shows only the interface.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct Direct;

/// For a camera whose interface covers all of its window.
pub fn direct() -> CameraRenderGraph {
    CameraRenderGraph::new(Direct)
}

pub fn plugin(app: &mut App) {
    let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
    render
        .init_schedule(Direct)
        .add_systems(Direct, draw)
        .add_systems(Render, let_go.in_set(RenderSystems::PrepareViews).before(create_surfaces))
        .add_systems(Render, match_screen.after(RenderSystems::PrepareViews).before(RenderSystems::Queue));
}

/// A minimised window has no size, so its camera rests, but still holds the last picture of the screen. DirectX refuses
/// to change the size of the screen for as long as anything does.
fn let_go(resting: Query<Entity, (With<ViewTarget>, Without<ExtractedCamera>)>, mut commands: Commands) {
    for camera in &resting {
        commands.entity(camera).remove::<ViewTarget>();
    }
}

/// Uses the colour format of the screen, not of the skipped texture.
fn match_screen(cameras: Query<(&ExtractedCamera, &ViewTarget, &UiCameraView)>, mut views: Query<&mut ExtractedView>) {
    for (camera, target, UiCameraView(view)) in &cameras {
        if camera.schedule == direct().0
            && let Some(format) = target.out_texture_view_format()
            && let Ok(mut view) = views.get_mut(*view)
        {
            view.target_format = format;
        }
    }
}

fn draw(
    world: &World,
    camera: ViewQuery<(&ViewTarget, &UiCameraView)>,
    views: Query<&ExtractedView>,
    ground: Res<ClearColor>,
    phases: Res<ViewSortedRenderPhases<TransparentUi>>,
    mut ctx: RenderContext,
) {
    let (target, &UiCameraView(entity)) = camera.into_inner();
    let Some(screen) = target.out_texture_color_attachment(Some(ground.0.into())) else { return };
    let phase = views.get(entity).ok().and_then(|view| phases.get(&view.retained_view_entity));
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("ui"),
        color_attachments: &[Some(screen)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(Err(error)) = phase.map(|phase| phase.render(&mut pass, world, entity)) {
        error!("The interface was not drawn: {error:?}");
    }
}
