//! The transition into a game and back. Everything leaves towards its own edge, see `parts::Exit`, while the name of
//! the game moves to the centre. Then the screen turns dark, and the game takes over. Coming back is the reverse.
use super::{Draw, GameLogo, Screen};
use crate::{
    aside::{HANDOVER, Phase, Trip},
    camera::Camera,
    input::Click,
    motion::{Feel, Spring, Still, stretch},
    parts::{
        Fade, Flow, Paint, Pose, Press, filling, label, pill,
        prompt::{Prompt, prompt},
    },
    state::{Action, App, Stop},
    theme,
    views::PlayButton,
};
use bevy::prelude::*;
use onlauncher_core::pad::Place;

/// Seconds until a sign shows that the game is still loading.
const PATIENCE: f32 = 0.9;
/// Seconds until the dark is gone.
const LIFT: f32 = 0.6;
/// The line below the name, and the light that moves along it.
const LINE: Vec2 = Vec2::new(148.0, 6.0);
const LIGHT: f32 = 46.0;
/// Distance of the text below the line, and its largest width.
const WORDS: f32 = 34.0;
const ROOM: f32 = 1000.0;
/// Distance of the name above the centre, and its largest size.
const RAISED: f32 = 36.0;
const NAME: Vec2 = Vec2::new(980.0, 400.0);

/// How far the interface has left for a game.
#[derive(Resource, Default)]
pub struct Launch {
    /// From 0 to 1, for parts that only fade.
    leave: Spring,
    /// The movement of the name to the centre.
    glide: Spring,
    waiting: Spring,
    beyond: Spring,
    dark: f32,
    away: bool,
    /// Position of the line below the centre.
    below: f32,
}

impl Launch {
    /// Opacity of the home screen.
    pub fn stays(&self) -> f32 {
        1.0 - self.leave.at.clamp(0.0, 1.0)
    }
}

#[derive(Component)]
struct Line;
#[derive(Component)]
struct Light;
#[derive(Component)]
struct Dark;
/// The reason why the game has not started yet, below the line.
#[derive(Component)]
struct Words;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Launch>()
        .add_systems(Startup, setup)
        // Positions are measured before anything moves in this frame.
        .add_systems(Update, (advance, glide, wait, words).chain().in_set(Draw).before(super::switch));
}

fn setup(mut commands: Commands) {
    let middle = Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..filling() };
    let line = Node { width: px(LINE.x), height: px(LINE.y), ..default() };
    let light = Node { width: px(LIGHT), height: px(LINE.y), ..default() };
    commands.spawn((middle, Pickable::IGNORE, GlobalZIndex(11))).with_children(|middle| {
        middle.spawn((pill(line, theme::DARK.with_alpha(0.6)), Line, Fade(0.0), Pickable::IGNORE)).with_child((
            pill(light, theme::WHITE),
            Light,
            Pickable::IGNORE,
        ));
    });
    let below = Node { top: percent(50), ..filling() };
    commands.spawn((Words, below, Pose::default(), Pickable::IGNORE, GlobalZIndex(11)));
    commands.spawn((Dark, filling(), BackgroundColor(Color::NONE), Pickable::IGNORE, GlobalZIndex(100)));
}

fn advance(
    time: Res<Time>,
    trip: Res<Trip>,
    still: Res<Still>,
    play: Option<Single<&UiGlobalTransform, With<PlayButton>>>,
    mut camera: ResMut<Camera>,
    mut launch: ResMut<Launch>,
    mut dark: Single<&mut BackgroundColor, With<Dark>>,
) {
    let dt = time.delta_secs().min(0.05);
    let launch = &mut *launch;
    // The press sends a ripple through the art.
    if trip.is_away()
        && !std::mem::replace(&mut launch.away, trip.is_away())
        && let Some(play) = play
    {
        camera.drop_at(play.translation);
    }
    launch.away = trip.is_away();
    let away = trip.is_away() as u8 as f32;
    // The game uses the whole screen, so the window grows over its frame.
    launch.beyond.follow(away, still.feel(Feel::from(6.5)), dt);
    launch.leave.follow(away, Feel::NORMAL, dt);
    launch.dark = match trip.phase {
        // The last frames before the window closes are completely dark.
        Phase::Leaving => launch.dark + dt / (HANDOVER * 0.8),
        Phase::Gone => 1.0,
        // A new window may take a moment to show anything.
        Phase::Returning if trip.age < 0.06 => 1.0,
        _ => launch.dark - dt / LIFT,
    }
    .clamp(0.0, 1.0);
    // It gets dark from the edges to the name of the game, which disappears last and comes back first.
    let part = |from: f32, to: f32| ((launch.dark - from) / (to - from)).clamp(0.0, 1.0);
    let smooth = |part: f32| part * part * (3.0 - 2.0 * part);
    let around = if still.0 { 0.0 } else { smooth(part(0.0, 0.78)) };
    if (camera.beyond, camera.dark) != (launch.beyond.at, around) {
        (camera.beyond, camera.dark) = (launch.beyond.at, around);
    }
    let seen = smooth(if still.0 { launch.dark } else { part(0.5, 1.0) });
    dark.set_if_neq(BackgroundColor(theme::GROUND.with_alpha(seen)));
}

/// Moves the name between its place and the centre of the screen. This moves the block around it, so the game page can
/// move the name inside it at the same time.
fn glide(
    time: Res<Time>,
    trip: Res<Trip>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut launch: ResMut<Launch>,
    screens: Query<(&Screen, &Pose)>,
    names: Query<(&ComputedNode, &UiGlobalTransform, &Pose, Has<Text>, &ChildOf), With<GameLogo>>,
    mut blocks: Query<(&UiGlobalTransform, &mut Pose, &ChildOf), (Without<GameLogo>, Without<Screen>)>,
    mut fades: Query<&mut Fade>,
) {
    let dt = time.delta_secs().min(0.05);
    launch.glide.follow(trip.is_away() as u8 as f32, Feel::from(9.5), dt);
    let part = launch.glide.at;
    let middle = window.size() / scale.0 / 2.0 - Vec2::new(0.0, RAISED);
    let slide = screens.iter().find(|(screen, _)| **screen == Screen::Front).map_or(Vec2::ZERO, |(_, pose)| pose.at);
    for (node, place, inside, is_text, block) in &names {
        let Ok((block_place, mut pose, group)) = blocks.get_mut(block.parent()) else { continue };
        let unscaled = node.inverse_scale_factor;
        let size = node.size * unscaled * inside.scale;
        if size.min_element() <= 0.0 {
            continue;
        }
        // The position of the block in the layout, without the movement of the last frame, and the name relative to it.
        let home = block_place.translation * unscaled - pose.at - pose.drift - slide;
        let offset = (place.translation - block_place.translation) * unscaled / pose.scale;
        // The largest scale that is still sharp.
        let most = if is_text { 1.0 } else { 1.35 } / inside.scale.x.max(0.1);
        let larger = (NAME / size).min_element().clamp(0.4, most);
        launch.below = size.y * larger / 2.0 - RAISED + 64.0;
        // With reduced motion it fades out here and in there.
        let (way, seen) = if still.0 { ((part > 0.5) as u8 as f32, (2.0 * part - 1.0).abs()) } else { (part, 1.0) };
        let at = (middle - home - offset * larger) * way;
        let wanted = Pose { at, scale: Vec2::splat(1.0 + (larger - 1.0) * way), ..*pose };
        pose.set_if_neq(wanted);
        if let Ok(mut fade) = fades.get_mut(group.parent()) {
            fade.set_if_neq(Fade(seen));
        }
    }
}

/// A light that moves back and forth while the game loads.
fn wait(
    time: Res<Time>,
    trip: Res<Trip>,
    still: Res<Still>,
    mut launch: ResMut<Launch>,
    line: Single<(&mut Pose, &mut Fade), With<Line>>,
    mut light: Single<&mut Pose, (With<Light>, Without<Line>)>,
) {
    let waiting = trip.phase == Phase::Starting && trip.age > PATIENCE;
    let feel = if waiting { Feel::from(6.0) } else { Feel::QUICK };
    launch.waiting.follow(waiting as u8 as f32, feel, time.delta_secs().min(0.05));
    let (mut place, mut fade) = line.into_inner();
    let turn = (trip.age - PATIENCE).max(0.0) * 2.3;
    let breath = if still.0 { 0.6 + 0.4 * turn.cos() } else { 1.0 };
    fade.set_if_neq(Fade(launch.waiting.at * breath));
    if !waiting {
        return;
    }
    let wanted = Pose { at: Vec2::new(0.0, launch.below), ..*place };
    place.set_if_neq(wanted);
    let half = (LINE.x - LIGHT) / 2.0;
    let wanted = match still.0 {
        true => Pose { at: Vec2::new(half, 0.0), ..default() },
        false => {
            let scale = stretch(half * 2.3 * turn.sin() * 14.0).yx();
            Pose { at: Vec2::new(half - half * turn.cos(), 0.0), scale: Vec2::new(scale.x, 1.0), ..default() }
        }
    };
    light.set_if_neq(wanted);
}

/// The text: the reason, and the buttons below it.
type Said = (String, Vec<(Prompt, &'static str, Action)>);

fn words(
    app: Res<App>,
    launch: Res<Launch>,
    trip: Res<Trip>,
    root: Single<(Entity, &mut Pose), With<Words>>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut shown: Local<Option<(Said, Entity)>>,
) {
    let (root, mut pose) = root.into_inner();
    let wanted = Pose { at: Vec2::new(0.0, launch.below + WORDS), ..*pose };
    pose.set_if_neq(wanted);
    let reason = app.waits.clone().filter(|_| trip.phase == Phase::Starting);
    let said = reason.map(|reason| {
        let stop = app.stop.map(|stop| match stop {
            Stop::Ask => "Stop the start",
            Stop::Sure => "Press again to stop it",
            Stop::Force => "Force it to stop",
        });
        let jobs = [
            app.store.then_some((Place::Left, "Show Steam", Action::Shelf)),
            stop.map(|words| (Place::Top, words, Action::Trailer)),
            app.desktop.then_some((Place::SmallRight, "Show the desktop", Action::Play)),
            Some((Place::Right, "Back", Action::Back)),
        ];
        (reason, jobs.into_iter().flatten().map(|(place, words, action)| (app.prompt(place), words, action)).collect())
    });
    if said.as_ref() == shown.as_ref().map(|(said, _)| said) {
        return;
    }
    let old = shown.take();
    if let Some((_, old)) = old
        && let Ok(mut flow) = flows.get_mut(old)
    {
        flow.leave(0, Vec2::ZERO);
    }
    let Some(said) = said else { return };
    let (reason, jobs) = said.clone();
    let from = if old.is_some() { Vec2::ZERO } else { Vec2::new(0.0, 30.0) };
    let node =
        Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(26), ..filling() };
    let row = Node { column_gap: px(44), ..default() };
    let entity = commands
        .spawn((node, Flow::arrive(0, from), Pickable::IGNORE, ChildOf(root)))
        .with_children(|column| {
            let words = (
                theme::text(reason, 26.0, 600, Color::NONE),
                Paint(theme::WHITE),
                TextLayout::justify(Justify::Center),
            );
            column.spawn((Node { max_width: px(ROOM), ..default() }, Pickable::IGNORE)).with_child(words);
            column.spawn((row, Pickable::IGNORE)).with_children(|row| {
                for (sign, words, action) in jobs {
                    let pair =
                        Node { column_gap: px(14), align_items: AlignItems::Center, padding: px(8).all(), ..default() };
                    row.spawn((pair, Click(action), Press::default())).with_children(|pair| {
                        pair.spawn(prompt(sign, 34.0, theme::SOFT));
                        pair.spawn(label(words, 24.0, 600, theme::SOFT));
                    });
                }
            });
        })
        .id();
    *shown = Some((said, entity));
}
