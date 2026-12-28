//! A short bounce for a small part that has just changed.
use super::{Animate, Pose};
use crate::motion::{Feel, Spring, Still, passed};
use bevy::prelude::*;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, pop.in_set(Animate));
}

/// Insert it to start a bounce. It removes itself at the end.
#[derive(Component)]
#[require(Pose)]
pub struct Pop {
    /// The added size.
    more: Spring,
}

impl Pop {
    /// Grows from a smaller size, with a little overshoot.
    pub fn up() -> Self {
        Self { more: Spring::rest(-0.22) }
    }

    /// Grows from the current size and shrinks again.
    pub fn jump() -> Self {
        let mut more = Spring::rest(0.0);
        more.set_speed(17.0);
        Self { more }
    }

    /// Shrinks from a larger size, like a stamp.
    pub fn stamp() -> Self {
        Self { more: Spring::rest(1.1) }
    }
}

fn pop(time: Res<Time>, still: Res<Still>, mut parts: Query<(Entity, &mut Pop, &mut Pose)>, mut commands: Commands) {
    let dt = passed(&time);
    for (entity, mut pop, mut pose) in &mut parts {
        pop.more.follow(0.0, still.feel(Feel::POP), dt);
        let scale = Vec2::splat(1.0 + pop.more.at);
        if pose.scale != scale {
            pose.scale = scale;
        }
        if pop.more.at == 0.0 && pop.more.speed() == 0.0 {
            commands.entity(entity).remove::<Pop>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn furthest(pop: Pop, still: bool) -> (f32, bool, Vec2) {
        let mut app = App::new();
        app.init_resource::<Time>().insert_resource(Still(still)).add_systems(Update, super::pop);
        let part = app.world_mut().spawn(pop).id();
        let mut most = 0.0_f32;
        for _ in 0..360 {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f64(1.0 / 180.0));
            app.update();
            most = most.max(app.world().get::<Pose>(part).map_or(0.0, |pose| pose.scale.x));
        }
        let scale = app.world().get::<Pose>(part).map_or(Vec2::ZERO, |pose| pose.scale);
        (most, app.world().get::<Pop>(part).is_none(), scale)
    }

    #[test]
    fn a_pop_ends_at_the_usual_size_and_is_removed() {
        for pop in [Pop::up, Pop::jump, Pop::stamp] {
            let (_, over, scale) = furthest(pop(), false);
            assert!(over && scale == Vec2::ONE);
        }
        assert!((1.2..1.5).contains(&furthest(Pop::jump(), false).0));
        assert!((1.001..1.05).contains(&furthest(Pop::up(), false).0));
    }

    #[test]
    fn nothing_bounces_with_reduced_motion() {
        for pop in [Pop::up, Pop::jump, Pop::stamp] {
            assert_eq!(furthest(pop(), true), (1.0, true, Vec2::ONE));
        }
    }
}
