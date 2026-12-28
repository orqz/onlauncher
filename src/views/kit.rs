//! What screens need from the world to draw themselves.
use crate::{
    motion::{Still, passed},
    parts::{Fade, Flow, Paint, Pose, Press, light_up},
    theme,
};
use bevy::{ecs::system::SystemParam, prelude::*};

/// Changes parts of a screen. Values that stay the same are not written, so nothing is drawn again for them.
#[derive(SystemParam)]
pub struct Kit<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub time: Res<'w, Time>,
    pub still: Res<'w, Still>,
    pub poses: Query<'w, 's, &'static mut Pose>,
    pub fades: Query<'w, 's, &'static mut Fade>,
    pub flows: Query<'w, 's, &'static mut Flow>,
    pub paints: Query<'w, 's, &'static mut Paint>,
    pub presses: Query<'w, 's, &'static mut Press>,
    pub outlines: Query<'w, 's, &'static mut Outline>,
    pub children: Query<'w, 's, &'static Children>,
}

impl Kit<'_, '_> {
    pub fn dt(&self) -> f32 {
        passed(&self.time)
    }

    /// Also works for a part that was spawned in this frame and can't be queried yet.
    pub fn put(&mut self, part: Entity, at: Vec2, scale: Vec2) {
        self.turn(part, at, scale, 0.0);
    }

    /// The same with a rotation, in radians.
    pub fn turn(&mut self, part: Entity, at: Vec2, scale: Vec2, tilt: f32) {
        match self.poses.get_mut(part) {
            Ok(mut pose) => {
                let wanted = Pose { at, scale, tilt, ..*pose };
                pose.set_if_neq(wanted);
            }
            Err(_) => _ = self.commands.entity(part).insert(Pose { at, scale, tilt, ..default() }),
        }
    }

    pub fn fade(&mut self, part: Entity, seen: f32) {
        let seen = Fade(seen.clamp(0.0, 1.0));
        match self.fades.get_mut(part) {
            Ok(mut fade) => _ = fade.set_if_neq(seen),
            Err(_) => _ = self.commands.entity(part).insert(seen),
        }
    }

    pub fn paint(&mut self, part: Entity, color: Color) {
        if let Ok(mut paint) = self.paints.get_mut(part) {
            paint.set_if_neq(Paint(color));
        }
    }

    pub fn light_up(&mut self, button: Entity, light: f32) {
        light_up(button, light, &mut self.paints, &self.children);
    }

    /// Shows the focus on something that is white or a picture already: a ring, and a larger size.
    pub fn ring(&mut self, button: Entity, light: f32, seen: f32) {
        if let Ok(mut pose) = self.poses.get_mut(button) {
            let wanted = Pose { scale: Vec2::splat(1.0 + 0.04 * light), ..*pose };
            pose.set_if_neq(wanted);
        }
        let color = theme::WHITE.with_alpha(light.clamp(0.0, 1.0) * seen);
        if let Ok(mut outline) = self.outlines.get_mut(button)
            && outline.color != color
        {
            outline.color = color;
        }
    }

    /// The scale of a part while it is pressed.
    pub fn press(&self, part: Entity) -> f32 {
        self.poses.get(part).map_or(1.0, |pose| pose.press)
    }

    pub fn tap(&mut self, part: Entity) {
        if let Ok(mut press) = self.presses.get_mut(part) {
            press.tap();
        }
    }

    /// For a dark copy, so that it shrinks together with the light one.
    pub fn follow_press(&mut self, part: Entity, press: f32) {
        if let Ok(mut pose) = self.poses.get_mut(part)
            && pose.press != press
        {
            pose.press = press;
        }
    }

    pub fn leave(&mut self, part: Entity, turn: usize, way: Vec2) {
        if let Ok(mut flow) = self.flows.get_mut(part) {
            flow.leave(turn, way);
        }
    }

    /// The same for a part that may have no `Flow`. That one is removed at once.
    pub fn send_away(&mut self, part: Entity, way: Vec2) {
        match self.flows.get_mut(part) {
            Ok(mut flow) => flow.leave(0, way),
            Err(_) => self.commands.entity(part).despawn(),
        }
    }
}

/// Removed after this many seconds, once everything in it has left.
#[derive(Component)]
pub struct Leaving(pub f32);

pub fn tidy(time: Res<Time>, mut commands: Commands, mut leaving: Query<(Entity, &mut Leaving)>) {
    for (part, mut left) in &mut leaving {
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            commands.entity(part).despawn();
        }
    }
}

pub fn resize(nodes: &mut Query<&mut Node>, part: Entity, size: Vec2) {
    if let Ok(mut node) = nodes.get_mut(part)
        && (node.width != px(size.x) || node.height != px(size.y))
    {
        (node.width, node.height) = (px(size.x), px(size.y));
    }
}

pub fn moved(place: Rect, by: Vec2) -> Rect {
    Rect { min: place.min + by, max: place.max + by }
}
