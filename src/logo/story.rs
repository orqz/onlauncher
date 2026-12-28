//! The start-up animation. A controller falls down, a cat grabs it and presses a button, which opens into the window.
//! Then the cat jumps to its corner, drops the controller and becomes the logo.
//!
//! Every value is a spring with a changing goal, so it can be cut short at any moment without a jump.
use super::{BELOW, Look, SIZE, UNIT};
use crate::{
    backdrop::{Boot, PRESS},
    motion::{Feel, Spring},
    sound::Cue,
    views::shell,
};
use bevy::math::{Vec2, Vec3, Vec4};
use std::f32::consts::PI;

/// Seconds from the start.
const LANDS: f32 = 0.28;
const PEEKS: f32 = 0.40;
const RISES: f32 = 0.66;
const PAWS: [f32; 2] = [0.78, 0.87];
const LIFTS: f32 = 0.99;
const JUMPS: f32 = PRESS + 0.09;

/// Size relative to the one in the corner.
const LARGE: f32 = 1.5 / UNIT;
/// How far down the head is when it is hidden, and when only the eyes are visible.
const HIDDEN: f32 = 176.0;
const PEEKING: f32 = 30.0;
const LEANS: f32 = -0.105;

/// Heavy: overshoots a lot and comes back.
const HEAVY: Feel = Feel::bouncy(27.0, 0.42);
const LIVELY: Feel = Feel::bouncy(24.0, 0.62);

pub struct Story {
    age: f32,
    /// Height of the controller above its place, relative to the height it falls from.
    above: Spring,
    turn: Spring,
    squash: Spring,
    head: Spring,
    nod: Spring,
    eyes: Spring,
    glance: Spring,
    paws: [Spring; 2],
    lift: Spring,
    /// From the centre of the screen, 1, to the corner, 0.
    away: Spring,
    circle: Spring,
    /// Whether only the head is left, which is easier to recognise at small sizes.
    alone: Spring,
    seen: f32,
}

/// The current look of the cat, the position of its circle on the screen, and its size relative to the final one.
pub struct Cast {
    pub look: Look,
    pub place: Vec2,
    pub size: f32,
}

impl Default for Story {
    fn default() -> Self {
        Self {
            age: 0.0,
            above: Spring::rest(1.0),
            turn: Spring::rest(-0.32),
            squash: Spring::rest(0.0),
            head: Spring::rest(HIDDEN),
            nod: Spring::rest(0.0),
            eyes: Spring::rest(1.0),
            glance: Spring::rest(0.0),
            paws: [Spring::rest(0.0); 2],
            lift: Spring::rest(0.0),
            away: Spring::rest(1.0),
            circle: Spring::rest(0.0),
            alone: Spring::rest(0.0),
            seen: 0.0,
        }
    }
}

fn push(spring: &mut Spring, by: f32) {
    spring.set_speed(spring.speed() + by);
}

impl Story {
    /// Returns the sound to play now, if there is one.
    pub fn go_on(&mut self, boot: &Boot, still: bool, dt: f32) -> Option<Cue> {
        let (before, age) = (self.age, boot.age());
        if age == 0.0 || (age == before && self.is_over()) {
            return None;
        }
        self.age = age;
        let begins = before == 0.0;
        if still {
            *self = Self { age, seen: boot.seen(), ..Self::over() };
            return begins.then_some(Cue::Start);
        }
        self.seen = 1.0;
        // After a skip only the way to the corner is left.
        let short = boot.skipped();
        let now = |at: f32| !short && before < at && at <= age;
        let since = |at: f32| short || age >= at;

        if since(LANDS) {
            if now(LANDS) {
                self.above = Spring::rest(0.0);
                push(&mut self.squash, 10.5);
                push(&mut self.turn, 3.4);
            }
            self.above.follow(0.0, LIVELY, dt);
        } else {
            let part = age / LANDS;
            self.above.at = 1.0 - (part + part * part) / 2.0;
            self.above.set_speed(-(0.5 + part) / LANDS);
        }
        let turn = match () {
            _ if short || age >= PRESS => LEANS,
            _ if age >= LIFTS => LEANS - 0.05,
            _ if age >= LANDS => LEANS + 0.03,
            _ => -0.26,
        };
        self.turn.follow(turn, HEAVY, dt);
        self.squash.follow(0.0, HEAVY, dt);

        let head = if since(RISES) {
            0.0
        } else if since(PEEKS) {
            PEEKING
        } else {
            HIDDEN
        };
        self.head.follow(head, if since(RISES) { LIVELY } else { Feel::from(21.0) }, dt);
        // It looks to both sides before it comes up.
        let glance = if since(RISES) {
            0.0
        } else if since(PEEKS + 0.13) {
            7.0
        } else {
            -7.0
        };
        self.glance.follow(glance, Feel::from(38.0), dt);
        let there = self.away.at < 0.06;
        for (index, (paw, at)) in self.paws.iter_mut().zip(PAWS).enumerate() {
            if now(at) {
                push(&mut self.squash, 2.6);
                push(&mut self.turn, if index == 0 { -1.1 } else { 1.3 });
            }
            paw.follow((since(at) && !there) as u8 as f32, Feel::from(42.0), dt);
        }
        let lift = if short || age >= PRESS + 0.13 {
            0.0
        } else if age >= PRESS - 0.045 {
            -1.0
        } else if age >= LIFTS {
            1.0
        } else {
            0.0
        };
        self.lift.follow(lift, if lift < 0.0 { Feel::from(60.0) } else { Feel::from(26.0) }, dt);
        if now(PRESS) {
            push(&mut self.squash, 5.4);
            push(&mut self.nod, 1.6);
        }
        self.nod.follow(0.0, HEAVY, dt);
        self.eyes.follow(!since(PRESS - 0.06) as u8 as f32, Feel::from(48.0), dt);
        if since(JUMPS) {
            self.away.follow(0.0, Feel::from(10.5), dt);
        }
        self.circle.follow((self.away.at < 0.2) as u8 as f32, Feel::POP, dt);
        self.alone.follow(there as u8 as f32, Feel::from(15.0), dt);

        [(LANDS, Cue::Land), (PEEKS, Cue::Peek), (PAWS[0], Cue::Paw), (PAWS[1], Cue::Paw), (PRESS, Cue::Start)]
            .into_iter()
            .find_map(|(at, cue)| now(at).then_some(cue))
    }

    fn over() -> Self {
        let rest = Spring::rest(0.0);
        Self {
            above: rest,
            turn: Spring::rest(LEANS),
            head: rest,
            eyes: rest,
            away: rest,
            circle: Spring::rest(1.0),
            alone: Spring::rest(1.0),
            paws: [rest; 2],
            seen: 1.0,
            ..Self::default()
        }
    }

    fn is_over(&self) -> bool {
        self.away.at == 0.0 && self.circle.at == 1.0 && self.alone.at == 1.0 && self.squash.at == 0.0
    }

    pub fn cast(&self, screen: Vec2) -> Cast {
        let far = self.away.at.clamp(0.0, 1.0);
        let corner = Vec2::new(shell::EDGE, shell::TOP) + SIZE / 2.0;
        let size = 1.0 + (LARGE - 1.0) * far;
        // It jumps, so it goes up first, and enters the corner from the side.
        let arc = 6.75 * far * far * (1.0 - far);
        let below = BELOW * UNIT * size;
        let fall = (screen.y / 2.0 + 330.0) * self.above.at;
        let middle = screen / 2.0 + Vec2::new(0.0, below - fall);
        let place = corner.lerp(middle, far) - Vec2::new(0.0, arc * 0.095 * screen.y);
        let turn = self.turn.at - 0.34 * (PI * far).sin() * (1.0 - self.circle.at).max(0.0);
        let squash = self.squash.at.clamp(-0.22, 0.26) - 0.09 * arc;
        let paws = Vec3::new(self.paws[0].at, self.paws[1].at, self.lift.at).extend(self.alone.at);
        let head = Vec4::new(self.head.at, self.nod.at, self.eyes.at.clamp(0.0, 1.0), self.glance.at);
        Cast {
            look: Look { body: Vec4::new(turn, squash, self.seen, self.circle.at.max(0.0)), head, paws },
            place,
            size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 180.0;
    const SCREEN: Vec2 = Vec2::new(2580.0, 1080.0);

    #[test]
    fn it_can_be_interrupted_without_a_jump() {
        for skip in [0, 1, 20, 49, 52, 90, 130, 160, 208, 230, 600] {
            let (mut boot, mut story) = (Boot::default(), Story::default());
            let mut last = story.cast(SCREEN);
            for frame in 0..700 {
                if frame == skip {
                    boot.skip();
                }
                boot.go_on(false, DT);
                story.go_on(&boot, false, DT);
                let now = story.cast(SCREEN);
                let (moved, grown) = (now.place.distance(last.place), (now.size - last.size).abs());
                let changed = (now.look.head - last.look.head).abs().max_element();
                assert!(
                    moved < 80.0 && grown < 0.5 && changed < 22.0,
                    "skip at {skip}, frame {frame}: {moved} {grown} {changed}"
                );
                last = now;
            }
            assert!(story.is_over(), "skip at {skip}");
            let end = Story::over().cast(SCREEN);
            assert_eq!((last.place, last.size, last.look), (end.place, end.size, end.look), "skip at {skip}");
        }
    }

    #[test]
    fn reduced_motion_only_fades() {
        let (mut boot, mut story) = (Boot::default(), Story::default());
        for _ in 0..60 {
            boot.go_on(true, DT);
            story.go_on(&boot, true, DT);
            assert_eq!(story.cast(SCREEN).place, Story::over().cast(SCREEN).place);
        }
        assert!(boot.ready() && story.cast(SCREEN).look.body.z == 1.0);
    }
}
