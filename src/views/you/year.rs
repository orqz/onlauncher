//! The button next to the pill that opens the year in review, around New Year.
use super::{Layout, bar::Bar, leave, root};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring},
    parts::{Flow, Icon, Paint, Pose, at, dark_pill, light_up, second_button},
    state::{Action, App},
    theme,
    views::{Screen, Slide, differs, home},
    you::Part,
};
use bevy::prelude::*;

const TOP: f32 = INSET + 40.0;
const BAR: f32 = 76.0;
const GAP: f32 = 20.0;
/// What the profile on the right takes.
const PROFILE: f32 = 444.0;

#[derive(Default)]
pub struct Memory {
    shown: Option<Option<i32>>,
    /// The pill and the button in it.
    parts: Option<(Entity, Entity)>,
    lit: Spring,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    bar: Query<&ComputedNode, With<Bar>>,
    sizes: Query<&ComputedNode>,
    children: Query<&Children>,
    mut paints: Query<&mut Paint>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let year = app.you.year.filter(|_| Screen::of(&app) == Screen::You);
    if differs(&mut memory.shown, year) {
        if let Some((old, _)) = memory.parts.take() {
            leave(&mut flows, old, 1, Vec2::new(0.0, -150.0));
        }
        if let (Some(year), Some(screen)) = (year, root(&screens)) {
            let node = Node {
                width: auto(),
                padding: px(5).all(),
                align_items: AlignItems::Center,
                ..at(theme::EDGE, TOP, 0.0, BAR)
            };
            let pill = (dark_pill(node), Flow::arrive(2, Vec2::new(0.0, -150.0)), ZIndex(1), ChildOf(screen));
            let pill = commands.spawn(pill).id();
            let button = second_button(&format!("Your {year}"), Icon::Play);
            memory.parts = Some((pill, commands.spawn((button, Click(Action::Review), ChildOf(pill))).id()));
        }
    }
    let Some((pill, button)) = memory.parts else { return };
    let light = !app.menu && app.you.part == Part::Year;
    memory.lit.follow(light as u8 as f32, Feel::QUICK, time.delta_secs().min(0.05));
    light_up(button, memory.lit.at.clamp(0.0, 1.0), &mut paints, &children);
    // Words decide how wide both are, so this is known one frame after they were made.
    let width = |node: Option<&ComputedNode>| node.map_or(0.0, |node| node.size.x) / layout.unit;
    let (bar, own) = (width(bar.iter().last()), width(sizes.get(pill).ok()));
    let next_to = theme::EDGE + bar + GAP + own + GAP < layout.screen.x - PROFILE;
    let place = if next_to { Vec2::new(bar + GAP, 0.0) } else { Vec2::new(0.0, BAR + 14.0) };
    home::put(&mut commands, &mut poses, pill, place, Vec2::splat(1.0 + 0.04 * memory.lit.at));
}
