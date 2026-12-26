//! Five stars that fill in halves, for showing a rating and for giving one.
//!
//! `stars` only shows them. `stars_to_pick` also takes the mouse: the half below the pointer lights up, and a click
//! becomes the action it is told to become. Controller and keyboard change the number with `step` and `Stars::set`.
use super::{Animate, Icon, Pose, at, filling, icon};
use crate::{
    input::Click,
    motion::{Feel, Spring, Still},
    state::Action,
};
use bevy::{
    picking::events::{PointerOut, PointerOver},
    prelude::*,
};

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, fill.in_set(Animate))
        .add_observer(|over: On<PointerOver>, halves: Query<(&Half, &ChildOf)>, stars: Query<&mut Stars>| {
            aim(over.entity, true, halves, stars);
        })
        .add_observer(|out: On<PointerOut>, halves: Query<(&Half, &ChildOf)>, stars: Query<&mut Stars>| {
            aim(out.entity, false, halves, stars);
        });
}

const COUNT: usize = 5;
/// Five whole stars.
pub const MOST: u8 = 2 * COUNT as u8;
/// From one star to the next, compared to the size of one.
const PITCH: f32 = 1.12;
/// The icon has some space around its ink. These make a star as large as asked, with its ink at the left edge.
const ICON: f32 = 1.05;
const SPACE: f32 = 0.105;
/// How strong the part is that is not filled, for light and for dark stars. Colours are mixed as light, so little
/// white is a lot, and dark needs more to be seen on white.
const EMPTY: [f32; 2] = [0.1, 0.45];
const BOUNCE: f32 = 0.16;

/// The row of stars. Change it with `set`.
#[derive(Component)]
pub struct Stars {
    halves: u8,
    /// The half below the pointer, which is shown in place of the real number.
    aim: Option<u8>,
    /// How many halves are filled at the moment.
    level: Spring,
    /// How much each star is larger, and the seconds in which it still grows.
    bounce: [(Spring, f32); COUNT],
    /// Width of one icon.
    side: f32,
    resting: bool,
}

impl Stars {
    fn new(halves: u8, size: f32) -> Self {
        let halves = halves.min(MOST);
        Self {
            halves,
            aim: None,
            level: Spring::rest(halves.into()),
            bounce: default(),
            side: size * ICON,
            resting: false,
        }
    }

    /// From 0, which is no rating, to 10 halves. Can be called on every frame.
    pub fn set(&mut self, halves: u8) {
        let halves = halves.min(MOST);
        if self.halves != halves {
            // A pointer that was left lying there must not hide what the controller does.
            self.aim = None;
            self.halves = halves;
            self.bump();
        }
    }

    fn shown(&self) -> u8 {
        self.aim.unwrap_or(self.halves)
    }

    fn bump(&mut self) {
        if let Some(star) = self.shown().checked_sub(1) {
            self.bounce[usize::from(star / 2)].1 = 0.07;
        }
        self.resting = false;
    }

    /// How much of a star is filled.
    fn part(&self, star: usize) -> f32 {
        (self.level.at / 2.0 - star as f32).clamp(0.0, 1.0)
    }
}

/// One half more or less.
pub fn step(halves: u8, more: bool) -> u8 {
    if more { (halves + 1).min(MOST) } else { halves.saturating_sub(1) }
}

/// Width of the row, from ink to ink.
pub fn width(size: f32) -> f32 {
    size * ((COUNT - 1) as f32 * PITCH + ICON - 2.0 * SPACE)
}

/// Holds one star, and grows with it.
#[derive(Component)]
struct Star(usize);

/// Shows only the filled part of its star.
#[derive(Component)]
struct Window;

/// The place to click for so many halves.
#[derive(Component)]
struct Half(u8);

/// `size` is the height of the row. Place it by inserting another `Node`, or put it into one.
pub fn stars(halves: u8, size: f32, color: Color) -> impl Bundle {
    let row = Node { width: px(width(size)), height: px(size), flex_shrink: 0.0, ..default() };
    let side = size * ICON;
    let star = move |index: usize| {
        let left = size * (index as f32 * PITCH - SPACE);
        let faint = color.with_alpha(color.alpha() * EMPTY[usize::from(color.luminance() < 0.5)]);
        (
            Star(index),
            at(left, (size - side) / 2.0, side, side),
            Pose::default(),
            Pickable::IGNORE,
            children![
                icon(Icon::StarFilled, side, faint),
                (
                    Window,
                    Node { overflow: Overflow::clip(), ..filling() },
                    Pose::default(),
                    Pickable::IGNORE,
                    children![(icon(Icon::StarFilled, side, color), Pose::default())],
                ),
            ],
        )
    };
    (Stars::new(halves, size), row, Pickable::IGNORE, children![star(0), star(1), star(2), star(3), star(4)])
}

/// Adds the places to click to the row of stars `row`, which has to be `size` large as well.
pub fn stars_to_pick(commands: &mut Commands, row: Entity, size: f32, action: fn(u8) -> Action) {
    let wide = size * PITCH / 2.0;
    for half in 1..=MOST {
        let left = f32::from(half - 1) * wide - size * SPACE;
        // A little higher than the stars, which are easy to miss otherwise.
        let place = at(left, -size * 0.15, wide, size * 1.3);
        commands.spawn((Half(half), place, Click(action(half)), ChildOf(row)));
    }
}

fn aim(entity: Entity, over: bool, halves: Query<(&Half, &ChildOf)>, mut stars: Query<&mut Stars>) {
    let Ok((&Half(half), row)) = halves.get(entity) else { return };
    let Ok(mut stars) = stars.get_mut(row.parent()) else { return };
    let before = stars.shown();
    if over {
        stars.aim = Some(half);
    } else if stars.aim == Some(half) {
        stars.aim = None;
    }
    if stars.shown() != before {
        stars.bump();
    }
}

fn fill(
    time: Res<Time>,
    still: Res<Still>,
    mut rows: Query<(&mut Stars, &Children)>,
    holders: Query<(&Star, &Children)>,
    windows: Query<&Children, With<Window>>,
    mut poses: Query<&mut Pose>,
) {
    let dt = time.delta_secs().min(0.05);
    for (mut row, holding) in &mut rows {
        if row.resting {
            continue;
        }
        let row = row.bypass_change_detection();
        let goal = f32::from(row.shown());
        // One spring for all of them, so they fill one after another from the left.
        row.level.follow(goal, still.feel(Feel::QUICK), dt);
        let mut resting = row.level.at == goal;
        for (spring, grows) in &mut row.bounce {
            let up = *grows > 0.0 && !still.0;
            *grows -= dt;
            spring.follow(up as u8 as f32, if up { Feel::from(38.0) } else { Feel::POP }, dt);
            resting &= !up && spring.at == 0.0;
        }
        row.resting = resting;

        for star in holding.iter() {
            let Ok((&Star(index), inside)) = holders.get(star) else { continue };
            let scale = Vec2::splat(1.0 + BOUNCE * row.bounce[index].0.at);
            change(&mut poses, star, |pose| pose.scale = scale);
            // The window moves aside while the star in it stays, so that this needs no layout.
            let aside = Vec2::new((1.0 - row.part(index)) * row.side, 0.0);
            for window in inside.iter() {
                let Ok(ink) = windows.get(window) else { continue };
                change(&mut poses, window, |pose| pose.at = -aside);
                ink.iter().for_each(|ink| change(&mut poses, ink, |pose| pose.at = aside));
            }
        }
    }
}

fn change(poses: &mut Query<&mut Pose>, entity: Entity, change: impl FnOnce(&mut Pose)) {
    if let Ok(mut pose) = poses.get_mut(entity) {
        let mut wanted = *pose;
        change(&mut wanted);
        pose.set_if_neq(wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn app(halves: u8) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Still>().add_systems(Update, fill);
        let row = app.world_mut().spawn(stars(halves, 100.0, Color::WHITE)).id();
        (app, row)
    }

    fn run(app: &mut App, frames: u32) {
        for _ in 0..frames {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f64(1.0 / 180.0));
            app.update();
        }
    }

    /// How far each star is filled, from 0 to 1, as it is drawn.
    fn filled(app: &mut App) -> Vec<f32> {
        let side = 100.0 * ICON;
        let mut windows = app.world_mut().query_filtered::<(&Pose, &ChildOf), With<Window>>();
        let mut stars = app.world_mut().query::<&Star>();
        let world = app.world();
        let mut found: Vec<_> = windows
            .iter(world)
            .map(|(pose, star)| (stars.get(world, star.parent()).unwrap().0, 1.0 + pose.at.x / side))
            .collect();
        found.sort_by_key(|(index, _)| *index);
        found.into_iter().map(|(_, part)| part).collect()
    }

    #[test]
    fn stars_fill_in_halves() {
        for (halves, wanted) in [(0, [0.0; 5]), (5, [1.0, 1.0, 0.5, 0.0, 0.0]), (10, [1.0; 5]), (99, [1.0; 5])] {
            let (mut app, _) = app(halves);
            run(&mut app, 1);
            assert_eq!(filled(&mut app), wanted, "{halves}");
        }
    }

    #[test]
    fn they_fill_from_the_left_and_come_to_rest() {
        let (mut app, row) = app(0);
        run(&mut app, 1);
        app.world_mut().get_mut::<Stars>(row).unwrap().set(10);
        for _ in 0..200 {
            run(&mut app, 1);
            let parts = filled(&mut app);
            assert!(parts.windows(2).all(|two| two[0] >= two[1]), "{parts:?}");
        }
        assert_eq!(filled(&mut app), [1.0; 5]);
        assert!(app.world().get::<Stars>(row).unwrap().resting);
    }

    #[test]
    fn a_half_more_or_less_stays_in_range() {
        assert_eq!((step(0, false), step(0, true), step(9, true), step(MOST, true)), (0, 1, 10, 10));
    }

    #[test]
    fn a_forgotten_pointer_hides_nothing() {
        let mut stars = Stars::new(4, 100.0);
        stars.aim = Some(9);
        assert_eq!(stars.shown(), 9);
        stars.set(4);
        assert_eq!(stars.shown(), 9, "nothing changed");
        stars.set(5);
        assert_eq!(stars.shown(), 5);
    }
}
