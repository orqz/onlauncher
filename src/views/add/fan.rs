//! Covers of the games that were found, held like a hand of cards. When they are added they fly to the menu.
use super::{Layout, Screen, put};
use crate::{
    art::Art,
    backdrop::{Other, Stage},
    motion::{Feel, Spring, Still},
    parts::{Fade, Fit, Paint, Pose, Shade, at, filling, picture},
    state::{App, Question},
    worker::Worker,
};
use bevy::prelude::*;
use onlauncher_core::LaunchTarget;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// Room the whole hand takes, at full size.
pub const WIDTH: f32 = 844.0;
#[cfg(test)]
pub const HEIGHT: f32 = 540.0;
const FRONT: Vec2 = Vec2::new(356.0, 534.0);
const SIDE: Vec2 = Vec2::new(300.0, 450.0);
/// Where the covers at the sides go, compared to the front one, and how far they turn.
const OUT: Vec2 = Vec2::new(240.0, 28.0);
const TURN: f32 = 8.0;
const MOST: usize = 3;
const CARD: Color = Color::srgb(0.086, 0.086, 0.106);
/// Seconds between one card and the next.
const STEP: f32 = 0.025;
/// Longest wait for pictures before the ones that are there are shown.
const PATIENCE: f32 = 1.5;
/// Where the games end up: the middle of the second icon of the menu, compared to the middle of its left edge.
const MENU: Vec2 = Vec2::new(102.0, -74.0);

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Here,
    /// Follows the words, by this much.
    Aside(Vec2),
    ToMenu,
}

struct Hand {
    root: Entity,
    covers: Vec<PathBuf>,
    cards: Vec<Card>,
    seen: Spring,
    way: Way,
}

struct Card {
    root: Entity,
    /// -1 is left, 0 the front and 1 right.
    side: f32,
    open: Spring,
    rise: Spring,
    /// From its place in the hand to where it leaves for.
    away: Spring,
    wait: f32,
}

#[derive(Default)]
pub struct Memory {
    /// The last one may still be in use; all others are leaving.
    hands: Vec<Hand>,
    layout: Option<Layout>,
    wanted: Vec<PathBuf>,
    about: Option<PathBuf>,
    /// The cover that is shown blurred behind everything.
    behind: Option<PathBuf>,
    revision: u64,
    waited: f32,
    joined: Option<Instant>,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    layout: Res<Layout>,
    worker: Res<Worker>,
    screens: Query<(Entity, &Screen)>,
    mut art: ResMut<Art>,
    mut stage: ResMut<Stage>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    if memory.layout != Some(*layout) {
        for hand in memory.hands.drain(..) {
            commands.entity(hand.root).despawn();
        }
        memory.layout = Some(*layout);
    }

    if memory.revision != app.revision && app.settle > 0.07 {
        memory.revision = app.revision;
        let subject = app.subject();
        // Until a folder was looked into, nothing is known about its covers.
        if let Some(path) = subject
            && (app.browse.look(path).is_some() || memory.about.as_deref() != subject)
        {
            memory.wanted = covers(&app, path);
        }
        memory.about = subject.map(PathBuf::from);
    }

    let joined = app.browse.joined.as_ref().map(|joined| joined.at);
    let current = memory.hands.last_mut().filter(|hand| hand.way == Way::Here);
    let mut hold = 0.0;
    if let Some(hand) = current {
        if joined.is_some() && joined != memory.joined {
            hand.way = if still.0 { Way::Aside(Vec2::ZERO) } else { Way::ToMenu };
            hold = 0.5;
        } else if hand.covers != memory.wanted {
            hand.way = Way::Aside(stage.travel * 90.0);
        }
        if hand.way != Way::Here {
            for (order, card) in hand.cards.iter_mut().enumerate() {
                card.wait = order as f32 * if hand.way == Way::ToMenu { 0.055 } else { STEP * 0.6 };
            }
            memory.waited = -hold;
        }
    }
    memory.joined = joined;

    let empty = memory.hands.last().is_none_or(|hand| hand.way != Way::Here);
    if empty && !memory.wanted.is_empty() {
        memory.waited += dt;
        let sizes = [FRONT, SIDE, SIDE].map(|size| pixels(size, &layout));
        let mut ready = vec![];
        let mut loading = false;
        for (path, pixels) in memory.wanted.iter().zip(sizes) {
            if art.failed(path) {
                continue;
            }
            match art.get(path, pixels, &worker) {
                Some(_) => ready.push(path.clone()),
                None => loading = true,
            }
        }
        if !ready.is_empty() && memory.waited > 0.0 && (!loading || memory.waited > PATIENCE) {
            memory.behind = ready.first().cloned();
            let hand = spawn(&mut commands, screen, &layout, memory.wanted.clone(), &ready, &still);
            memory.hands.push(hand);
            memory.waited = 0.0;
        }
    }

    if Screen::of(&app) == Screen::Add {
        let other = |path: &PathBuf| Other {
            id: path.display().to_string(),
            picture: Some(path.clone()),
            soft: true,
            origin: stage.origin,
            travel: stage.travel,
            ..default()
        };
        stage.other = memory.behind.as_ref().map(other);
    }

    let menu = Vec2::new(MENU.x, layout.screen.y / 2.0 + MENU.y) - layout.fan;
    memory.hands.retain_mut(|hand| {
        let goal = if hand.way == Way::Here { 1.0 } else { 0.0 };
        let feel = match hand.way {
            Way::Here => Feel::NORMAL,
            Way::Aside(_) => Feel::QUICK,
            // They can be seen until they are nearly there.
            Way::ToMenu => Feel::from(if hand.cards.iter().all(|card| card.away.at > 0.8) { 26.0 } else { 0.4 }),
        };
        hand.seen.follow(goal, feel, dt);
        if hand.seen.at < 0.01 && goal == 0.0 {
            commands.entity(hand.root).despawn();
            return false;
        }
        if let Ok(mut fade) = fades.get_mut(hand.root) {
            fade.set_if_neq(Fade(hand.seen.at));
        }
        for card in &mut hand.cards {
            card.wait -= dt;
            if card.wait <= 0.0 {
                let (open, away) = match hand.way {
                    Way::Here => (1.0, 0.0),
                    Way::Aside(_) => (0.45, 1.0),
                    Way::ToMenu => (0.0, 1.0),
                };
                card.open.follow(open, still.feel(Feel::NORMAL), dt);
                card.rise.follow(0.0, still.feel(Feel::NORMAL), dt);
                card.away.follow(
                    away,
                    still.feel(if hand.way == Way::ToMenu { Feel::from(9.5) } else { Feel::QUICK }),
                    dt,
                );
            }
            let (open, away) = (card.open.at, card.away.at);
            let place = Vec2::new(OUT.x * card.side * open, OUT.y * card.side.abs() + card.rise.at) * layout.size;
            let (place, scale) = match hand.way {
                Way::Here => (place, 1.0 - 0.0009 * card.rise.at),
                Way::Aside(by) => (place + by * away, 1.0 - 0.05 * away),
                // Rises a little on the way, like something thrown.
                Way::ToMenu => {
                    let arc = Vec2::new(0.0, -150.0 * (away * std::f32::consts::PI).sin().max(0.0));
                    (place.lerp(menu, away) + arc, 1.0 - 0.93 * away)
                }
            };
            let turn = (TURN * card.side * open).to_radians();
            put(&mut commands, &mut poses, card.root, place, Vec2::splat(scale.max(0.0)), turn);
        }
        true
    });
}

/// Width a cover is loaded at: exactly as many pixels as it takes up.
fn pixels(size: Vec2, layout: &Layout) -> u32 {
    (size.x * layout.size * layout.unit).ceil() as u32
}

/// Covers for a file or folder: those that lie in it, then those of its games in the library.
fn covers(app: &App, path: &Path) -> Vec<PathBuf> {
    let mut covers = app.browse.look(path).map(|look| look.covers.clone()).unwrap_or_default();
    // A program that is asked about is not known to be a game yet.
    if covers.len() < MOST && !matches!(app.question, Some(Question::GameOrEmulator(_) | Question::EmulatorConsole(_)))
    {
        let inside = app.games.iter().filter(|game| match &game.launch {
            LaunchTarget::Rom { path: rom, .. } => rom.starts_with(path),
            LaunchTarget::Exe { path: program, .. } if program == path => true,
            _ => game.install_dir.as_deref() == Some(path),
        });
        for cover in inside.filter_map(|game| app.cover(game)) {
            if covers.len() < MOST && !covers.contains(&cover) {
                covers.push(cover);
            }
        }
    }
    covers.truncate(MOST);
    covers
}

fn spawn(
    commands: &mut Commands,
    screen: Entity,
    layout: &Layout,
    covers: Vec<PathBuf>,
    ready: &[PathBuf],
    still: &Still,
) -> Hand {
    let root =
        commands.spawn((at(layout.fan.x, layout.fan.y, 0.0, 0.0), Fade(0.0), Pickable::IGNORE, ChildOf(screen))).id();
    // The front one is spawned last, so that it lies on top.
    let sides = [(0.0_f32, FRONT), (-1.0, SIDE), (1.0, SIDE)];
    let mut cards: Vec<_> = ready
        .iter()
        .zip(sides)
        .rev()
        .map(|(cover, (side, size))| {
            let pixels = pixels(size, layout);
            let size = size * layout.size;
            let round = BorderRadius::all(px(26.0 * layout.size.sqrt()));
            let node = Node { border_radius: round, ..at(-size.x / 2.0, -size.y / 2.0, size.x, size.y) };
            let shadow = BoxShadow::new(Color::NONE, px(0), px(20.0 * layout.size), px(0), px(60.0 * layout.size));
            let place = Vec2::new(0.0, OUT.y * side.abs() + 70.0) * layout.size;
            let card =
                (node, BackgroundColor(Color::NONE), Paint(CARD), shadow, Shade(0.88), Pose { at: place, ..default() });
            let image = picture(
                Some(cover.clone()),
                pixels,
                Fit::Cover(size.x / size.y),
                Node { border_radius: round, ..filling() },
            );
            let root = commands.spawn((card, Pickable::IGNORE, ChildOf(root))).with_child(image).id();
            Card {
                root,
                side,
                open: Spring::rest(still.0 as u8 as f32),
                rise: Spring::rest(if still.0 { 0.0 } else { 70.0 }),
                away: Spring::rest(0.0),
                wait: 0.0,
            }
        })
        .collect();
    let count = cards.len();
    for (order, card) in cards.iter_mut().enumerate() {
        card.wait = (count - 1 - order) as f32 * STEP;
    }
    Hand { root, covers, cards, seen: Spring::rest(0.0), way: Way::Here }
}
