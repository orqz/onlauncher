//! How the art behind everything is looked at. It has depth: it gives way when the selection or the screen moves, leans
//! with the mouse and the right stick, and shakes like water when a game starts.
use crate::{
    aside::Trip,
    motion::{Feel, Spring, Still},
    state::App,
    views::{Draw, Screen},
};
use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    prelude::*,
    window::WindowEvent,
};

/// How far the art leans at most, compared to its size. The shader shows it a little enlarged, which leaves room for it.
const LEAN: Vec2 = Vec2::new(0.0095, 0.0055);
/// Speed of the art after a step from one game to the next, and from one screen to another.
const STEP: f32 = 0.11;
const SCREEN: f32 = 0.75;
/// Faster than this it never gets, however quickly somebody scrolls.
const FASTEST: f32 = 0.85;
/// How fast a wave crosses the window, in window heights per second, and the seconds until it is gone.
const PACE: f32 = 2.1;
const LASTS: f32 = 1.1;

#[derive(Resource, Default)]
pub struct Camera {
    lean: [Spring; 2],
    goal: Vec2,
    swing: [Spring; 2],
    ring: Option<Ring>,
    /// How far the window has grown over its frame to the edges of the screen, from 0 to 1.
    pub beyond: f32,
    /// How far the light has gone out, from the edges to the middle.
    pub dark: f32,
}

struct Ring {
    /// In pixels.
    from: Vec2,
    age: f32,
}

impl Camera {
    /// Pushes the art, so that it swings out and comes back.
    pub fn push(&mut self, way: Vec2) {
        for (spring, way) in self.swing.iter_mut().zip(way.to_array()) {
            let speed = (spring.speed() + way).clamp(-FASTEST, FASTEST);
            spring.set_speed(speed);
        }
    }

    /// A single wave through the art, from here.
    pub fn drop_at(&mut self, from: Vec2) {
        self.ring = Some(Ring { from, age: 0.0 });
    }

    /// Where the art is, how much closer it has to be for its edges to stay out of sight, and how far the window reaches.
    pub fn look(&self) -> Vec4 {
        let swing = Vec2::new(self.swing[0].at, self.swing[1].at);
        let at = Vec2::new(self.lean[0].at, self.lean[1].at) + swing;
        Vec4::new(at.x, at.y, 2.2 * swing.abs().max_element(), self.beyond)
    }

    /// Where the wave came from, how far it is, and how strong.
    pub fn wave(&self) -> Vec4 {
        self.ring.as_ref().map_or(Vec4::ZERO, |ring| {
            let left = 1.0 - ring.age / LASTS;
            ring.from.extend(ring.age * PACE).extend(left * left * (ring.age * 14.0).min(1.0))
        })
    }
}

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Camera>().add_systems(Update, (lean, sway).chain().after(Draw).before(crate::parts::Animate));
}

/// What is held or pointed at.
fn lean(
    app: Res<App>,
    trip: Res<Trip>,
    window: Single<&Window>,
    pads: Query<&Gamepad>,
    mut events: MessageReader<WindowEvent>,
    mut keys: MessageReader<KeyboardInput>,
    mut camera: ResMut<Camera>,
    mut mouse: Local<Vec2>,
) {
    for event in events.read() {
        if let WindowEvent::CursorMoved(moved) = event {
            *mouse = (moved.position / window.size().max(Vec2::ONE) * 2.0 - 1.0).clamp(Vec2::NEG_ONE, Vec2::ONE);
        }
    }
    // Whoever uses something else is done with the mouse.
    if keys.read().any(|key| key.state == ButtonState::Pressed)
        || pads.iter().any(|pad| pad.get_just_pressed().next().is_some())
    {
        *mouse = Vec2::ZERO;
    }
    let stick =
        pads.iter().map(Gamepad::right_stick).find(|tilt| tilt.length() > 0.12).map(|tilt| Vec2::new(tilt.x, -tilt.y));
    // Elsewhere the stick scrolls, and the art is out of focus.
    let seen = matches!(Screen::of(&app), Screen::Library | Screen::Page) && !trip.is_away();
    camera.goal = if seen { stick.unwrap_or(*mouse) } else { Vec2::ZERO };
}

fn sway(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    mut camera: ResMut<Camera>,
    mut last: Local<Option<(Screen, usize)>>,
) {
    let dt = time.delta_secs().min(0.05);
    let camera = &mut *camera;
    if still.0 {
        let (beyond, dark) = (camera.beyond, camera.dark);
        *camera = Camera { beyond, dark, ..default() };
        *last = None;
        return;
    }
    let now = (Screen::of(&app), app.selected);
    if let Some((screen, selected)) = last.replace(now) {
        // The page of a game opens and closes by itself.
        if screen != now.0 && screen != Screen::Page && now.0 != Screen::Page {
            // The screens pass by in front of it, and it follows more slowly.
            camera.push(Vec2::new(0.0, (now.0.order() - screen.order()).signum() as f32 * SCREEN));
        } else if screen == now.0 && selected != now.1 && screen == Screen::Library {
            camera.push(Vec2::new(0.0, if now.1 > selected { STEP } else { -STEP }));
        }
    }
    for ((lean, goal), most) in camera.lean.iter_mut().zip(camera.goal.to_array()).zip(LEAN.to_array()) {
        lean.follow_finely(goal * most, Feel::from(6.5), dt);
    }
    for swing in &mut camera.swing {
        swing.follow_finely(0.0, Feel::from(7.5), dt);
    }
    if let Some(ring) = &mut camera.ring {
        ring.age += dt;
        if ring.age >= LASTS {
            camera.ring = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_push_swings_out_and_comes_to_rest() {
        let mut camera = Camera::default();
        camera.push(Vec2::new(0.0, SCREEN));
        let mut furthest = 0.0_f32;
        for _ in 0..720 {
            camera.swing[1].follow_finely(0.0, Feel::from(7.5), 1.0 / 180.0);
            furthest = furthest.max(camera.look().y);
            // The edge of the art never shows.
            assert!(camera.look().z >= 2.0 * camera.look().y.abs());
        }
        assert!((0.02..0.05).contains(&furthest), "{furthest}");
        assert_eq!(camera.look(), Vec4::ZERO);
    }

    #[test]
    fn scrolling_never_throws_the_art_away() {
        let mut camera = Camera::default();
        for frame in 0..2000 {
            if frame % 6 == 0 {
                camera.push(Vec2::new(0.0, STEP));
            }
            camera.swing[1].follow_finely(0.0, Feel::from(7.5), 1.0 / 180.0);
            assert!(camera.look().y < 0.06);
        }
    }
}
