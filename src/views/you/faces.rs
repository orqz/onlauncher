//! The faces of friends at the right edge. They lead to the panel on the home screen.
use super::{Layout, leave, root};
use crate::{
    friends::{Friends, Status},
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fade, Flow, Line, Pose, Press, at, avatar, dark_pill},
    state::{Action, App},
    theme,
    views::{Screen, Slide, differs, home},
    you::Part,
};
use bevy::prelude::*;
use std::path::PathBuf;

const WIDTH: f32 = 76.0;
const FACE: f32 = 58.0;
const PITCH: f32 = FACE + 14.0;
const PADDING: f32 = 9.0;
const MOST: usize = 7;

type Face = (String, Option<PathBuf>, Status);

#[derive(Default)]
pub struct Memory {
    shown: Option<(Vec<Face>, Layout)>,
    root: Option<Entity>,
    focus: Spring,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    friends: Res<Friends>,
    still: Res<Still>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut lines: Query<&mut Line>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let Some(screen) = root(&screens) else { return };
    // Those who are here come first.
    let people = app.friends.people.iter().filter_map(|person| friends.list.get(person.index)).take(MOST);
    let faces: Vec<Face> = match app.friends.ready {
        true => people.map(|friend| (friend.name.clone(), friend.avatar.clone(), friend.status)).collect(),
        false => vec![],
    };
    if differs(&mut memory.shown, (faces, *layout)) {
        let first = memory.root.is_none();
        let faces = memory.shown.as_ref().map_or(&[][..], |(faces, _)| faces);
        if let Some(old) = memory.root.take() {
            if faces.is_empty() {
                leave(&mut flows, old, 0, Vec2::new(160.0, 0.0));
            } else {
                commands.entity(old).despawn();
            }
        }
        if !faces.is_empty() {
            let height = faces.len() as f32 * PITCH - (PITCH - FACE) + 2.0 * PADDING;
            let left = layout.screen.x - home::EDGE - WIDTH;
            let node = at(left, (layout.screen.y - height) / 2.0, WIDTH, height);
            let from = Vec2::new(if first { 160.0 } else { 0.0 }, 0.0);
            let column =
                (dark_pill(node), Press::default(), Click(Action::Friends), Flow::arrive(1, from), ChildOf(screen));
            let column = commands.spawn(column).id();
            let ring = Outline { width: px(3), offset: px(3), color: Color::NONE };
            commands.entity(column).insert((ring, Line(theme::WHITE.with_alpha(0.0))));
            for (index, (name, picture, status)) in faces.iter().enumerate() {
                let dot = match status {
                    Status::Online => Some(theme::ONLINE),
                    Status::Away => Some(theme::AWAY),
                    Status::Busy => Some(theme::BUSY),
                    Status::Offline => None,
                };
                let seen = if dot.is_some() { 1.0 } else { 0.5 };
                let place = at((WIDTH - FACE) / 2.0, PADDING + index as f32 * PITCH, FACE, FACE);
                commands.spawn((place, Fade(seen), Pickable::IGNORE, ChildOf(column))).with_child(avatar(
                    name,
                    picture.clone(),
                    theme::face(name),
                    dot,
                ));
            }
            memory.root = Some(column);
        }
    }
    let Some(root) = memory.root else { return };
    let dt = time.delta_secs().min(0.05);
    let focus = app.you.part == Part::Friends && !app.menu;
    memory.focus.follow(focus as u8 as f32, Feel::QUICK, dt);
    let light = memory.focus.at.clamp(0.0, 1.0);
    if let Ok(mut line) = lines.get_mut(root) {
        line.set_if_neq(Line(theme::WHITE.with_alpha(light)));
    }
    let grown = if still.0 { 1.0 } else { 1.0 + 0.04 * light };
    home::put(&mut commands, &mut poses, root, Vec2::ZERO, Vec2::splat(grown));
}
