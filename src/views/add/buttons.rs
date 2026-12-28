//! The main button, which changes its label and width but always stays, and the one next to it.
use super::{BOTTOM, EDGE, Screen, words};
use crate::{
    input::Click,
    motion::{Feel, Spring, snap},
    parts::{Fade, Flow, Icon, Line, Paint, Pose, Press, at, centered, filling, icon, label, pill, second_button},
    state::{Action, App},
    theme,
    views::kit::Kit,
};
use bevy::prelude::*;

const HEIGHT: f32 = 86.0;
/// Left edge of the dark circle.
const CIRCLE: f32 = 32.0;
/// Left of the label, and right of it.
const BEFORE: f32 = CIRCLE + 44.0 + 18.0;
const AFTER: f32 = 44.0;
/// Seconds the button shows that something was added.
const JOINED: f32 = 1.7;
/// The gap to the ring around the button in focus.
const GAP: f32 = 5.0;
const RING: f32 = 3.0;
/// Layout width of the stretched parts. They get their real width by scaling, which costs no new layout.
const BASE: f32 = 300.0;

/// A pill of any width: two round ends that keep their shape, and a stretched middle.
struct Pill {
    right: Entity,
    middles: Vec<Entity>,
}

impl Pill {
    fn set(&self, width: f32, kit: &mut Kit) {
        let inner = width - HEIGHT;
        kit.put(self.right, Vec2::new(inner, 0.0), Vec2::ONE);
        for part in &self.middles {
            kit.put(*part, Vec2::new((inner - BASE) / 2.0, 0.0), Vec2::new(inner / BASE, 1.0));
        }
    }
}

struct Parts {
    root: Entity,
    main: Entity,
    ring: Entity,
    pills: [Pill; 2],
    /// Moves with the end of the main button.
    beside: Entity,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    /// The label and icon of the main button, and whether it can be used.
    main: Option<(String, Icon)>,
    label: Option<(Entity, Entity)>,
    second: Option<(String, Entity, Entity)>,
    width: Option<Spring>,
    here: Spring,
    strong: Spring,
    focus: [Spring; 2],
}

pub fn update(
    layout: Res<super::Layout>,
    screens: Query<(Entity, &Screen)>,
    sizes: Query<&ComputedNode>,
    mut app: ResMut<App>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    let Some(parts) = &memory.parts else {
        memory.parts = Some(spawn(&mut kit.commands, screen));
        return;
    };
    let dt = kit.dt();
    let choices = app.choices();
    let joined = app
        .browse
        .joined
        .as_ref()
        .is_some_and(|joined| joined.at.elapsed().as_secs_f32() < JOINED && app.subject() == Some(&*joined.path));

    // While the list is scrolled fast the label stays, or it would only flicker.
    let main = choices.first().map(|choice| match joined {
        true => ("Added".into(), Icon::Check),
        false => words::button(*choice),
    });
    if let Some((name, picture)) = main.clone()
        && memory.main != main
        && (app.settled() || memory.main.is_none())
    {
        if let Some((_, old)) = memory.label {
            kit.leave(old, 0, Vec2::new(0.0, -26.0));
        }
        let face = (filling(), Flow::arrive(1, Vec2::new(0.0, 26.0)), Pickable::IGNORE, ChildOf(parts.main));
        let face = kit.commands.spawn(face).id();
        let circle = centered(at(CIRCLE, 21.0, 44.0, 44.0));
        kit.commands.spawn((circle, Pickable::IGNORE, ChildOf(face))).with_child(icon(picture, 28.0, theme::WHITE));
        let line = Node { align_items: AlignItems::Center, ..at(BEFORE, 0.0, 900.0, HEIGHT) };
        let line = kit.commands.spawn((line, Pickable::IGNORE, ChildOf(face))).id();
        let words = kit.commands.spawn((label(name, 30.0, 800, theme::DARK), ChildOf(line))).id();
        memory.label = Some((words, face));
        memory.main = main;
    }
    let measured = memory.label.and_then(|(words, _)| sizes.get(words).ok()).map(|node| node.size.x / layout.unit);
    if let Some(words) = measured.filter(|width| *width > 0.0) {
        let goal = BEFORE + words + AFTER;
        memory.width.get_or_insert(Spring::rest(goal)).follow(goal, kit.still.feel(Feel::QUICK), dt);
    }
    let width = snap(memory.width.map_or(BASE, |width| width.at), layout.unit);
    for pill in &parts.pills {
        pill.set(width, &mut kit);
    }

    let second = choices.get(1).map(|choice| words::button(*choice));
    if second.as_ref().map(|(words, _)| words) != memory.second.as_ref().map(|(words, ..)| words) && app.settled() {
        if let Some((_, old, _)) = memory.second.take() {
            kit.leave(old, 0, Vec2::new(0.0, -26.0));
        }
        memory.second = second.map(|(name, picture)| {
            let button = (second_button(&name, picture), Click(Action::Side(1)));
            // Absolute, so that the old and the new one do not push each other.
            let place = Node { height: px(66), align_items: AlignItems::Center, ..at(0.0, 10.0, 0.0, 66.0) };
            let place = kit
                .commands
                .spawn((place, Flow::arrive(2, Vec2::new(0.0, 26.0)), Pickable::IGNORE, ChildOf(parts.beside)))
                .id();
            (name, place, kit.commands.spawn((button, ChildOf(place))).id())
        });
    }

    let focus = app.browse.button.filter(|_| !app.menu).map(|at| at.min(choices.len().saturating_sub(1)));
    memory.focus[0].follow((focus == Some(0)) as u8 as f32, Feel::POP, dt);
    memory.focus[1].follow((focus == Some(1)) as u8 as f32, Feel::QUICK, dt);
    memory.here.follow(!choices.is_empty() as u8 as f32, Feel::NORMAL, dt);
    // Faint when it has no action.
    memory.strong.follow(if words::useless(&app) && !joined { 0.42 } else { 1.0 }, Feel::NORMAL, dt);
    for (part, seen) in [(parts.root, memory.here.at), (parts.main, memory.strong.at), (parts.ring, memory.focus[0].at)]
    {
        kit.fade(part, seen);
    }
    // Grows from its centre, which moves with its width.
    let scale = 1.0 + 0.04 * memory.focus[0].at;
    let press = kit.press(parts.main);
    let middle = (width - HEIGHT) / 2.0;
    kit.put(parts.main, Vec2::new(middle * (1.0 - scale * press), 0.0), Vec2::splat(scale));
    kit.put(parts.beside, Vec2::new(width + 14.0, 0.0), Vec2::ONE);
    if let Some((_, _, second)) = memory.second {
        kit.light_up(second, memory.focus[1].at.clamp(0.0, 1.0));
    }

    if let Some(Some(button)) = app.browse.tap {
        app.bypass_change_detection().browse.tap = None;
        let pressed = if button == 0 { Some(parts.main) } else { memory.second.as_ref().map(|(_, _, second)| *second) };
        if let Some(part) = pressed {
            kit.tap(part);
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

    // These catch the pointer, and pass it on to the button around them.
    commands.spawn((pill(at(0.0, 0.0, HEIGHT, HEIGHT), theme::WHITE), ChildOf(main)));
    let right = commands.spawn((pill(at(0.0, 0.0, HEIGHT, HEIGHT), theme::WHITE), ChildOf(main))).id();
    let middle =
        (at(HEIGHT / 2.0, 0.0, BASE, HEIGHT), BackgroundColor(Color::NONE), Paint(theme::WHITE), Pose::default());
    let middle = commands.spawn((middle, ChildOf(main))).id();
    commands.spawn((pill(at(CIRCLE, 21.0, 44.0, 44.0), theme::DARK), Pickable::IGNORE, ChildOf(main)));
    let beside = commands.spawn((at(0.0, 0.0, 0.0, HEIGHT), Pose::default(), Pickable::IGNORE, ChildOf(root))).id();
    Parts { root, main, ring, pills: [Pill { right, middles: vec![middle] }, ring_pill], beside }
}
