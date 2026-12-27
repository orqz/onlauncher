//! Draws the interface straight to the screen.
//!
//! Bevy draws into a picture of its own first and copies that to the screen, for effects that this app doesn't have.
//! While the graphics card saves power the copy alone takes half a frame, and the first movement after a rest stutters.
use bevy::{
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::{CameraRenderGraph, ExtractedCamera},
        diagnostic::RecordDiagnostics,
        render_phase::ViewSortedRenderPhases,
        render_resource::RenderPassDescriptor,
        renderer::{RenderContext, ViewQuery},
        view::{ExtractedView, ViewTarget},
    },
    ui_render::{TransparentUi, UiCameraView},
};

/// What the graphics card does for a camera that shows nothing but the interface.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct Direct;

/// Belongs to a camera whose interface covers all of its window.
pub fn direct() -> CameraRenderGraph {
    CameraRenderGraph::new(Direct)
}

pub fn plugin(app: &mut App) {
    let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
    render
        .init_schedule(Direct)
        .add_systems(Direct, draw)
        .add_systems(Render, match_screen.after(RenderSystems::PrepareViews).before(RenderSystems::Queue));
}

/// The order of the colours is that of the screen, and not of the picture in between.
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
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("ui"),
        color_attachments: &[Some(screen)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = diagnostics.pass_span(&mut pass, "ui");
    if let Some(Err(error)) = phase.map(|phase| phase.render(&mut pass, world, entity)) {
        error!("The interface was not drawn: {error:?}");
    }
    span.end(&mut pass);
}
