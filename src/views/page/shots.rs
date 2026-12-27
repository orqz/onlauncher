//! The screenshots. The small ones of the first part grow into the large ones of the second.
use super::{
    Focus, Motion, Nodes,
    place::{Room, SMALL},
    size,
};
use crate::{
    art::Art,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fit, Flow, Line, Paint, Picture, Pose, Press, at, filling, picture},
    state::{Action, App, Strip},
    theme,
    worker::Worker,
};
use bevy::{prelude::*, ui::LayoutConfig};
use std::path::PathBuf;

/// Shape of all of them. What does not fit is cut.
pub const SHAPE: f32 = 16.0 / 9.0;
pub const RADIUS: f32 = 26.0;
/// Behind a picture that is still loading.
pub const EMPTY: Color = Color::srgb(0.086, 0.086, 0.106);
/// How far the plate reaches over the edge of a screenshot.
const RING: f32 = 8.0;
const BELOW: Vec2 = Vec2::new(0.0, 150.0);

pub struct Shot {
    path: PathBuf,
    root: Entity,
    picture: Entity,
}

#[derive(Default)]
pub struct Memory {
    game: String,
    shots: Vec<Shot>,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    nodes: Res<Nodes>,
    worker: Res<Worker>,
    mut art: ResMut<Art>,
    mut motion: ResMut<Motion>,
    mut flows: Query<&mut Flow>,
    mut places: Query<(&mut Node, &mut Pose, &mut Press)>,
    mut pictures: Query<&mut Picture>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let motion = &mut *motion;
    let game = app.game().filter(|_| motion.open);
    let paths = game.and_then(|game| app.detail(game)).map_or(&[][..], |details| &details.screenshots);
    let same = memory.game == motion.game && memory.shots.iter().map(|shot| &shot.path).eq(paths);
    if !same || !motion.open {
        let framed = motion.focus.filter(|_| !motion.open).map(|focus| focus.item);
        for (order, shot) in memory.shots.drain(..).enumerate() {
            if framed == Some((Strip::Screenshots, order)) {
                // The plate stays behind, so the picture takes a frame of its own along.
                let ring = Outline { width: px(RING * motion.down()), color: Color::NONE, ..default() };
                commands.entity(shot.root).insert((ring, Line(theme::WHITE)));
            }
            if let Ok(mut flow) = flows.get_mut(shot.root) {
                flow.leave(order.min(3), BELOW);
            }
        }
    }
    if !motion.open {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let (first, corner) = motion.room.shots(motion.buttons);
    for (spring, goal) in motion.first.iter_mut().zip(corner.to_array()) {
        if memory.shots.is_empty() {
            *spring = Spring::rest(goal);
        }
        spring.follow(goal, still.feel(Feel::NORMAL), dt);
    }
    if !same || memory.shots.is_empty() {
        memory.game.clone_from(&motion.game);
        for (index, path) in paths.iter().enumerate() {
            let place = live(motion, index);
            let node =
                Node { border_radius: BorderRadius::all(px(RADIUS)), ..at(0.0, 0.0, place.width(), place.height()) };
            let root = commands
                .spawn((
                    (
                        node,
                        BackgroundColor(Color::NONE),
                        Paint(EMPTY),
                        Press::default(),
                        LayoutConfig { use_rounding: false },
                    ),
                    Pose::at(place.min.x, place.min.y),
                    Flow::arrive(3 + index.min(3) * 2, BELOW),
                    Click(Action::PickOn(Strip::Screenshots, index)),
                    ChildOf(nodes.shots),
                ))
                .id();
            let node = Node { border_radius: BorderRadius::all(px(RADIUS)), ..filling() };
            let small = (SMALL.x * motion.unit).ceil() as u32;
            let picture = commands.spawn((picture(None, small, Fit::Cover(SHAPE), node), ChildOf(root))).id();
            memory.shots.push(Shot { path: path.clone(), root, picture });
        }
    }

    if app.strip == Strip::Screenshots {
        motion.reel_goal = motion.room.reel(app.focus, paths.len(), motion.reel_goal);
    }
    let goal = motion.reel_goal;
    motion.reel.follow(goal, still.feel(Feel::NORMAL), dt);

    let lower = app.strip != Strip::Buttons;
    // Loaded once the page has come to rest, so that they are there when somebody goes down.
    let early = motion.age > 0.7;
    for (index, shot) in memory.shots.iter().enumerate() {
        let place = live(motion, index);
        let focused = app.strip == Strip::Screenshots && app.focus == index;
        if let Ok((mut node, mut pose, mut press)) = places.get_mut(shot.root) {
            size(&mut node, place.size(), RADIUS);
            if pose.at != place.min {
                pose.at = place.min;
            }
            if focused && app.page.tap {
                press.tap();
            }
        }
        let (small, large) = ((SMALL.x * motion.unit).ceil() as u32, pixels(Room::large(index), motion.unit));
        if early || lower {
            art.get(&shot.path, large, &worker);
        }
        if let Ok(mut picture) = pictures.get_mut(shot.picture) {
            let picture = picture.bypass_change_detection();
            // At rest a picture has just the pixels it is shown with, which keeps it clean.
            picture.resize(if lower || motion.down.at > 0.02 { large } else { small }, SHAPE);
            if index < first || early || lower {
                picture.set(Some(shot.path.clone()));
            }
        }
    }

    // The plate waits under the first one, and grows out of it on the way down.
    let index = if app.strip == Strip::Screenshots { app.focus } else { 0 };
    if matches!(app.strip, Strip::Offers | Strip::Yours | Strip::Pictures | Strip::More) || memory.shots.is_empty() {
        return;
    }
    let press =
        memory.shots.get(index).and_then(|shot| places.get(shot.root).ok()).map_or(1.0, |(_, pose, _)| pose.press);
    motion.focus = Some(Focus {
        item: (Strip::Screenshots, index),
        place: moved(live(motion, index), motion.lift()).inflate(RING * motion.down()),
        radius: RADIUS + RING,
        press,
    });
}

fn moved(place: Rect, down: f32) -> Rect {
    Rect { min: place.min + Vec2::Y * down, max: place.max + Vec2::Y * down }
}

/// Where a screenshot is right now.
pub fn live(motion: &Motion, index: usize) -> Rect {
    let [x, y] = motion.first.map(|spring| spring.at);
    motion.room.between(index, Vec2::new(x, y), motion.reel.at, motion.down())
}

/// The width to load a picture in, for a place of this size.
pub fn pixels(place: Rect, unit: f32) -> u32 {
    (place.width() * unit).ceil() as u32
}
