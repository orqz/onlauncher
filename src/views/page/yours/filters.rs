//! The filters above the list of all achievements, next to the logo of the game.
use super::super::{
    Motion, Nodes,
    place::{EDGE, HEAD, RIGHT, TOP},
};
use super::draw::FAINT;
use crate::{
    motion::{Feel, Spring},
    parts::{at, label},
    state::{Action, App, Filter},
    views::{
        bar::{Bar, PROFILE, Word},
        kit::Kit,
    },
};
use bevy::prelude::*;

/// Between the end of the logo and the filters, and between those and the text beside them.
const BEHIND: f32 = 20.0;
const APART: f32 = 44.0;
/// Width of that text.
const EXPLAINED: f32 = 330.0;

#[derive(Default)]
pub struct Memory {
    bar: Bar,
    /// The row, and the text after the pill.
    parts: Option<[Entity; 2]>,
    counts: [usize; 3],
    focus: Spring,
}

pub fn update(
    app: Res<App>,
    motion: Res<Motion>,
    parents: Res<Nodes>,
    sizes: Query<&ComputedNode>,
    mut nodes: Query<&mut Node>,
    mut views: Query<&mut Visibility>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let Some(list) = app.page.yours.list.as_ref().filter(|_| motion.open && app.listing()) else {
        memory.bar.leave(&mut kit);
        *memory = default();
        return;
    };
    let counts = app.list_counts();
    if memory.parts.is_none() || memory.counts != counts {
        let row = Node { column_gap: px(APART), align_items: AlignItems::Center, ..at(EDGE, TOP, 0.0, HEAD) };
        let root = memory.bar.row(&mut kit, parents.window, row);
        let words = Filter::ALL.iter().zip(counts).enumerate().map(|(index, (filter, count))| Word {
            name: filter.name().into(),
            count: Some(count),
            apart: false,
            click: Some(Action::Filter(index)),
        });
        memory.bar.build(&mut kit.commands, root, &words.collect::<Vec<_>>());
        let words = (label("% of players who have it", 21.0, 600, FAINT), Visibility::Hidden, ChildOf(root));
        (memory.parts, memory.counts) = (Some([root, kit.commands.spawn(words).id()]), counts);
    }
    let Some([root, words]) = memory.parts else { return };

    memory.focus.follow((list.above && !app.menu) as u8 as f32, Feel::QUICK, kit.dt());
    let chosen = Filter::ALL.iter().position(|filter| *filter == list.filter).unwrap_or(0);
    let unit = motion.unit.max(0.01);
    let size = 1.0 + 0.05 * memory.focus.at;
    if memory.bar.draw(&mut kit, &sizes, &mut nodes, unit, chosen, f32::INFINITY, size).is_none() {
        return;
    }
    let left = motion.head.max(EDGE) + BEHIND;
    if let Ok(mut node) = nodes.get_mut(root)
        && node.left != px(left)
    {
        node.left = px(left);
    }
    // A long logo leaves no room for the explanation.
    let room = motion.room.0.x - RIGHT - PROFILE - left - memory.bar.wide(&sizes, unit);
    if let Ok(mut view) = views.get_mut(words) {
        view.set_if_neq(if room > EXPLAINED { Visibility::Inherited } else { Visibility::Hidden });
    }
}
