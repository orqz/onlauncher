//! The main button, which changes its words and width but never goes away, and the one next to it.
use super::{BOTTOM, EDGE, Screen, put, words};
use crate::{
    input::Click,
    motion::{Feel, Spring, Still, snap},
    parts::{Fade, Flow, Icon, Line, Paint, Pose, Press, at, filling, icon, label, light_up, pill, second_button},
    state::{Action, App},
    theme,
};
use bevy::prelude::*;

const HEIGHT: f32 = 86.0;
/// Left edge of the dark circle.
const CIRCLE: f32 = 32.0;
/// Left of the words, and right of them.
const BEFORE: f32 = CIRCLE + 44.0 + 18.0;
const AFTER: f32 = 44.0;
/// Seconds the button says that something was added.
const JOINED: f32 = 1.7;
/// The ring around the button in focus.
const GAP: f32 = 5.0;
const RING: f32 = 3.0;
/// Width the stretching parts are laid out with. They get their real width by scaling, which costs no new layout.
const BASE: f32 = 300.0;

/// A pill of any width: two round ends that keep their shape, and what is stretched between them.
struct Pill {
    right: Entity,
    middles: Vec<Entity>,
}

impl Pill {
    fn set(&self, width: f32, commands: &mut Commands, poses: &mut Query<&mut Pose>) {
        let inner = width - HEIGHT;
        put(commands, poses, self.right, Vec2::new(inner, 0.0), Vec2::ONE, 0.0);
        for part in &self.middles {
            put(commands, poses, *part, Vec2::new((inner - BASE) / 2.0, 0.0), Vec2::new(inner / BASE, 1.0), 0.0);
        }
    }
}

struct Parts {
    root: Entity,
    main: Entity,
    ring: Entity,
    pills: [Pill; 2],
    /// Moves along with the end of the main button.
    beside: Entity,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    /// What the main button says, its words, and whether anything can be done with it.
    main: Option<(String, Icon)>,
    label: Option<(Entity, Entity)>,
    second: Option<(String, Entity, Entity)>,
    width: Option<Spring>,
    here: Spring,
    strong: Spring,
    focus: [Spring; 2],
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<super::Layout>,
    screens: Query<(Entity, &Screen)>,
    children: Query<&Children>,
    sizes: Query<&ComputedNode>,
    mut app: ResMut<App>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut paints: Query<&mut Paint>,
    mut flows: Query<&mut Flow>,
    mut presses: Query<&mut Press>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    let Some(parts) = &memory.parts else {
        memory.parts = Some(spawn(&mut commands, screen));
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let choices = app.choices();
    let joined = app
        .browse
        .joined
        .as_ref()
        .is_some_and(|joined| joined.at.elapsed().as_secs_f32() < JOINED && app.subject() == Some(&*joined.path));

    // While the list runs the words stay, or they would only flicker.
    let main = choices.first().map(|choice| match joined {
        true => ("Added".into(), Icon::Check),
        false => words::button(*choice),
    });
    if let Some((name, picture)) = main.clone()
        && memory.main != main
        && (app.settle > 0.07 || memory.main.is_none())
    {
        if let Some((_, old)) = memory.label
            && let Ok(mut flow) = flows.get_mut(old)
        {
            flow.leave(0, Vec2::new(0.0, -26.0));
        }
        let face = (filling(), Flow::arrive(1, Vec2::new(0.0, 26.0)), Pickable::IGNORE, ChildOf(parts.main));
        let face = commands.spawn(face).id();
        let circle = Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..at(CIRCLE, 21.0, 44.0, 44.0)
        };
        commands.spawn((circle, Pickable::IGNORE, ChildOf(face))).with_child(icon(picture, 28.0, theme::WHITE));
        let line = Node { align_items: AlignItems::Center, ..at(BEFORE, 0.0, 900.0, HEIGHT) };
        let line = commands.spawn((line, Pickable::IGNORE, ChildOf(face))).id();
        let words = commands.spawn((label(name, 30.0, 800, theme::DARK), ChildOf(line))).id();
        memory.label = Some((words, face));
        memory.main = main;
    }
    let measured = memory.label.and_then(|(words, _)| sizes.get(words).ok()).map(|node| node.size.x / layout.unit);
    if let Some(words) = measured.filter(|width| *width > 0.0) {
        let goal = BEFORE + words + AFTER;
        memory.width.get_or_insert(Spring::rest(goal)).follow(goal, still.feel(Feel::QUICK), dt);
    }
    let width = snap(memory.width.map_or(BASE, |width| width.at), layout.unit);
    for pill in &parts.pills {
        pill.set(width, &mut commands, &mut poses);
    }

    let second = choices.get(1).map(|choice| words::button(*choice));
    if second.as_ref().map(|(words, _)| words) != memory.second.as_ref().map(|(words, ..)| words) && app.settle > 0.07 {
        if let Some((_, old, _)) = memory.second.take()
            && let Ok(mut flow) = flows.get_mut(old)
        {
            flow.leave(0, Vec2::new(0.0, -26.0));
        }
        memory.second = second.map(|(name, picture)| {
            let button = (second_button(&name, picture), Click(Action::Side(1)));
            // Out of the flow, so that the old and the new one do not push each other.
            let place = Node { height: px(66), align_items: AlignItems::Center, ..at(0.0, 10.0, 0.0, 66.0) };
            let place = commands
                .spawn((place, Flow::arrive(2, Vec2::new(0.0, 26.0)), Pickable::IGNORE, ChildOf(parts.beside)))
                .id();
            (name, place, commands.spawn((button, ChildOf(place))).id())
        });
    }

    let focus = app.browse.button.filter(|_| !app.menu).map(|at| at.min(choices.len().saturating_sub(1)));
    memory.focus[0].follow((focus == Some(0)) as u8 as f32, Feel::POP, dt);
    memory.focus[1].follow((focus == Some(1)) as u8 as f32, Feel::QUICK, dt);
    memory.here.follow(!choices.is_empty() as u8 as f32, Feel::NORMAL, dt);
    // It gives way when there is nothing it could do.
    memory.strong.follow(if words::useless(&app) && !joined { 0.42 } else { 1.0 }, Feel::NORMAL, dt);
    for (part, seen) in [(parts.root, memory.here.at), (parts.main, memory.strong.at), (parts.ring, memory.focus[0].at)]
    {
        if let Ok(mut fade) = fades.get_mut(part) {
            fade.set_if_neq(Fade(seen));
        }
    }
    // Grows from its middle, which moves with its width.
    let scale = 1.0 + 0.04 * memory.focus[0].at;
    let press = poses.get(parts.main).map_or(1.0, |pose| pose.press);
    let middle = (width - HEIGHT) / 2.0;
    put(&mut commands, &mut poses, parts.main, Vec2::new(middle * (1.0 - scale * press), 0.0), Vec2::splat(scale), 0.0);
    put(&mut commands, &mut poses, parts.beside, Vec2::new(width + 14.0, 0.0), Vec2::ONE, 0.0);
    if let Some((_, _, second)) = memory.second {
        light_up(second, memory.focus[1].at.clamp(0.0, 1.0), &mut paints, &children);
    }

    if let Some(Some(button)) = app.browse.tap {
        app.bypass_change_detection().browse.tap = None;
        let pressed = if button == 0 { Some(parts.main) } else { memory.second.as_ref().map(|(_, _, second)| *second) };
        if let Some(mut press) = pressed.and_then(|part| presses.get_mut(part).ok()) {
            press.tap();
        }
    }
}

fn spawn(commands: &mut Commands, screen: Entity) -> Parts {
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(EDGE),
        bottom: px(BOTTOM),
        height: px(HEIGHT),
        ..default()
    };
    let root = commands.spawn((node, Fade(0.0), Pickable::IGNORE, ChildOf(screen))).id();
    let main = (at(0.0, 0.0, HEIGHT, HEIGHT), Press::default(), Fade(1.0), Click(Action::Side(0)), Pickable::IGNORE);
    let main = commands.spawn((main, ChildOf(root))).id();

    let ring = commands.spawn((filling(), Fade(0.0), Pickable::IGNORE, ChildOf(main))).id();
    let outer = HEIGHT + 2.0 * (GAP + RING);
    let mut end = |left: f32, shift: f32| {
        let half = Node { overflow: Overflow::clip(), ..at(left, -GAP - RING, outer / 2.0, outer) };
        let circle = Node { border: px(RING).all(), border_radius: BorderRadius::MAX, ..at(shift, 0.0, outer, outer) };
        let half = commands.spawn((half, Pose::default(), Pickable::IGNORE, ChildOf(ring))).id();
        commands.spawn((circle, BorderColor::all(Color::NONE), Line(theme::WHITE), Pickable::IGNORE, ChildOf(half)));
        half
    };
    end(-GAP - RING, 0.0);
    let right = end(HEIGHT / 2.0, -outer / 2.0);
    let edges = [-GAP - RING, HEIGHT + GAP].map(|top| {
        let edge = (at(HEIGHT / 2.0, top, BASE, RING), BackgroundColor(Color::NONE), Paint(theme::WHITE));
        commands.spawn((edge, Pose::default(), Pickable::IGNORE, ChildOf(ring))).id()
    });
    let ring_pill = Pill { right, middles: edges.to_vec() };

    // These take the pointer, and pass it on to the button around them.
    commands.spawn((pill(at(0.0, 0.0, HEIGHT, HEIGHT), theme::WHITE), ChildOf(main)));
    let right = commands.spawn((pill(at(0.0, 0.0, HEIGHT, HEIGHT), theme::WHITE), ChildOf(main))).id();
    let middle =
        (at(HEIGHT / 2.0, 0.0, BASE, HEIGHT), BackgroundColor(Color::NONE), Paint(theme::WHITE), Pose::default());
    let middle = commands.spawn((middle, ChildOf(main))).id();
    commands.spawn((pill(at(CIRCLE, 21.0, 44.0, 44.0), theme::DARK), Pickable::IGNORE, ChildOf(main)));
    let beside = commands.spawn((at(0.0, 0.0, 0.0, HEIGHT), Pose::default(), Pickable::IGNORE, ChildOf(root))).id();
    Parts { root, main, ring, pills: [Pill { right, middles: vec![middle] }, ring_pill], beside }
}
