//! The filters, in a panel next to what fits them.
use super::{LEFT, Screen};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{self, Covered, Flow, Paint, Pose, Press, at, filling, label, plate},
    state::{
        Action, App,
        market::{self, Line, Look, Part},
    },
    theme,
};
use bevy::prelude::*;

pub const TOP: f32 = INSET + 140.0;
pub const WIDTH: f32 = 640.0;
const RIM: f32 = 14.0;
/// Highest a line gets.
const ROW: f32 = 82.0;
const FOOT: f32 = 96.0;
const PAD: f32 = 44.0;
/// Left end and length of a slider, and its thickness.
const TRACK: (f32, f32, f32) = (266.0, 230.0, 14.0);
const KNOB: f32 = 36.0;
const SWITCH: Vec2 = Vec2::new(84.0, 48.0);
const CLEAR: Vec2 = Vec2::new(130.0, 60.0);
const SURPRISE: f32 = 214.0;
/// The two buttons share the last line.
const BUTTONS: usize = 2;

/// One of the two copies of a line, light or dark.
struct Copy {
    value: Option<Entity>,
    fill: Option<Entity>,
    knob: Option<Entity>,
    dark: bool,
}

struct Row {
    line: Line,
    copies: [Copy; 2],
    at: Spring,
}

struct Parts {
    root: Entity,
    plate: Entity,
    rows: Vec<Row>,
    count: Entity,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    /// Top, left, width and height of the plate.
    plate: [Spring; 4],
    here: Spring,
}

/// How high every line is, so that all of them fit above the edge of the screen.
fn high(rows: usize) -> f32 {
    let room = 1080.0 - TOP - 2.0 * RIM - FOOT - INSET - 24.0;
    ROW.min(room / (rows - BUTTONS) as f32)
}

fn area(index: usize, line: Line, rows: usize) -> Rect {
    let row = high(rows);
    if matches!(line, Line::Surprise | Line::Clear) {
        let top = RIM + (rows - BUTTONS) as f32 * row + (FOOT - CLEAR.y) / 2.0;
        let clear = WIDTH - RIM - 16.0 - CLEAR.x;
        let (left, wide) = if line == Line::Clear { (clear, CLEAR.x) } else { (clear - 12.0 - SURPRISE, SURPRISE) };
        return Rect::new(left, top, left + wide, top + CLEAR.y);
    }
    let top = RIM + index as f32 * row;
    Rect::new(RIM, top, WIDTH - RIM, top + row)
}

/// How full a slider or switch is.
fn full(look: &Look) -> f32 {
    match look {
        Look::Slider(full) => *full,
        Look::Switch(on) => *on as u8 as f32,
        _ => 0.0,
    }
}

fn ink(dark: bool) -> Color {
    if dark { theme::DARK } else { theme::WHITE }
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut flows: Query<&mut Flow>,
    mut nodes: Query<&mut Node>,
    mut poses: Query<&mut Pose>,
    mut paints: Query<&mut Paint>,
    mut texts: Query<&mut Text>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let away = Vec2::new(0.0, -60.0);
    let Some(selected) = app.market.panel else {
        if let Some(mut flow) = memory.parts.take().and_then(|parts| flows.get_mut(parts.root).ok()) {
            flow.leave(0, away);
        }
        return;
    };
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    let lines = app.market.lines();
    let selected = selected.min(lines.len() - 1);
    let target = area(selected, lines[selected], lines.len());
    let wanted = [target.min.y, target.min.x, target.width(), target.height()];
    // An answer from the stores can bring another line, so the panel changes where it stands.
    let old = memory.parts.take_if(|parts| !parts.rows.iter().map(|row| row.line).eq(lines.iter().copied()));
    let changes = old.is_some();
    if let Some(mut flow) = old.and_then(|parts| flows.get_mut(parts.root).ok()) {
        flow.leave(0, Vec2::ZERO);
    }
    let away = if changes { Vec2::ZERO } else { away };
    let Some(parts) = &mut memory.parts else {
        memory.plate = wanted.map(Spring::rest);
        memory.here = Spring::rest(1.0);
        memory.parts = Some(spawn(&mut commands, screen, &lines, &app, away));
        return;
    };
    for (spring, wanted) in memory.plate.iter_mut().zip(wanted) {
        spring.follow(wanted, still.feel(Feel::QUICK), dt);
    }
    memory.here.follow((app.market.part == Part::Panel && !app.menu) as u8 as f32, Feel::QUICK, dt);
    let light = memory.here.at.clamp(0.0, 1.0);
    let [top, left, width, height] = [0, 1, 2, 3].map(|at| memory.plate[at].at);
    if let Ok(mut node) = nodes.get_mut(parts.plate)
        && (node.width != px(width) || node.height != px(height))
    {
        (node.width, node.height) = (px(width), px(height));
    }
    if let Ok(mut pose) = poses.get_mut(parts.plate) {
        let wanted = Pose { at: Vec2::new(left, top), scale: Vec2::splat(light), ..*pose };
        pose.set_if_neq(wanted);
    }

    let currency = app.currency();
    for row in &mut parts.rows {
        let words = crate::words::say(&app.market.say(row.line, currency).1);
        let look = app.market.look(row.line);
        let slider = matches!(look, Look::Slider(_));
        row.at.follow(full(&look), still.feel(Feel::QUICK), dt);
        let full = row.at.at.clamp(0.0, 1.0);
        for copy in &row.copies {
            if let Some(mut text) = copy.value.and_then(|value| texts.get_mut(value).ok())
                && text.0 != words
            {
                text.0.clone_from(&words);
            }
            let ends = ink(copy.dark);
            if let Some(fill) = copy.fill {
                if slider {
                    if let Ok(mut node) = nodes.get_mut(fill)
                        && node.width != px(TRACK.1 * full)
                    {
                        node.width = px(TRACK.1 * full);
                    }
                } else if let Ok(mut paint) = paints.get_mut(fill) {
                    paint.set_if_neq(Paint(ends.with_alpha(0.22 + 0.78 * full)));
                }
            }
            let Some(knob) = copy.knob else { continue };
            let run = if slider { TRACK.1 - KNOB } else { SWITCH.x - SWITCH.y };
            if let Ok(mut pose) = poses.get_mut(knob) {
                pose.set_if_neq(Pose::at(run * full, 0.0));
            }
            if !slider && let Ok(mut paint) = paints.get_mut(knob) {
                paint.set_if_neq(Paint(ends.mix(&ink(!copy.dark), full)));
            }
        }
    }
    let count = app.sale().len();
    let words =
        if app.market_waits() { String::new() } else { format!("{count} game{}", if count == 1 { "" } else { "s" }) };
    if let Ok(mut text) = texts.get_mut(parts.count) {
        text.set_if_neq(Text(crate::words::say(&words)));
    }
}

fn spawn(commands: &mut Commands, screen: Entity, lines: &[Line], app: &App, away: Vec2) -> Parts {
    let rows = lines.len();
    let height = 2.0 * RIM + (rows - BUTTONS) as f32 * high(rows) + FOOT;
    let node =
        Node { border_radius: BorderRadius::all(px(52)), overflow: Overflow::clip(), ..at(LEFT, TOP, WIDTH, height) };
    let root = commands.spawn((parts::panel(node), Flow::arrive(0, away), ZIndex(1), ChildOf(screen))).id();
    let inside = || Node { left: px(0), top: px(0), overflow: Overflow::clip(), ..filling() };
    let light = commands.spawn((inside(), Pickable::IGNORE, ChildOf(root))).id();
    let below: Vec<Copy> =
        lines.iter().enumerate().map(|(at, line)| copy(commands, light, at, *line, rows, app, false)).collect();
    let place = at(PAD, RIM + (rows - BUTTONS) as f32 * high(rows), 200.0, FOOT);
    let foot =
        commands.spawn((Node { align_items: AlignItems::Center, ..place }, Pickable::IGNORE, ChildOf(light))).id();
    let count = commands.spawn((label("", 25.0, 600, theme::MUTED), ChildOf(foot))).id();
    let plate = commands.spawn((plate(at(0.0, 0.0, WIDTH, ROW), 40.0), ChildOf(root))).id();
    let dark = commands.spawn((inside(), Covered(plate), Pickable::IGNORE, ChildOf(root))).id();
    let rows = below.into_iter().enumerate().map(|(at, below)| {
        let line = lines[at];
        let above = copy(commands, dark, at, line, rows, app, true);
        Row { line, copies: [below, above], at: Spring::rest(full(&app.market.look(line))) }
    });
    let rows = rows.collect();
    Parts { root, plate, rows, count }
}

fn copy(commands: &mut Commands, parent: Entity, index: usize, line: Line, rows: usize, app: &App, dark: bool) -> Copy {
    let place = area(index, line, rows);
    let node = Node { align_items: AlignItems::Center, ..at(place.min.x, place.min.y, place.width(), place.height()) };
    let ink = ink(dark);
    let mut copy = Copy { value: None, fill: None, knob: None, dark };
    let one = commands.spawn((node, ChildOf(parent))).id();
    if dark {
        commands.entity(one).insert(Pickable::IGNORE);
    } else {
        commands.entity(one).insert((Click(Action::Market(market::Press::Line(index))), Press::default()));
    }
    let (name, value) = app.market.say(line, app.currency());
    let side = PAD - RIM;
    if matches!(line, Line::Surprise | Line::Clear) {
        let node = Node {
            border_radius: BorderRadius::MAX,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..at(place.min.x, place.min.y, place.width(), CLEAR.y)
        };
        let edge = Outline { width: px(2), offset: px(-2), color: Color::NONE };
        commands.entity(one).insert((node, edge, parts::Line(if dark { Color::NONE } else { theme::OUTLINE })));
        commands.entity(one).with_child(label(name, 23.0, 600, ink));
        return copy;
    }
    let node = |left: f32, width: f32, height: f32| at(left, (place.height() - height) / 2.0, width, height);
    let words = Node { align_items: AlignItems::Center, ..node(side, 260.0, place.height()) };
    commands.spawn((words, Pickable::IGNORE, ChildOf(one))).with_child(label(name, 27.0, 600, ink));
    let look = app.market.look(line);
    if let Look::Switch(_) = look {
        let back = parts::pill(node(place.width() - side - SWITCH.x, SWITCH.x, SWITCH.y), ink);
        let back = commands.spawn((back, Pickable::IGNORE, ChildOf(one))).id();
        let size = SWITCH.y - 12.0;
        let knob = (parts::pill(at(6.0, 6.0, size, size), ink), Pickable::IGNORE, ChildOf(back));
        (copy.fill, copy.knob) = (Some(back), Some(commands.spawn(knob).id()));
        return copy;
    }
    let slider = matches!(look, Look::Slider(_));
    let right = Node {
        justify_content: JustifyContent::FlexEnd,
        align_items: AlignItems::Center,
        ..node(place.width() - side - 280.0, 280.0, place.height())
    };
    let right = commands.spawn((right, Pickable::IGNORE, ChildOf(one))).id();
    let color = if slider || dark { ink } else { theme::MUTED };
    copy.value = Some(commands.spawn((label(value, 27.0, 600, color), ChildOf(right))).id());
    if !slider {
        return copy;
    }
    let (left, long, thick) = TRACK;
    let left = left - RIM;
    commands.spawn((parts::pill(node(left, long, thick), ink.with_alpha(0.2)), Pickable::IGNORE, ChildOf(one)));
    copy.fill = Some(commands.spawn((parts::pill(node(left, 0.0, thick), ink), Pickable::IGNORE, ChildOf(one))).id());
    copy.knob = Some(commands.spawn((parts::pill(node(left, KNOB, KNOB), ink), Pickable::IGNORE, ChildOf(one))).id());
    if !dark {
        // A click left or right of the middle takes one step that way.
        let half = long / 2.0 + 20.0;
        for (at, way) in [(0.0, -1), (1.0, 1)] {
            let hit = node(left - 20.0 + at * half, half, place.height());
            commands.spawn((hit, Click(Action::Market(market::Press::Step(index, way))), ChildOf(one)));
        }
    }
    copy
}
