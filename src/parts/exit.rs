//! What a part does when a game takes over: it leaves towards its own edge, and comes back the same way.
use super::{Animate, Pose};
use crate::{
    aside::Trip,
    motion::{Feel, Spring, Still},
};
use bevy::prelude::*;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, exit.in_set(Animate));
}

/// Seconds between one part and the next.
const STEP: f32 = 0.025;

/// Everything in this node goes with it, and fades on the way.
#[derive(Component)]
#[require(Pose)]
pub struct Exit {
    to: Vec2,
    order: usize,
    wait: f32,
    away: bool,
    /// 0 in its place, 1 gone. None until the first frame, since a part can be made while everything is away.
    at: Option<Spring>,
}

impl Exit {
    pub fn towards(order: usize, to: Vec2) -> Self {
        Self { to, order, wait: 0.0, away: false, at: None }
    }

    /// How visible it is, from 0 to 1.
    pub fn seen(&self) -> f32 {
        // Gone a little before it arrives, so that the slow end of the way isn't watched.
        self.at.map_or(1.0, |spring| (1.0 - spring.at * 1.2).clamp(0.0, 1.0))
    }
}

fn exit(time: Res<Time>, trip: Res<Trip>, still: Res<Still>, mut parts: Query<(&mut Exit, &mut Pose)>) {
    let dt = time.delta_secs().min(0.05);
    let away = trip.is_away() || trip.resting;
    let goal = away as u8 as f32;
    for (mut exit, mut pose) in &mut parts {
        let order = exit.order;
        let part = exit.bypass_change_detection();
        if part.away != away {
            (part.away, part.wait) = (away, order as f32 * STEP);
        }
        part.wait -= dt;
        let before = part.at.map(|spring| spring.at);
        let spring = part.at.get_or_insert(Spring::rest(goal));
        if part.wait <= 0.0 {
            spring.follow(goal, if away { Feel::from(13.0) } else { Feel::from(11.0) }, dt);
        }
        let now = spring.at;
        if before != Some(now) {
            exit.set_changed();
            pose.away = if still.0 { Vec2::ZERO } else { exit.to * now };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aside::Phase;
    use std::time::Duration;

    #[test]
    fn parts_leave_turn_around_and_land_where_they_were() {
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Still>().init_resource::<Trip>().add_systems(Update, exit);
        let part = app.world_mut().spawn(Exit::towards(1, Vec2::new(0.0, 200.0))).id();
        let mut run = |phase, frames| {
            app.world_mut().resource_mut::<Trip>().phase = phase;
            let mut last = app.world().get::<Pose>(part).map_or(0.0, |pose| pose.away.y);
            for _ in 0..frames {
                app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f64(1.0 / 180.0));
                app.update();
                let now = app.world().get::<Pose>(part).map_or(0.0, |pose| pose.away.y);
                assert!((now - last).abs() < 8.0, "{last} to {now}");
                last = now;
            }
            last
        };
        assert_eq!(run(Phase::Home, 5), 0.0);
        let half_way = run(Phase::Starting, 20);
        assert!((10.0..190.0).contains(&half_way), "{half_way}");
        assert_eq!(run(Phase::Home, 400), 0.0);
        assert_eq!(run(Phase::Starting, 400), 200.0);
    }
}
