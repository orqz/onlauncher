//! The rows in the panel and their controls.
//!
//! Every row exists twice, light on dark and dark on white. Moving parts have a `Moving`, and one set of springs
//! controls both copies, so they never differ while the plate passes over them.
use super::place::{Layout, PAD, chip};
use crate::views::control::{HALF, Inks, Part, arrow, button, buttons, inks, pickable, slider, switch, weight};
use crate::{
    input::Click,
    motion::{Feel, Spring, Still, passed},
    parts::{Fade, Line, Paint, Pose, at, centered, fit, label, pill, sized},
    settings::{CHIPS, CORNERS, Control, Item, Link, Spot, title},
    state::{Action, App},
    theme::{self, text},
};
use bevy::{platform::collections::HashMap, prelude::*, text::LineHeight};

/// The colour for problems is too light to read on white.
const BAD_ON_WHITE: Color = Color::srgb(0.700, 0.215, 0.150);
/// Width of a text between two arrows.
const LIST: f32 = 236.0;
const SEGMENT: f32 = 124.0;

#[derive(Component, Clone, Copy)]
pub struct Moving {
    item: Item,
    dark: bool,
    what: What,
}

#[derive(Clone, Copy)]
enum What {
    Part(Part),
    /// The pill behind the chosen word.
    Segment,
    Word(usize),
    Corner(usize),
    CornerInk(usize),
    Chip(usize),
    ChipWord(usize),
    /// Around the number in focus.
    Ring,
}

/// A slider that can be dragged with the mouse.
#[derive(Component)]
pub struct Slide(pub Item);

/// The part of a control that decides which nodes it needs. Values only move them.
pub fn shape(control: Control) -> Control {
    match control {
        Control::Switch(_) => Control::Switch(false),
        Control::Slider(..) => Control::Slider(0.0, 0.0, String::new()),
        Control::Style(_) => Control::Style(false),
        Control::Corner(_) => Control::Corner(CORNERS[0]),
        Control::Numbers(_) => Control::Numbers([false; 9]),
        other => other,
    }
}

/// Text that may take several lines.
pub fn lines(words: &str, size: f32, color: Color) -> impl Bundle {
    lines_of(words, size, 500, color)
}

pub fn lines_of(words: &str, size: f32, weight: u16, color: Color) -> impl Bundle {
    (text(words, size, weight, Color::NONE), LineHeight::RelativeToFont(1.25), Paint(color))
}

pub fn fill(
    parent: &mut ChildSpawnerCommands,
    layout: &Layout,
    item: Item,
    words: &(String, bool),
    control: &Control,
    dark: bool,
) {
    let numbers = matches!(control, Control::Numbers(_));
    let node = Node {
        padding: if numbers { UiRect::new(px(PAD), px(PAD), px(22), px(0)) } else { UiRect::horizontal(px(PAD)) },
        justify_content: JustifyContent::SpaceBetween,
        align_items: if numbers { AlignItems::FlexStart } else { AlignItems::Center },
        column_gap: px(24),
        height: percent(100),
        ..at(0.0, 0.0, layout.inner() + PAD * 2.0, 0.0)
    };
    parent.spawn((node, Pickable::IGNORE)).with_children(|row| {
        let column = Node { flex_direction: FlexDirection::Column, row_gap: px(3), flex_shrink: 1.0, ..default() };
        row.spawn((column, Pickable::IGNORE)).with_children(|column| {
            column.spawn(label(title(item), 27.0, weight(dark), inks(dark).ink));
            let (words, wrong) = words;
            if !words.is_empty() {
                let color = match (wrong, dark) {
                    (true, true) => BAD_ON_WHITE,
                    (true, false) => theme::BAD,
                    (false, true) => theme::QUIET_DARK,
                    (false, false) => theme::MUTED,
                };
                column.spawn(lines(words, 20.0, color));
            }
        });
        let end = Node { align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
        row.spawn((end, Pickable::IGNORE)).with_children(|end| controls(end, item, control, dark));
    });
    if numbers {
        chips(parent, item, dark);
    }
}

fn controls(end: &mut ChildSpawnerCommands, item: Item, control: &Control, dark: bool) {
    let moving = |what| Moving { item, dark, what };
    let Inks { ink, faint, quiet, .. } = inks(dark);
    let click = |at| Click(Action::Set(Spot::Part(item, at)));
    match control {
        Control::Switch(_) => switch(end, dark, |part| moving(What::Part(part))),
        Control::Slider(..) => slider(end, dark, Slide(item), |part| moving(What::Part(part))),
        Control::Style(_) => {
            let back = if dark { theme::DARK.with_alpha(0.2) } else { HALF.with_alpha(0.025) };
            end.spawn((pill(sized(SEGMENT * 2.0 + 10.0, 56.0), back), Pickable::IGNORE)).with_children(|choice| {
                choice.spawn((pill(at(5.0, 5.0, SEGMENT, 46.0), ink), moving(What::Segment), Pickable::IGNORE));
                for (index, words) in ["One line", "Detailed"].into_iter().enumerate() {
                    let node = centered(at(5.0 + index as f32 * SEGMENT, 5.0, SEGMENT, 46.0));
                    choice
                        .spawn((node, click(index), pickable(dark)))
                        .with_child((label(words, 21.0, 600, ink), moving(What::Word(index))));
                }
            });
        }
        Control::Corner(_) => {
            for index in 0..CORNERS.len() {
                let node = Node {
                    border_radius: BorderRadius::all(px(18)),
                    margin: px(if index == 0 { 0 } else { 14 }).left(),
                    ..centered(sized(72.0, 56.0))
                };
                end.spawn((
                    node,
                    BackgroundColor(Color::NONE),
                    Paint(faint),
                    moving(What::Corner(index)),
                    click(index),
                    pickable(dark),
                ))
                .with_children(|button| {
                    let screen =
                        Node { border: px(2.6).all(), border_radius: BorderRadius::all(px(7)), ..sized(39.0, 29.0) };
                    let ink = moving(What::CornerInk(index));
                    button
                        .spawn((screen, BorderColor::all(Color::NONE), Line(quiet), ink, Pickable::IGNORE))
                        .with_child((
                            Node {
                                border_radius: BorderRadius::all(px(2)),
                                ..at([2.4, 23.4][index % 2], [2.4, 15.4][index / 2], 8.0, 6.0)
                            },
                            BackgroundColor(Color::NONE),
                            Paint(quiet),
                            ink,
                            Pickable::IGNORE,
                        ));
                });
            }
        }
        Control::List(name) => {
            end.spawn(arrow("‹", dark, click(0)));
            let (name, size) = fit(name, LIST, &[(23.0, 1), (20.0, 2)]);
            let words = (text(name, size, 600, Color::NONE), LineHeight::RelativeToFont(1.2), Paint(ink));
            let words = (words, TextLayout::justify(Justify::Center), Node { max_width: px(LIST), ..default() });
            end.spawn((centered(sized(LIST, 72.0)), Pickable::IGNORE)).with_child(words);
            end.spawn(arrow("›", dark, click(1)));
        }
        Control::Button(words) => button(end, words, dark),
        Control::Link(link) => {
            let words = match link {
                Link::Missing => return button(end, "Connect", dark),
                Link::Asked(chosen) => return buttons(end, ["Change", "Remove"], *chosen, dark, click),
                Link::Checking => "Checking",
                Link::Works => "Connected",
                Link::Refused => "Not connected",
                Link::Unsure => "Not checked",
            };
            if *link == Link::Works {
                let dot = Node { margin: px(12).right(), ..sized(13.0, 13.0) };
                end.spawn((pill(dot, theme::ONLINE), Pickable::IGNORE));
            }
            end.spawn(label(words, 22.0, 600, quiet));
        }
        Control::Nothing | Control::Numbers(_) => {}
    }
}

fn chips(row: &mut ChildSpawnerCommands, item: Item, dark: bool) {
    for (index, words) in CHIPS.into_iter().enumerate() {
        let place = chip(index);
        let node = Node {
            border: px(2).all(),
            border_radius: BorderRadius::MAX,
            ..centered(at(place.min.x, place.min.y, place.width(), place.height()))
        };
        row.spawn((
            node,
            BackgroundColor(Color::NONE),
            Paint(Color::NONE),
            BorderColor::all(Color::NONE),
            Line(Color::NONE),
            Moving { item, dark, what: What::Chip(index) },
            Click(Action::Set(Spot::Part(item, index))),
            pickable(dark),
        ))
        .with_child((label(words, 21.0, 600, Color::NONE), Moving { item, dark, what: What::ChipWord(index) }));
    }
    if dark {
        row.spawn((
            Node {
                border: px(3).all(),
                border_radius: BorderRadius::MAX,
                ..at(0.0, 0.0, 0.0, chip(0).height() + 12.0)
            },
            BorderColor::all(Color::NONE),
            Line(theme::DARK),
            Pose::default(),
            Fade(0.0),
            Moving { item, dark, what: What::Ring },
            Pickable::IGNORE,
        ));
    }
}

/// The animated values of every control.
#[derive(Default)]
pub struct Values {
    /// Switches and sliders, from 0 to 1.
    parts: HashMap<Item, Spring>,
    style: Option<Spring>,
    corners: [Option<Spring>; 4],
    chips: [Option<Spring>; 9],
    /// Left, top and width of the ring, and its opacity.
    ring: Option<[Spring; 3]>,
    ringed: Spring,
}

pub fn animate(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    mut values: Local<Values>,
    mut moving: Query<(
        &Moving,
        Option<&mut Paint>,
        Option<&mut Line>,
        Option<&mut Pose>,
        Option<&mut Text>,
        Option<&mut Fade>,
        &mut Node,
    )>,
) {
    let dt = passed(&time);
    let settings = &app.settings;
    let values = &mut *values;
    let toward = |spring: &mut Option<Spring>, target: f32, feel: Feel| {
        let spring = spring.get_or_insert(Spring::rest(target));
        spring.follow(target, still.feel(feel), dt);
        spring.at
    };
    let items = settings.items();
    for &item in &items {
        let target = match settings.control(&app.config, item) {
            Control::Switch(on) => on as u8 as f32,
            Control::Slider(part, step, _) => {
                let held = if settings.inside && settings.item() == item { app.lean.x * step } else { 0.0 };
                (part + held).clamp(0.0, 1.0)
            }
            Control::Style(detailed) => {
                toward(&mut values.style, detailed as u8 as f32, Feel::QUICK);
                continue;
            }
            Control::Corner(corner) => {
                for (index, spring) in values.corners.iter_mut().enumerate() {
                    toward(spring, (CORNERS[index] == corner) as u8 as f32, Feel::QUICK);
                }
                continue;
            }
            Control::Numbers(on) => {
                for (index, spring) in values.chips.iter_mut().enumerate() {
                    toward(spring, on[index] as u8 as f32, Feel::QUICK);
                }
                continue;
            }
            _ => continue,
        };
        let spring = values.parts.entry(item).or_insert(Spring::rest(target));
        spring.follow(target, still.feel(Feel::QUICK), dt);
    }
    let place = chip(settings.chip.min(CHIPS.len() - 1));
    let ringed = settings.inside && settings.item() == Item::Numbers;
    let goal = [place.min.x - 6.0, place.min.y - 6.0, place.width() + 12.0];
    if !ringed && values.ringed.at < 0.01 {
        values.ring = None;
    }
    let ring = values.ring.get_or_insert(goal.map(Spring::rest));
    for (spring, goal) in ring.iter_mut().zip(goal) {
        spring.follow(goal, still.feel(Feel::QUICK), dt);
    }
    values.ringed.follow(ringed as u8 as f32, Feel::QUICK, dt);

    for (moving, paint, line, pose, text, fade, mut node) in &mut moving {
        let dark = moving.dark;
        let Inks { ink, paper, faint, quiet } = inks(dark);
        let along = values.parts.get(&moving.item).map_or(0.0, |spring| spring.at);
        let style = values.style.map_or(0.0, |spring| spring.at);
        let near = |index: usize| values.corners[index].map_or(0.0, |spring| spring.at).clamp(0.0, 1.0);
        let on = |index: usize| values.chips[index].map_or(0.0, |spring| spring.at).clamp(0.0, 1.0);
        let mut color = None;
        let mut edge = None;
        let mut x = None;
        match moving.what {
            What::Part(part) => {
                if let (Some(mut text), Control::Slider(.., value)) = (text, settings.control(&app.config, moving.item))
                {
                    text.set_if_neq(Text(crate::words::say(&value)));
                }
                part.draw(along, dark, paint, pose, &mut node);
                continue;
            }
            What::Segment => x = Some(style * SEGMENT),
            What::Word(index) => {
                let chosen = if index == 1 { style } else { 1.0 - style };
                color = Some(ink.with_alpha(if dark { 0.88 } else { 0.48 }).mix(&paper, chosen.clamp(0.0, 1.0)));
            }
            What::Corner(index) => color = Some(faint.mix(&ink, near(index))),
            What::CornerInk(index) => {
                let ink = quiet.mix(&paper, near(index));
                (color, edge) = (Some(ink), Some(ink));
            }
            What::Chip(index) => {
                let outline = ink.with_alpha(if dark { 0.55 } else { 0.09 });
                (color, edge) = (Some(ink.with_alpha(on(index))), Some(outline.mix(&ink, on(index))));
            }
            What::ChipWord(index) => {
                color = Some(ink.with_alpha(if dark { 0.85 } else { 0.38 }).mix(&paper, on(index)))
            }
            What::Ring => {
                let [left, top, width] = ring.map(|spring| spring.at);
                if node.width != px(width) {
                    node.width = px(width);
                }
                if let Some(mut pose) = pose {
                    pose.set_if_neq(Pose::at(left, top));
                }
                if let Some(mut fade) = fade {
                    fade.set_if_neq(Fade(values.ringed.at));
                }
                continue;
            }
        }
        if let (Some(color), Some(mut paint)) = (color, paint) {
            paint.set_if_neq(Paint(color));
        }
        if let (Some(color), Some(mut line)) = (edge, line) {
            line.set_if_neq(Line(color));
        }
        if let (Some(x), Some(mut pose)) = (x, pose) {
            let wanted = Pose { at: Vec2::new(x, 0.0), ..*pose };
            pose.set_if_neq(wanted);
        }
    }
}
