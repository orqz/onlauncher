//! The pill with the views of this screen, and the white plate in it.
use super::{Layout, root};
use crate::{
    backdrop::INSET,
    motion::{Feel, Spring},
    parts::at,
    state::{Action, App},
    theme,
    views::{
        Screen, Slide,
        bar::{self, HEIGHT, Word},
        differs,
        kit::Kit,
    },
    you::{Part, View},
};
use bevy::prelude::*;

const TOP: f32 = INSET + 40.0;
/// The first shelf.
const SHELVES: usize = 3;

/// The row with the pill.
#[derive(Component)]
pub struct Bar;

#[derive(Default)]
pub struct Memory {
    shown: Option<[usize; 3]>,
    bar: bar::Bar,
    focus: Spring,
}

pub fn update(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    sizes: Query<&ComputedNode>,
    mut nodes: Query<&mut Node>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    if Screen::of(&app) != Screen::You {
        memory.bar.leave(&mut kit);
        *memory = default();
        return;
    }
    let Some(screen) = root(&screens) else { return };
    if differs(&mut memory.shown, app.you.counts) {
        let word = |(index, view): (usize, View)| Word {
            name: view.name().into(),
            count: index.checked_sub(SHELVES).map(|shelf| app.you.counts[shelf]).filter(|count| *count > 0),
            apart: index == SHELVES,
            click: Some(Action::Filter(index)),
        };
        let words: Vec<_> = View::ALL.into_iter().enumerate().map(word).collect();
        let root = memory.bar.row(&mut kit, screen, Node { width: auto(), ..at(theme::EDGE, TOP, 0.0, HEIGHT) });
        kit.commands.entity(root).insert((Bar, ZIndex(1)));
        memory.bar.build(&mut kit.commands, root, &words);
    }
    memory.focus.follow((!app.menu && app.you.part == Part::Bar) as u8 as f32, Feel::QUICK, kit.dt());
    let size = 1.0 + 0.05 * memory.focus.at;
    memory.bar.draw(&mut kit, &sizes, &mut nodes, layout.unit, app.you.view.place(), f32::INFINITY, size);
}
