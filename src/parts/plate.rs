//! The white plate that moves to the selection and recolours what it covers.
//!
//! Its content is drawn twice: light below the plate, dark above it. The dark copies are only visible where the plate
//! is, so letters change colour exactly at its edge.
use super::{Paint, Pose, Press};
use crate::theme;
use bevy::{
    prelude::*,
    ui::{CalculatedClip, UiSystems},
};

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(PostUpdate, uncover.after(UiSystems::PostLayout));
}

/// The plate itself. Move it with its `Pose`.
pub fn plate(node: Node, radius: f32) -> impl Bundle {
    (
        Node { border_radius: BorderRadius::all(px(radius)), ..node },
        BackgroundColor(Color::NONE),
        Paint(theme::WHITE),
        Pose::default(),
        Press::default(),
        Pickable::IGNORE,
    )
}

/// Everything in this node is only visible where the plate is. Put it on the dark copy. The node or a parent has to
/// clip its content, or there is no clip area to reduce.
#[derive(Component)]
pub struct Covered(pub Entity);

fn uncover(
    plates: Query<(&ComputedNode, &UiGlobalTransform)>,
    copies: Query<(Entity, &Covered)>,
    children: Query<&Children>,
    mut clips: Query<&mut CalculatedClip>,
) {
    for (copy, Covered(plate)) in &copies {
        let place = plates.get(*plate).ok().and_then(|(node, place)| Some((node.border_box(), place.try_inverse()?)));
        for part in children.iter_descendants(copy) {
            let Ok(mut clip) = clips.get_mut(part) else { continue };
            match place {
                // Bevy sets the clip area again on every frame, so these never add up.
                Some((area, into_plate)) => clip.push_rect(area, into_plate),
                None => *clip = CalculatedClip::FullyClipped,
            }
        }
    }
}
