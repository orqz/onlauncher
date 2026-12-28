//! Animation helpers: an even clock, springs, and scrolling.
use crate::rest::Rest;
use bevy::{
    prelude::*,
    time::{TimeSystems, TimeUpdateStrategy},
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Still>().add_systems(First, keep_pace.before(TimeSystems));
}

/// The "Reduce motion" setting. Nothing moves then, things only fade.
#[derive(Resource, Default, PartialEq, Clone, Copy)]
pub struct Still(pub bool);

impl Still {
    /// Springs for positions arrive at once while motion is reduced.
    pub fn feel(self, feel: Feel) -> Feel {
        if self.0 { Feel::AT_ONCE } else { feel }
    }
}

/// Seconds since the last frame, limited so that nothing jumps after a pause.
pub fn passed(time: &Time) -> f32 {
    time.delta_secs().min(0.05)
}

#[derive(Clone, Copy, Debug)]
pub struct Feel {
    pull: f32,
    /// 1 never overshoots. 0.75 overshoots by about 3%, for small parts only.
    damping: f32,
}

impl Feel {
    /// For fading out what makes room: gone in a tenth of a second, so that old and new text never overlap.
    pub const GONE: Self = Self { pull: 45.0, damping: 1.0 };
    /// Settles in about 0.25 seconds.
    pub const QUICK: Self = Self { pull: 23.0, damping: 1.0 };
    /// 0.4 seconds.
    pub const NORMAL: Self = Self { pull: 14.5, damping: 1.0 };
    /// 0.7 seconds.
    pub const SOFT: Self = Self { pull: 8.3, damping: 1.0 };
    /// Quick with a little overshoot.
    pub const POP: Self = Self { pull: 20.0, damping: 0.75 };
    const AT_ONCE: Self = Self { pull: f32::INFINITY, damping: 1.0 };

    /// For the logo, which may overshoot more than the interface.
    pub const fn bouncy(pull: f32, damping: f32) -> Self {
        Self { pull, damping }
    }
}

/// A pull without overshoot. 12 is calm, 25 is quick.
impl From<f32> for Feel {
    fn from(pull: f32) -> Self {
        Self { pull, damping: 1.0 }
    }
}

/// A value that follows its target. It can get a new target at any time and continues from its current place and speed.
/// The result is the same at any frame rate.
#[derive(Default, Clone, Copy, Debug)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

impl Spring {
    pub fn rest(at: f32) -> Self {
        Self { at, speed: 0.0 }
    }

    /// Units per second.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Pushes it from its current place.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    /// The target may change at any time.
    pub fn follow(&mut self, target: f32, feel: impl Into<Feel>, dt: f32) {
        // Large numbers have less precision, and would never come to rest otherwise.
        self.settle(target, feel.into(), dt, 0.0005_f32.max(target.abs() * 1e-6));
    }

    /// The same for a value far smaller than 1.
    pub fn follow_finely(&mut self, target: f32, feel: impl Into<Feel>, dt: f32) {
        self.settle(target, feel.into(), dt, 0.000004);
    }

    /// Within `near` of the target it stops there.
    fn settle(&mut self, target: f32, Feel { pull, damping }: Feel, dt: f32, near: f32) {
        let gap = self.at - target;
        if pull.is_infinite() || (gap.abs() < near && self.speed.abs() < near * 10.0) {
            *self = Self::rest(target);
            return;
        }
        if damping >= 1.0 {
            let drive = (self.speed + pull * gap) * dt;
            let decay = (-pull * dt).exp();
            self.at = target + (gap + drive) * decay;
            self.speed = (self.speed - pull * drive) * decay;
        } else {
            let slowing = pull * damping;
            let turn = pull * (1.0 - damping * damping).sqrt();
            let (sin, cos) = (turn * dt).sin_cos();
            let decay = (-slowing * dt).exp();
            self.at = target + decay * (gap * cos + (self.speed + slowing * gap) / turn * sin);
            self.speed = decay * (self.speed * cos - (pull * pull * gap + slowing * self.speed) / turn * sin);
        }
    }
}

/// Stretches something a little in the direction it moves. `speed` is in units per second.
pub fn stretch(speed: f32) -> Vec2 {
    let along = (speed.abs() / 11_000.0).min(0.13);
    Vec2::new(1.0 - along * 0.35, 1.0 + along)
}

/// From 0 to 1, slow at both ends.
pub fn smooth(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// The nearest whole pixel, so that things at rest are sharp. `scale` is pixels per layout unit.
pub fn snap(value: f32, scale: f32) -> f32 {
    (value * scale).round() / scale.max(0.01)
}

/// The scroll position of a long page or list. The wheel moves it freely, and a new selection brings it back.
#[derive(Default, Clone, Copy, Debug)]
pub struct ScrollView {
    spring: Spring,
    goal: f32,
    revealed: f32,
}

impl ScrollView {
    pub fn rest(at: f32) -> Self {
        Self { spring: Spring::rest(at), goal: at, revealed: at }
    }

    pub fn at(&self) -> f32 {
        self.spring.at
    }

    /// Moves by `input::Scroll`, which is already smooth, and stops at both ends.
    pub fn scroll(&mut self, by: f32, end: f32) {
        let end = end.max(0.0);
        self.goal = (self.goal + by).clamp(0.0, end);
        self.spring.at = (self.spring.at + by).clamp(0.0, end);
    }

    /// Remembers where the selection would scroll to without going there, for a selection that the wheel moved.
    pub fn stay(&mut self, place: f32) {
        self.revealed = place;
    }

    /// Scrolls to `place` whenever that changes. Call it once every frame.
    pub fn follow(&mut self, place: f32, feel: impl Into<Feel>, dt: f32) {
        if place != self.revealed {
            self.revealed = place;
            self.goal = place;
        }
        self.spring.follow(self.goal, feel, dt);
    }
}

/// Frames appear on the screen at even intervals, but the measured time between them varies, and animations with uneven
/// steps look rough. This turns the measurements into even steps.
#[derive(Default)]
pub struct Pace {
    /// The last measurement, and the time given to animations, in seconds.
    measured: f64,
    told: f64,
    recent: VecDeque<f64>,
    /// Time that was left out for animations.
    skipped: f64,
}

impl Pace {
    /// The step after a rest, which says nothing about the usual rate. Animations that input starts begin with a step
    /// of normal size.
    fn after_rest(&mut self, now: f64, woken: bool) -> f64 {
        let mut due = now - self.skipped - self.told;
        if woken && !self.recent.is_empty() {
            let mut sorted: Vec<_> = self.recent.iter().copied().collect();
            sorted.sort_by(f64::total_cmp);
            let usual = sorted[sorted.len() / 2];
            self.skipped += (due - usual).max(0.0);
            due = due.min(usual);
        }
        self.told += due.max(0.0);
        self.measured = now - self.skipped;
        self.told
    }

    fn next(&mut self, now: f64) -> f64 {
        let now = now - self.skipped;
        const FRAMES: usize = 31;
        self.recent.push_back(now - self.measured);
        self.measured = now;
        if self.recent.len() > FRAMES {
            self.recent.pop_front();
        }
        let mut sorted: Vec<_> = self.recent.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let middle = sorted[sorted.len() / 2];
        sorted.retain(|t| (t - middle).abs() < middle * 0.3);
        let steady = sorted.len();
        // The median alone can be off for long, and then time runs ahead of the screen.
        let usual = sorted.iter().sum::<f64>() / steady.max(1) as f64;
        let due = now - self.told;
        // Without a steady rate, or after a real pause, the measurement is used as it is.
        if self.recent.len() < FRAMES || steady * 3 < FRAMES * 2 || usual > 0.05 || due > 0.1 {
            self.told = now.max(self.told);
            return self.told;
        }
        // A missed frame counts as two. The remainder is spread over the next frames.
        let step = (due / usual).round().max(1.0) * usual;
        self.told += (step + (due - step) * 0.03).max(0.0);
        self.told
    }
}

pub fn keep_pace(
    rest: Option<Res<Rest>>,
    mut strategy: ResMut<TimeUpdateStrategy>,
    mut pace: Local<Pace>,
    mut start: Local<Option<Instant>>,
) {
    let start = *start.get_or_insert_with(Instant::now);
    let now = start.elapsed().as_secs_f64();
    let told = match rest.filter(|rest| rest.is_quiet()) {
        Some(rest) => pace.after_rest(now, rest.is_woken()),
        None => pace.next(now),
    };
    *strategy = TimeUpdateStrategy::ManualInstant(start + Duration::from_secs_f64(told));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_agree_at_any_frame_rate() {
        let run = |fps: u32| {
            let mut spring = Spring::default();
            (0..fps / 5).for_each(|_| spring.follow(100.0, 16.0, 1.0 / fps as f32));
            spring.at
        };
        assert!((run(30) - run(180)).abs() < 0.1);
        assert!((60.0..100.0).contains(&run(60)));
    }

    #[test]
    fn small_parts_overshoot_a_little_and_large_ones_never() {
        let furthest = |feel: Feel| {
            let mut spring = Spring::default();
            (0..400).fold(0.0_f32, |most, _| {
                spring.follow(1.0, feel, 1.0 / 180.0);
                most.max(spring.at)
            })
        };
        assert!((1.01..1.032).contains(&furthest(Feel::POP)));
        for feel in [Feel::QUICK, Feel::NORMAL, Feel::SOFT] {
            assert!(furthest(feel) <= 1.0001);
        }
    }

    #[test]
    fn redirecting_keeps_the_speed() {
        let mut spring = Spring::default();
        (0..10).for_each(|_| spring.follow(100.0, Feel::QUICK, 1.0 / 180.0));
        let (at, speed) = (spring.at, spring.speed());
        spring.follow(-100.0, Feel::QUICK, 0.0005);
        assert!((spring.at - at).abs() < 1.0 && (spring.speed() - speed).abs() < speed * 0.2);
    }

    /// The steps for measurements that are off by up to `noise` of a frame.
    fn steps(frame: f64, noise: f64, missed: usize) -> Vec<f64> {
        let mut pace = Pace::default();
        let mut last = 0.0;
        (1..600)
            .map(|i| {
                let wobble = ((i * 7919) % 101) as f64 / 50.0 - 1.0;
                let late = if i >= missed { frame } else { 0.0 };
                let told = pace.next(i as f64 * frame + late + wobble * noise * frame);
                told - std::mem::replace(&mut last, told)
            })
            .collect()
    }

    #[test]
    fn uneven_measurements_become_even_steps() {
        let frame = 1.0 / 180.0;
        let steps = steps(frame, 0.12, 1000);
        assert!(steps[40..].iter().all(|step| (step / frame - 1.0).abs() < 0.03));
        assert!((steps.iter().sum::<f64>() - 599.0 * frame).abs() < frame);
    }

    #[test]
    fn a_missed_frame_is_caught_up_at_once() {
        let frame = 1.0 / 180.0;
        let steps = steps(frame, 0.05, 300);
        assert!((steps[299] / frame - 2.0).abs() < 0.05);
        assert!((steps[300] / frame - 1.0).abs() < 0.05);
    }

    #[test]
    fn a_rest_ends_with_a_step_of_normal_size() {
        let frame = 1.0 / 180.0;
        let mut pace = Pace::default();
        let mut now = 0.0;
        let mut step = |pace: &mut Pace, by: f64, rested: Option<bool>| {
            now += by;
            let before = pace.told;
            let told = match rested {
                Some(woken) => pace.after_rest(now, woken),
                None => pace.next(now),
            };
            (told - before) / by
        };
        (0..100).for_each(|_| _ = step(&mut pace, frame, None));
        // The art moves on at its own speed.
        assert!((0..20).all(|_| (step(&mut pace, 1.0 / 30.0, Some(false)) - 1.0).abs() < 0.05));
        assert!((step(&mut pace, 0.02, Some(true)) * 0.02 / frame - 1.0).abs() < 0.05);
        assert!((0..100).all(|_| (step(&mut pace, frame, None) - 1.0).abs() < 0.05));
    }

    #[test]
    fn the_wheel_and_the_selection_share_a_view() {
        let mut view = ScrollView::rest(0.0);
        view.scroll(300.0, 1000.0);
        view.stay(200.0);
        view.follow(200.0, 15.0, 0.01);
        assert_eq!(view.at(), 300.0);
        view.scroll(5000.0, 1000.0);
        assert_eq!(view.at(), 1000.0);
        (0..300).for_each(|_| view.follow(400.0, 15.0, 0.01));
        assert_eq!(view.at(), 400.0);
    }
}
