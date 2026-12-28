//! Animations for arriving, leaving, pressing and counting.
use super::{Animate, Fade, Pose, label};
use crate::motion::{Feel, Spring, Still, passed};
use bevy::{
    picking::events::{PointerCancel, PointerOut, PointerPress, PointerRelease},
    prelude::*,
};

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, (roll, flow, press, count).chain().in_set(Animate))
        .add_observer(|event: On<PointerPress>, parts: Query<&mut Press>| hold(event.entity, true, parts))
        .add_observer(|event: On<PointerRelease>, parts: Query<&mut Press>| hold(event.entity, false, parts))
        .add_observer(|event: On<PointerOut>, parts: Query<&mut Press>| hold(event.entity, false, parts))
        .add_observer(|event: On<PointerCancel>, parts: Query<&mut Press>| hold(event.entity, false, parts));
}

/// Seconds between two parts.
const STEP: f32 = 0.025;

/// Fades and moves a part in and out. Parts of one group follow each other. One that has to leave while it still
/// arrives turns around at its current place.
#[derive(Component)]
#[require(Pose, Fade)]
pub struct Flow {
    wait: f32,
    at: [Spring; 2],
    seen: Spring,
    goal: Vec2,
    leaving: bool,
}

impl Flow {
    /// `from` is the start, relative to its place. Spawn it in `views::Draw`, or it is visible for one frame.
    pub fn arrive(order: usize, from: Vec2) -> Self {
        Self {
            wait: order as f32 * STEP,
            at: [Spring::rest(from.x), Spring::rest(from.y)],
            seen: Spring::rest(0.0),
            goal: Vec2::ZERO,
            leaving: false,
        }
    }

    /// For a part that replaces another one and is visible at once.
    pub fn here() -> Self {
        Self { seen: Spring::rest(1.0), ..Self::arrive(0, Vec2::ZERO) }
    }

    /// The node is despawned once it is invisible.
    pub fn leave(&mut self, order: usize, to: Vec2) {
        // A part that was never visible leaves at once.
        self.wait = if self.seen.at < 0.02 { 0.0 } else { order as f32 * STEP * 0.4 };
        self.goal = to;
        self.leaving = true;
    }
}

fn flow(
    time: Res<Time>,
    still: Res<Still>,
    mut parts: Query<(Entity, &mut Flow, &mut Pose, &mut Fade)>,
    mut commands: Commands,
) {
    let dt = passed(&time);
    for (entity, mut flow, mut pose, mut fade) in &mut parts {
        let flow = &mut *flow;
        flow.wait -= dt;
        let started = flow.wait <= 0.0;
        // A part that waits to arrive stands still, but still has to be hidden.
        let dt = if started || flow.leaving { dt } else { 0.0 };
        // While a leaving part waits for its turn it finishes its movement.
        let (goal, seen) = if flow.leaving && started { (flow.goal, 0.0) } else { (Vec2::ZERO, 1.0) };
        let feel = if flow.leaving { Feel::QUICK } else { Feel::NORMAL };
        flow.at[0].follow(goal.x, feel, dt);
        flow.at[1].follow(goal.y, feel, dt);
        flow.seen.follow(seen, if flow.leaving && started { Feel::GONE } else { feel }, dt);
        if flow.leaving && started && flow.seen.at < 0.01 {
            commands.entity(entity).despawn();
            continue;
        }
        let drift = if still.0 { Vec2::ZERO } else { Vec2::new(flow.at[0].at, flow.at[1].at) };
        if pose.drift != drift {
            pose.drift = drift;
        }
        fade.set_if_neq(Fade(flow.seen.at));
    }
}

/// Shrinks a little while pressed and springs back.
#[derive(Component, Default)]
#[require(Pose)]
pub struct Press {
    held: bool,
    /// Seconds left of a press from a controller or key.
    tapped: f32,
    amount: Spring,
}

impl Press {
    /// For a press without a pointer.
    pub fn tap(&mut self) {
        self.tapped = 0.08;
    }
}

fn hold(entity: Entity, held: bool, mut parts: Query<&mut Press>) {
    if let Ok(mut press) = parts.get_mut(entity)
        && press.held != held
    {
        press.held = held;
    }
}

fn press(time: Res<Time>, mut parts: Query<(&mut Press, &mut Pose)>) {
    let dt = passed(&time);
    for (mut press, mut pose) in &mut parts {
        let down = press.held || press.tapped > 0.0;
        if !down && press.amount.at == 0.0 && press.amount.speed() == 0.0 {
            continue;
        }
        press.tapped -= dt;
        press.amount.follow(down as u8 as f32, if down { Feel::from(38.0) } else { Feel::POP }, dt);
        pose.press = 1.0 - 0.036 * press.amount.at;
    }
}

/// A number that counts up to its value once.
#[derive(Component)]
pub struct Count {
    to: u32,
    unit: &'static str,
    at: Spring,
    shown: Option<u32>,
}

impl Count {
    pub fn new(to: u32, unit: &'static str) -> Self {
        // Starts close to the value, so long numbers stay readable while they run.
        Self { to, unit, at: Spring::rest(to as f32 * 0.4), shown: None }
    }
}

fn count(time: Res<Time>, still: Res<Still>, mut numbers: Query<(&mut Count, &mut Text)>) {
    let dt = passed(&time);
    for (mut count, mut text) in &mut numbers {
        if count.shown == Some(count.to) {
            continue;
        }
        let to = count.to as f32;
        count.at.follow(to, still.feel(Feel::from(12.0)), dt);
        let now = count.at.at.round() as u32;
        if count.shown != Some(now) {
            count.shown = Some(now);
            text.0 = crate::words::say(&format!("{now}{}", count.unit));
        }
    }
}

/// Text that rolls over when it changes. `light_up` colours it.
#[derive(Component)]
#[require(Node, Pickable = Pickable::IGNORE)]
pub struct Word {
    pub now: String,
    shown: Option<String>,
    size: f32,
    weight: u16,
}

impl Word {
    pub fn new(now: impl Into<String>, size: f32, weight: u16) -> Self {
        Self { now: now.into(), shown: None, size, weight }
    }
}

fn roll(
    mut words: Query<(Entity, &mut Word, Option<&Children>), Changed<Word>>,
    mut parts: Query<(&mut Flow, &mut Node)>,
    mut commands: Commands,
) {
    for (entity, mut word, children) in &mut words {
        if word.shown.as_ref() == Some(&word.now) {
            continue;
        }
        let way = word.size * 1.2;
        for part in children.into_iter().flatten() {
            if let Ok((mut flow, mut node)) = parts.get_mut(*part) {
                flow.leave(0, Vec2::new(0.0, -way));
                // The new text takes the space.
                node.position_type = PositionType::Absolute;
            }
        }
        // It waits until the old text is mostly gone, or both would be visible at once.
        let (order, from) = if word.shown.is_some() { (3, way) } else { (0, 0.0) };
        let text = label(word.now.as_str(), word.size, word.weight, Color::WHITE);
        commands.spawn((text, Flow::arrive(order, Vec2::new(0.0, from)), ChildOf(entity)));
        word.shown = Some(word.now.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_part_that_turns_around_never_jumps() {
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Still>().add_systems(Update, flow);
        let part = app.world_mut().spawn(Flow::arrive(1, Vec2::new(0.0, 60.0))).id();
        let mut last = 60.0;
        for frame in 0..400 {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f64(1.0 / 180.0));
            if frame == 20
                && let Some(mut flow) = app.world_mut().get_mut::<Flow>(part)
            {
                flow.leave(0, Vec2::new(0.0, -60.0));
            }
            app.update();
            let Some(pose) = app.world().get::<Pose>(part) else { return };
            assert!((pose.drift.y - last).abs() < 6.0, "{last} to {}", pose.drift.y);
            last = pose.drift.y;
        }
        panic!("it never left");
    }
}
