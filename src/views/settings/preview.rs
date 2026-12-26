//! The overlay as it will look, on a picture of a game.
use super::place::Layout;
use crate::{
    motion::{Feel, Spring, Still},
    parts::{Fade, Fit, Flow, Paint, Pose, at, dark_pill, filling, label, picture},
    settings::{Section, on_the_right},
    state::App,
    theme,
};
use bevy::prelude::*;
use onlauncher_core::{Corner, Overlay};
use std::path::PathBuf;

/// Width over height of the picture.
const SHAPE: f32 = 810.0 / 456.0;
const LABEL: Color = Color::srgb(0.894, 0.894, 0.894);

struct Parts {
    layout: Layout,
    root: Entity,
    block: Entity,
    shown: Option<Overlay>,
    /// Frames until the numbers are built. The rows of the panel are built in the first ones.
    wait: u8,
    /// How long the text size has been what it is now.
    settled: f32,
    size: u32,
    place: Option<[Spring; 2]>,
    seen: Spring,
}

#[derive(Default)]
pub struct Memory(Option<Parts>);

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    layout: Option<Res<super::Measured>>,
    screens: Query<(Entity, &super::Screen)>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    nodes: Query<&ComputedNode>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let Some(layout) = layout.map(|layout| layout.0) else { return };
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == super::Screen::Settings) else { return };
    let dt = time.delta_secs().min(0.05);
    let wanted = layout.preview.filter(|_| app.settings.section == Section::Overlay && app.settings.field.is_none());
    if memory.0.as_ref().is_some_and(|parts| wanted.is_none() || parts.layout != layout)
        && let Some(parts) = memory.0.take()
    {
        match flows.get_mut(parts.root) {
            Ok(mut flow) if parts.layout == layout => flow.leave(0, Vec2::new(60.0, 0.0)),
            _ => commands.entity(parts.root).despawn(),
        }
    }
    let Some((left, width)) = wanted else { return };
    let height = (width / SHAPE).round();
    let parts = memory.0.get_or_insert_with(|| {
        let node = Node {
            border_radius: BorderRadius::all(px(44)),
            overflow: Overflow::clip(),
            ..at(left, (layout.screen.y - height) / 2.0, width, height)
        };
        let root = commands
            .spawn((
                at(0.0, 0.0, layout.screen.x, layout.screen.y),
                Flow::arrive(3, Vec2::new(90.0, 0.0)),
                Pickable::IGNORE,
                ChildOf(screen),
            ))
            .id();
        let round = Node { border_radius: BorderRadius::all(px(44)), ..filling() };
        let card = commands
            .spawn((node, BackgroundColor(Color::NONE), Paint(theme::DARK), Pickable::IGNORE, ChildOf(root)))
            .with_child(picture(scene(&app), 1100, Fit::Cover(SHAPE), round))
            .id();
        // More room than the picture has, as the numbers would be measured too small otherwise.
        let room = Node { align_items: AlignItems::FlexStart, ..at(0.0, 0.0, 8000.0, 4000.0) };
        let room = commands.spawn((room, Pickable::IGNORE, ChildOf(card))).id();
        let block = commands
            .spawn((
                Node { flex_shrink: 0.0, ..default() },
                Pose::default(),
                Fade(0.0),
                Pickable::IGNORE,
                ChildOf(room),
            ))
            .id();
        let below = Node {
            height: px(52),
            padding: px(24).horizontal(),
            align_items: AlignItems::Center,
            position_type: PositionType::Absolute,
            left: px(left),
            top: px((layout.screen.y + height) / 2.0 + 18.0),
            ..default()
        };
        let words = if width > 600.0 {
            "Games show it from their next start. Never in games with anti-cheat."
        } else {
            "From the next start. Never with anti-cheat."
        };
        commands.spawn((dark_pill(below), Pickable::IGNORE, ChildOf(root))).with_child(label(
            words,
            20.0,
            500,
            theme::MUTED,
        ));
        Parts { layout, root, block, shown: None, wait: 8, settled: 0.0, size: 0, place: None, seen: Spring::rest(0.0) }
    });

    let look = &app.config.overlay;
    let on = look.on && app.settings.no_overlay.is_none();
    parts.wait = parts.wait.saturating_sub(1);
    // They are many texts, so they are only made when they can be seen.
    let new = parts.shown.as_ref() != Some(look);
    let only_size = parts.shown.as_ref().is_some_and(|shown| Overlay { size: look.size, ..shown.clone() } == *look);
    parts.settled = if std::mem::replace(&mut parts.size, look.size) == look.size { parts.settled + dt } else { 0.0 };
    let grown = parts.shown.as_ref().map_or(1.0, |shown| text_size(look) / text_size(shown));
    let mut fresh = false;
    // While the size is changing, the numbers that are there get larger or smaller. Sharp ones follow after that.
    if on && parts.wait == 0 && new && (!only_size || parts.settled > 0.15) {
        parts.shown = Some(look.clone());
        commands.entity(parts.block).despawn_related::<Children>().with_children(|block| numbers(block, look));
        fresh = only_size;
    }
    parts.seen.follow(if on && parts.shown.is_some() { 1.0 } else { 0.0 }, Feel::QUICK, dt);
    let Ok(full) = nodes.get(parts.block).map(|node| node.size * node.inverse_scale_factor) else { return };
    // New numbers are measured after this.
    let (full, grown) = if fresh { (full * grown, 1.0) } else { (full, grown) };
    if full.x < 1.0 {
        return;
    }
    // On a real screen every number fits into one line. The picture is narrower, so a long line gets smaller.
    let small = ((width - 52.0) / full.x).min((height - 40.0) / full.y).min(grown);
    let size = full * small;
    let (across, down) = (on_the_right(look.corner), matches!(look.corner, Corner::BottomLeft | Corner::BottomRight));
    let goal = [if across { width - size.x - 26.0 } else { 26.0 }, if down { height - size.y - 20.0 } else { 20.0 }];
    let place = parts.place.get_or_insert(goal.map(Spring::rest));
    for (spring, goal) in place.iter_mut().zip(goal) {
        spring.follow(goal, still.feel(Feel::NORMAL), dt);
    }
    // It shrinks towards its middle.
    let at = Vec2::new(place[0].at, place[1].at) - (full - size) / 2.0;
    if let Ok(mut pose) = poses.get_mut(parts.block) {
        pose.set_if_neq(Pose { at, scale: Vec2::splat(small), ..default() });
    }
    if let Ok(mut fade) = fades.get_mut(parts.block) {
        fade.set_if_neq(Fade(parts.seen.at));
    }
}

/// A game with a large picture. The selected one fills the window already.
fn scene(app: &App) -> Option<PathBuf> {
    let selected = app.game().map(|game| &game.id);
    let others = app.shown.iter().map(|&at| &app.games[at]).filter(|game| Some(&game.id) != selected);
    others.chain(app.game()).find_map(|game| app.hero(game))
}

/// The same numbers in the same order as in a game: what it is called, and what it says.
fn chosen(look: &Overlay) -> Vec<(&'static str, &'static str, &'static str)> {
    let all = [
        (look.fps, ("FPS", "144", "")),
        (look.fps && look.frame_time, ("Frame time", "6.9 ms", "")),
        (look.low, ("1% low", "118", "")),
        (look.cpu, ("CPU", "34%", "52°")),
        (look.gpu, ("GPU", "61%", "58°")),
        (look.ram, ("RAM", "11.4 GB", "")),
        (look.video_memory, ("VRAM", "5.2 GB", "")),
        (look.session, ("Session", "1:12", "")),
        (look.clock, ("Time", "21:40", "")),
    ];
    all.into_iter().filter(|(shown, _)| *shown).map(|(_, words)| words).collect()
}

/// The picture is smaller than a screen, so the text is too.
fn text_size(look: &Overlay) -> f32 {
    look.size.clamp(10, 96) as f32 * 19.0 / 24.0
}

fn numbers(block: &mut ChildSpawnerCommands, look: &Overlay) {
    let size = text_size(look);
    let gap = |part: f32| px((size * part).round());
    if look.detailed || on_the_right(look.corner) {
        let node = Node { column_gap: gap(1.2), ..default() };
        block.spawn((node, Pickable::IGNORE)).with_children(|table| {
            for column in 0..3 {
                let align_items = if column == 0 { AlignItems::FlexStart } else { AlignItems::FlexEnd };
                let node = Node { flex_direction: FlexDirection::Column, align_items, row_gap: gap(0.25), ..default() };
                table.spawn((node, Pickable::IGNORE)).with_children(|lines| {
                    for (name, value, more) in chosen(look) {
                        let words = [name, value, more][column];
                        outlined(lines, if words.is_empty() { " " } else { words }, size, column > 0);
                    }
                });
            }
        });
        return;
    }
    let node = Node { column_gap: gap(1.15), ..default() };
    block.spawn((node, Pickable::IGNORE)).with_children(|line| {
        for (name, value, more) in chosen(look) {
            line.spawn((Node { column_gap: gap(0.3), ..default() }, Pickable::IGNORE)).with_children(
                |part| match name {
                    "FPS" => {
                        outlined(part, value, size, true);
                        outlined(part, name, size, false);
                    }
                    "Frame time" | "Session" | "Time" => outlined(part, value, size, true),
                    _ => {
                        outlined(part, if name == "1% low" { "1%" } else { name }, size, false);
                        outlined(part, value, size, true);
                        if !more.is_empty() {
                            outlined(part, more, size, true);
                        }
                    }
                },
            );
        }
    });
}

/// Light letters with a dark edge, for any picture.
fn outlined(parent: &mut ChildSpawnerCommands, words: &str, size: f32, bright: bool) {
    let (weight, color) = if bright { (700, theme::WHITE) } else { (600, LABEL) };
    parent.spawn((Node::default(), Pickable::IGNORE)).with_children(|stack| {
        // Each one also has a shadow on the other side.
        for (place, offset) in
            [(Vec2::new(-1.0, 0.0), Vec2::new(2.0, 0.0)), (Vec2::new(0.0, -1.0), Vec2::new(0.0, 2.5))]
        {
            let node = Node { position_type: PositionType::Absolute, left: px(place.x), top: px(place.y), ..default() };
            let dark = label(words, size, weight, Color::BLACK.with_alpha(0.55));
            stack.spawn((node, Pickable::IGNORE)).with_child((dark, TextShadow { offset, color: Color::NONE }));
        }
        stack.spawn(label(words, size, weight, color));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_time_needs_the_frame_rate() {
        let look = Overlay { fps: false, ..default() };
        assert!(chosen(&look).iter().all(|(name, ..)| *name != "Frame time" && *name != "FPS"));
        assert_eq!(chosen(&default()).len(), 9);
    }
}
