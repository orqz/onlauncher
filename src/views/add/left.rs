//! What is selected: where it is, its name, and what was found in it.
use super::{
    BOTTOM, EDGE, Layout, Screen,
    words::{self, Fact, Page},
};
use crate::{
    backdrop::Stage,
    parts::{Count, Flow, Paint, label, tag},
    state::App,
    theme::{self, text},
    views::home::words::fit,
};
use bevy::{prelude::*, text::LineHeight};

/// Height of the buttons, and the space between them and the words.
const BELOW: f32 = 86.0 + 36.0;
/// How far parts travel when the selection changes.
const TRAVEL: f32 = 64.0;

struct Group {
    root: Entity,
    /// What moves by itself, from top to bottom.
    parts: Vec<Entity>,
    /// Holds the facts, which often come later than the rest.
    row: Entity,
    facts: Vec<Entity>,
    page: Page,
}

#[derive(Default)]
pub struct Memory {
    group: Option<Group>,
    /// Groups on their way out, and the seconds they have left.
    old: Vec<(Entity, f32)>,
    width: f32,
    revision: u64,
    slow: bool,
    page: Page,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    stage: Res<Stage>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    let memory = &mut *memory;
    memory.old.retain_mut(|(group, left)| {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            commands.entity(*group).despawn();
        }
        *left > 0.0
    });
    // Most answers are there at once; only a slow one needs a word.
    let slow = app.settle > 0.6 || app.opening.as_ref().is_some_and(|o| o.since.elapsed().as_millis() > 400);
    if memory.revision != app.revision || memory.slow != slow {
        (memory.revision, memory.slow) = (app.revision, slow);
        memory.page = words::page(&app, slow);
    }
    let page = &memory.page;

    // Parts leave the way the selection moves, and the new ones come after them.
    let travel = stage.travel * TRAVEL;
    if memory.group.as_ref().is_some_and(|group| group.page.about != page.about || memory.width != layout.words)
        && let Some(group) = memory.group.take()
    {
        for (order, part) in group.parts.iter().chain(&group.facts).enumerate() {
            if let Ok(mut flow) = flows.get_mut(*part) {
                flow.leave(order, travel);
            }
        }
        memory.old.push((group.root, 1.0));
    }
    let Some(group) = &mut memory.group else {
        // While the list runs, words would only flicker.
        if app.settle > 0.07 && !page.title.is_empty() {
            memory.width = layout.words;
            memory.group = Some(spawn(&mut commands, screen, page, travel, layout.words));
        }
        return;
    };
    if group.page.facts != page.facts {
        for fact in group.facts.drain(..) {
            if let Ok(mut flow) = flows.get_mut(fact) {
                flow.leave(0, Vec2::new(0.0, -18.0));
            }
        }
        group.facts = facts(&mut commands, group.row, &page.facts, 1, Vec2::new(0.0, 22.0), layout.words);
        group.page = page.clone();
    }
}

fn spawn(commands: &mut Commands, screen: Entity, page: &Page, travel: Vec2, width: f32) -> Group {
    let column = Node {
        position_type: PositionType::Absolute,
        left: px(EDGE),
        bottom: px(BOTTOM + BELOW),
        width: px(width),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        ..default()
    };
    let root = commands.spawn((column, Pickable::IGNORE, ChildOf(screen))).id();
    // The words before need a moment to leave.
    let mut parts = vec![];
    if !page.within.is_empty() {
        let within = tag(page.within.as_str(), 21.0, theme::WHITE, theme::OUTLINE);
        parts.push(commands.spawn((within, Flow::arrive(2, -travel), ChildOf(root))).id());
    }
    // It leans wide, which would make short names too small.
    let (title, size) = fit(&page.title, width * 1.18, &[(84.0, 1), (66.0, 2), (52.0, 3)]);
    let title = (text(title, size, 800, Color::NONE), LineHeight::RelativeToFont(1.05), Paint(theme::WHITE));
    // Large letters have some space on their left, so this looks lined up.
    let block = Node { margin: UiRect { left: px(-4), top: px(26), bottom: px(24), ..default() }, ..default() };
    let block = (block, Flow::arrive(3, -travel), Pickable::IGNORE, ChildOf(root));
    parts.push(commands.spawn(block).with_child(title).id());
    let row = commands.spawn((Node { height: px(40), ..default() }, Pickable::IGNORE, ChildOf(root))).id();
    let facts = facts(commands, row, &page.facts, 4, -travel, width);
    Group { root, parts, row, facts, page: page.clone() }
}

fn facts(commands: &mut Commands, row: Entity, facts: &[Fact], order: usize, from: Vec2, width: f32) -> Vec<Entity> {
    let place = |order: usize, node: Node, commands: &mut Commands| {
        commands.spawn((node, Flow::arrive(order, from), Pickable::IGNORE)).id()
    };
    if let [Fact::Sentence(words)] = facts {
        let node = Node { position_type: PositionType::Absolute, top: px(4), width: px(width.min(620.0)), ..default() };
        let part = place(order, node, commands);
        let words = (text(words.as_str(), 23.0, 500, Color::NONE), LineHeight::RelativeToFont(1.3), Paint(theme::SOFT));
        commands.entity(part).insert(ChildOf(row)).with_child(words);
        return vec![part];
    }
    // Old facts leave from where they are, so the new ones need a line of their own.
    let line = Node { position_type: PositionType::Absolute, column_gap: px(36), ..default() };
    let line = commands.spawn((line, Pickable::IGNORE, ChildOf(row))).id();
    let facts = facts.iter().enumerate().map(|(index, fact)| {
        let node = Node { column_gap: px(9), align_items: AlignItems::FlexEnd, ..default() };
        let part = place(order + index, node, commands);
        commands.entity(part).insert(ChildOf(line)).with_children(|part| {
            let about = match fact {
                Fact::Count(to, about) => {
                    // The unseen final number keeps the space, so its neighbours stay put while it counts.
                    part.spawn((Node::default(), Pickable::IGNORE)).with_children(|space| {
                        space.spawn(label(to.to_string(), 32.0, 700, Color::NONE));
                        let over = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), ..default() };
                        space.spawn((label("", 32.0, 700, theme::WHITE), Count::new(*to, ""), over));
                    });
                    *about
                }
                Fact::Word(word, about) => {
                    part.spawn(label(word.as_str(), 32.0, 700, theme::WHITE));
                    *about
                }
                Fact::Sentence(words) => words,
            };
            // On one line with the larger number.
            part.spawn((label(about, 23.0, 500, theme::SOFT), Node { margin: px(2.4).bottom(), ..default() }));
        });
        part
    });
    facts.collect()
}
