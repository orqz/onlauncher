//! The letters to write a note with a controller, like those of the search.
use super::{
    super::{Motion, Nodes},
    Parts,
    place::Plan,
};
use crate::{
    motion::{Feel, Spring, Still, snap, stretch},
    parts::Pose,
    state::App,
    views::games::{key, spawn_keys},
};
use bevy::prelude::*;

const BELOW: Vec2 = Vec2::new(0.0, 150.0);

#[derive(Default)]
pub struct Memory {
    /// The pill, the plate in it, and the dark letters.
    parts: Option<[Entity; 3]>,
    room: f32,
    x: Spring,
    width: Spring,
    typed: usize,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    mut shapes: Query<&mut Node>,
    mut parts: Parts,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let dt = time.delta_secs().min(0.05);
    let (place, room) = Plan::new(motion.room.0, true).letters();
    // Whoever types on a keyboard needs none of them.
    if !motion.open || !app.noting() || !app.gamepad || memory.room != room {
        if let Some([root, ..]) = memory.parts.take() {
            parts.leave(root, BELOW);
        }
        memory.room = room;
        return;
    }
    let (x, width) = key(app.page.yours.key, room);
    let typed = app.note().len();
    let Some([_, plate, dark]) = memory.parts else {
        memory.parts = Some(spawn_keys(&mut parts.commands, nodes.window, place, room, BELOW));
        (memory.x, memory.width, memory.typed) = (Spring::rest(x), Spring::rest(width), typed);
        return;
    };
    memory.x.follow(snap(x, motion.unit), still.feel(Feel::QUICK), dt);
    memory.width.follow(width, still.feel(Feel::QUICK), dt);
    if std::mem::replace(&mut memory.typed, typed) != typed
        && let Ok(mut press) = parts.presses.get_mut(plate)
    {
        press.tap();
    }
    if let Ok(mut node) = shapes.get_mut(plate)
        && node.width != px(memory.width.at)
    {
        node.width = px(memory.width.at);
    }
    if let Ok(mut pose) = parts.poses.get_mut(plate) {
        let scale = stretch(memory.x.speed() * 1.6).yx();
        let wanted = Pose { at: Vec2::new(memory.x.at, 0.0), scale, ..*pose };
        pose.set_if_neq(wanted);
    }
    for part in [plate, dark] {
        parts.fade(part, 1.0);
    }
}
