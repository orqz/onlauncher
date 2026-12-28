//! The selection: its location, its name, and what was found in it.
use super::{
    BOTTOM, EDGE, Layout, Screen,
    words::{self, Fact, Page},
};
use crate::{
    backdrop::Stage,
    parts::{Count, Flow, Paint, heading, label, tag},
    state::App,
    theme::{self, text},
    views::kit::{Kit, Leaving},
};
use bevy::{prelude::*, text::LineHeight};

/// Height of the buttons, and the space between them and the text.
const BELOW: f32 = 86.0 + 36.0;
/// How far parts move when the selection changes.
const TRAVEL: f32 = 64.0;

struct Group {
    root: Entity,
    /// The parts that animate separately, from top to bottom.
    parts: Vec<Entity>,
    /// Contains the facts, which often come later than the rest.
    row: Entity,
    facts: Vec<Entity>,
    page: Page,
}

#[derive(Default)]
pub struct Memory {
    group: Option<Group>,
    width: f32,
    revision: u64,
    slow: bool,
    page: Page,
}

pub fn update(
    app: Res<App>,
    stage: Res<Stage>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    let memory = &mut *memory;
    // Most results are there at once; only a slow one needs a message.
    let slow = app.settle > 0.6 || app.opening.as_ref().is_some_and(|o| o.since.elapsed().as_millis() > 400);
    if memory.revision != app.revision || memory.slow != slow {
        (memory.revision, memory.slow) = (app.revision, slow);
        memory.page = words::page(&app, slow);
    }
    let page = &memory.page;

    // Parts leave in the direction of the selection, and the new ones follow them.
    let travel = stage.travel * TRAVEL;
    if memory.group.as_ref().is_some_and(|group| group.page.about != page.about || memory.width != layout.words)
        && let Some(group) = memory.group.take()
    {
        for (order, part) in group.parts.iter().chain(&group.facts).enumerate() {
            kit.leave(*part, order, travel);
        }
        kit.commands.entity(group.root).insert(Leaving(1.0));
    }
    let Some(group) = &mut memory.group else {
        // While the list is scrolled fast, text would only flicker.
        if app.settled() && !page.title.is_empty() {
            memory.width = layout.words;
            memory.group = Some(spawn(&mut kit.commands, screen, page, travel, layout.words));
        }
        return;
    };
    if group.page.facts != page.facts {
        for fact in group.facts.drain(..) {
            kit.leave(fact, 0, Vec2::new(0.0, -18.0));
        }
        group.facts = facts(&mut kit.commands, group.row, &page.facts, 1, Vec2::new(0.0, 22.0), layout.words);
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
    // The old text needs a moment to leave.
    let mut parts = vec![];
    if !page.within.is_empty() {
        let within = tag(page.within.as_str(), 21.0, theme::WHITE, theme::OUTLINE);
        parts.push(commands.spawn((within, Flow::arrive(2, -travel), ChildOf(root))).id());
    }
    // The measured width is rather too wide, which would make short names too small.
    let title = heading(&page.title, width * 1.18, &[(84.0, 1), (66.0, 2), (52.0, 3)], 1.05);
    // Large letters have some space on their left. This aligns them.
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
    // Old facts leave from their place, so the new ones need a line of their own.
    let line = Node { position_type: PositionType::Absolute, column_gap: px(36), ..default() };
    let line = commands.spawn((line, Pickable::IGNORE, ChildOf(row))).id();
    let facts = facts.iter().enumerate().map(|(index, fact)| {
        let node = Node { column_gap: px(9), align_items: AlignItems::FlexEnd, ..default() };
        let part = place(order + index, node, commands);
        commands.entity(part).insert(ChildOf(line)).with_children(|part| {
            let about = match fact {
                Fact::Count(to, about) => {
                    // The invisible final number reserves the space, so its neighbours do not move while it counts.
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
            // On the same baseline as the larger number.
            part.spawn((label(about, 23.0, 500, theme::SOFT), Node { margin: px(2.4).bottom(), ..default() }));
        });
        part
    });
    facts.collect()
}
