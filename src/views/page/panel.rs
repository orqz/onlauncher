//! At the right: what is missing before the game can start, or friends who are in it now.
use super::{
    Motion, Nodes,
    front::Recedes,
    place::{GAP, RIGHT},
};
use crate::words::{name, say};
use crate::{
    friends::{Friend, Friends},
    motion::Still,
    parts::{self, Fade, Flow, Icon, Paint, Pose, avatar, icon, label, pill},
    state::App,
    theme::{self, text},
    views::{home::words::wrapped, parts::Cut},
};
use bevy::{ecs::hierarchy::ChildSpawnerCommands, prelude::*, text::LineHeight};
use onlauncher_core::Requirement;

const WIDTH: f32 = 356.0;
/// Room for the title and the count, and the space between them.
const HEADING: f32 = WIDTH - 2.0 * (24.0 + 4.0);
const BETWEEN: f32 = 14.0;
/// Friends that fit.
const MOST: usize = 5;
const READY: Color = Color::srgb(0.373, 0.843, 0.529);
const MISSING: Color = Color::srgb(0.965, 0.529, 0.455);
const UNSURE: Color = Color::srgb(0.22, 0.22, 0.26);

#[derive(Clone, PartialEq, Debug)]
enum Look {
    Needs(Vec<Requirement>),
    Friends(Vec<Friend>),
}

#[derive(Default)]
pub struct Memory {
    side: Option<Entity>,
    panel: Option<(Look, Entity)>,
    nudged: u32,
    /// Seconds since the last nudge.
    since: f32,
}

/// A line of the panel, and whether it is what is missing.
#[derive(Component)]
pub struct Line(bool);

/// The room below the panel, which keeps it off the screenshots.
#[derive(Component)]
pub struct Below;

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    friends: Res<Friends>,
    still: Res<Still>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    mut flows: Query<&mut Flow>,
    mut below: Query<&mut Node, With<Below>>,
    mut lines: Query<(&Line, &mut Pose, &mut Fade)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let side = *memory.side.get_or_insert_with(|| {
        commands.spawn((parts::filling(), Recedes, Pickable::IGNORE, ChildOf(nodes.window))).id()
    });
    let look = look(&app, &friends).filter(|_| motion.open);
    if memory.panel.as_ref().map(|(look, _)| look) != look.as_ref() {
        let away = Vec2::new(WIDTH + RIGHT + 20.0, 0.0);
        // Another line in the same panel is not worth a journey.
        let mut from = away;
        if let Some((_, old)) = memory.panel.take()
            && let Ok(mut flow) = flows.get_mut(old)
        {
            flow.leave(0, if look.is_some() { Vec2::ZERO } else { away });
            if look.is_some() {
                from = Vec2::ZERO;
            }
        }
        if let Some(look) = look {
            let panel = spawn(&mut commands, side, &look, from);
            memory.panel = Some((look, panel));
        }
    }

    let shots = app.game().and_then(|game| app.detail(game)).is_some_and(|details| !details.screenshots.is_empty());
    let free = if shots { motion.room.0.y - motion.room.shots(motion.buttons).1.y + GAP } else { 0.0 };
    for mut node in &mut below {
        if node.min_height != px(free) {
            node.min_height = px(free);
        }
    }

    memory.since += time.delta_secs().min(0.05);
    if memory.nudged != app.page.nudge {
        memory.nudged = app.page.nudge;
        memory.since = 0.0;
    }
    // One shake that dies away, while the lines that are fine step back.
    let left = (-memory.since * 7.0).exp();
    let going = app.page.nudge > 0 && left > 0.002;
    let shake = if still.0 || !going { 0.0 } else { 15.0 * left * (memory.since * 34.0).sin() };
    let others = if going { 1.0 - 0.7 * (memory.since * 12.0).min(1.0) * (-memory.since * 2.6).exp() } else { 1.0 };
    for (line, mut pose, mut fade) in &mut lines {
        let (at, seen) = if line.0 { (Vec2::new(shake, 0.0), 1.0) } else { (Vec2::ZERO, others) };
        if pose.at != at {
            pose.at = at;
        }
        fade.set_if_neq(Fade(seen));
    }
}

/// Friends are shown once nothing stands in the way of playing.
fn look(app: &App, friends: &Friends) -> Option<Look> {
    let game = app.game()?;
    let needs = app.needs(game);
    if needs.iter().any(|need| need.ready != Some(true)) {
        return Some(Look::Needs(needs.to_vec()));
    }
    let here = friends.online().filter(|friend| {
        friend.playing.as_ref().is_some_and(|playing| playing.title.eq_ignore_ascii_case(game.original_title()))
    });
    let here: Vec<_> = here.cloned().collect();
    (!here.is_empty()).then_some(Look::Friends(here))
}

fn spawn(commands: &mut Commands, side: Entity, look: &Look, from: Vec2) -> Entity {
    let holder = Node {
        position_type: PositionType::Absolute,
        right: px(RIGHT),
        width: px(WIDTH),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        ..default()
    };
    // The panel is in the middle, unless it would cover the screenshots there.
    let space = Node { flex_grow: 1.0, flex_shrink: 0.0, flex_basis: px(0), ..default() };
    let panel = Node {
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        padding: UiRect { left: px(24), right: px(24), top: px(26), bottom: px(24) },
        border_radius: BorderRadius::all(px(40)),
        ..default()
    };
    let (title, count) = match look {
        Look::Needs(needs) => {
            let missing = needs.iter().filter(|need| need.ready == Some(false)).count();
            let unsure = needs.iter().filter(|need| need.ready.is_none()).count();
            ("To play this", if missing > 0 { format!("{missing} missing") } else { format!("{unsure} to check") })
        }
        Look::Friends(friends) => ("Friends", format!("{} playing", friends.len())),
    };
    let head = Node {
        column_gap: px(BETWEEN),
        align_items: AlignItems::Baseline,
        padding: px(4).horizontal(),
        margin: px(10).bottom(),
        ..default()
    };
    let holder = commands.spawn((holder, Flow::arrive(4, from), Pickable::IGNORE, ChildOf(side))).id();
    commands.spawn((space.clone(), Pickable::IGNORE, ChildOf(holder)));
    commands.spawn((parts::panel(panel), ChildOf(holder))).with_children(|panel| {
        panel.spawn((head, Pickable::IGNORE)).with_children(|head| {
            // The estimate leans wide. Should a language still need more, the title is cut and the count stays whole.
            let size = heading(&say(title), &say(&count));
            let room = Node { flex_grow: 1.0, flex_basis: px(0), overflow: Overflow::clip(), ..default() };
            head.spawn((room, Pickable::IGNORE)).with_child((label(title, size, 700, theme::WHITE), Cut::new(title)));
            head.spawn((Node { flex_shrink: 0.0, ..default() }, Pickable::IGNORE)).with_child(label(
                count,
                size,
                600,
                theme::MUTED,
            ));
        });
        match look {
            Look::Needs(needs) => needs.iter().for_each(|need| requirement(panel, need)),
            Look::Friends(friends) => friends.iter().take(MOST).for_each(|friend| person(panel, friend)),
        }
    });
    commands.spawn((space, Below, Pickable::IGNORE, ChildOf(holder)));
    holder
}

/// The size at which the title and the count stand next to each other, both in the language of the user.
fn heading(title: &str, count: &str) -> f32 {
    let wide = |size: f32| {
        [title, count].iter().filter_map(|said| wrapped(said, size, f32::MAX)).map(|(wide, _)| wide).sum::<f32>()
    };
    [23.0, 21.0].into_iter().find(|size| wide(*size) + BETWEEN <= HEADING).unwrap_or(19.0)
}

fn line(height: f32) -> Node {
    Node { min_height: px(height), column_gap: px(16), align_items: AlignItems::Center, ..default() }
}

fn words() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: px(0),
        overflow: Overflow::clip(),
        ..default()
    }
}

fn requirement(panel: &mut ChildSpawnerCommands, need: &Requirement) {
    let (color, picture, ink) = match need.ready {
        Some(true) => (READY, Icon::Check, theme::DARK),
        Some(false) => (MISSING, Icon::Alert, theme::DARK),
        None => (UNSURE, Icon::Alert, theme::WHITE),
    };
    let circle = Node {
        width: px(58),
        height: px(58),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let ready = need.ready == Some(true);
    let hint = if ready { "Ready" } else { &need.hint };
    let node = Node { padding: px(8).vertical(), ..line(86.0) };
    panel.spawn((node, Line(!ready), Pose::default(), Fade(1.0), Pickable::IGNORE)).with_children(|line| {
        line.spawn((pill(circle, color), Pickable::IGNORE)).with_child(icon(picture, 32.0, ink));
        line.spawn((words(), Pickable::IGNORE)).with_children(|words| {
            let paragraph = |value: String, size, weight, color, height| {
                (text(value, size, weight, Color::NONE), LineHeight::RelativeToFont(height), Paint(color))
            };
            words.spawn(paragraph(need.name.clone(), 23.0, 600, theme::WHITE, 1.2));
            words.spawn(paragraph(hint.to_owned(), 19.0, 500, theme::MUTED, 1.35));
        });
    });
}

fn person(panel: &mut ChildSpawnerCommands, friend: &Friend) {
    panel.spawn((line(82.0), Pickable::IGNORE)).with_children(|line| {
        line.spawn(avatar(&friend.name, friend.avatar.clone(), theme::face(&friend.name), Some(theme::ONLINE)));
        line.spawn((words(), Pickable::IGNORE)).with_children(|words| {
            words.spawn((label(name(&friend.name), 23.0, 600, theme::WHITE), Cut::new(name(&friend.name))));
            words.spawn(label("Playing now", 19.0, 500, theme::MUTED));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_languages_get_a_smaller_heading() {
        assert_eq!(heading("To play this", "3 to check"), 23.0);
        assert_eq!(heading("Om dit te spelen", "3 te controleren"), 19.0);
        assert!(heading("Um das zu spielen", "3 zu prüfen") < 23.0);
    }
}
