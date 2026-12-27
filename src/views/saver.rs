//! The screen saver: the art of the user's games over the whole screen, with the time.
use super::{Draw, unit};
use crate::{
    art::{Art, Hero},
    aside::{Phase, Trip},
    backdrop::{Backdrop, Boot, Glass},
    clock,
    motion::{Feel, Spring, Still},
    parts::{Animate, Fade, Fit, Flow, filling, label, picture},
    rest::Rest,
    state::App,
    theme,
    worker::Worker,
};
use bevy::prelude::*;
use onlauncher_core::{Game, is_night};
use std::path::PathBuf;

/// Seconds that a picture stays.
const TURN: f32 = 25.0;
const SIDE: f32 = 82.0;
const LOGO: Vec2 = Vec2::new(420.0, 120.0);

#[derive(Component)]
struct Hours;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, doze.before(Draw))
        .add_systems(Update, show.after(Draw).before(Animate).run_if(|boot: Res<Boot>| boot.ready()));
}

/// Falls asleep when nobody has touched anything for a while. `input::read` wakes it.
fn doze(mut app: ResMut<App>, rest: Res<Rest>, trip: Res<Trip>, window: Option<Single<&Window>>) {
    let minutes = app.config.comfort.screensaver;
    if app.asleep || minutes == 0 || rest.untouched().as_secs() < minutes as u64 * 60 {
        return;
    }
    let here = trip.phase == Phase::Home && window.is_some_and(|window| window.focused);
    if here && !app.launching && app.trailer.is_none() && app.quick.ending.is_none() {
        app.asleep = true;
    }
}

/// Installed games with art, favourites first, in another order every day.
fn album(app: &App) -> Vec<&Game> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let day = now.map_or(0, |time| time.as_secs() / 86_400);
    let mut games: Vec<_> = app.games.iter().filter(|game| app.scene(game).is_some()).collect();
    games.sort_by_cached_key(|game| {
        let mixed = game.id.bytes().fold(day, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3));
        (!app.favourite(game), mixed)
    });
    games
}

#[derive(Default)]
struct Show {
    seen: Spring,
    root: Option<Entity>,
    /// Seconds that the picture on screen, or on its way, has been there.
    age: f32,
    turn: usize,
    album: Vec<(String, String, Option<PathBuf>, Option<PathBuf>)>,
    words: Vec<Entity>,
    spread: Spring,
    waiting: bool,
}

impl Show {
    /// Whether the next picture can be shown now. Nothing is the next one when none of them can be read, so that at
    /// least the time appears.
    fn arrives(&mut self, loaded: bool, failed: bool) -> bool {
        if self.waiting && failed && !self.album.is_empty() {
            self.album.remove(self.turn % self.album.len());
            return false;
        }
        let arrived = self.waiting && (loaded || self.album.is_empty());
        self.waiting &= !arrived;
        arrived
    }
}

fn show(
    app: Res<App>,
    time: Res<Time>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    glass: Res<Glass>,
    worker: Res<Worker>,
    mut art: ResMut<Art>,
    mut trip: ResMut<Trip>,
    mut materials: ResMut<Assets<Backdrop>>,
    mut flows: Query<&mut Flow>,
    mut roots: Query<&mut Fade>,
    mut hours: Query<&mut Text, With<Hours>>,
    mut show: Local<Show>,
    mut commands: Commands,
) {
    let show = &mut *show;
    let dt = time.delta_secs().min(0.05);
    // The year in review has the whole window as well.
    let alone = app.asleep || app.review.is_some();
    if trip.resting != alone {
        trip.resting = alone;
    }
    if !app.asleep && show.root.is_none() {
        return;
    }
    let fresh = show.root.is_none();
    if fresh {
        let games = album(&app);
        let games = games
            .into_iter()
            .take(60)
            .map(|game| (game.id.clone(), game.title.clone(), app.scene(game), app.logo(game)));
        *show = Show { album: games.collect(), waiting: true, spread: Spring::rest(1.0), ..default() };
        let root = commands.spawn((filling(), MaterialNode(glass.saver.clone()), Fade(0.0), GlobalZIndex(60))).id();
        show.root = Some(root);
    }
    let Some(root) = show.root else { return };
    // Falling asleep is slow, waking up is not.
    show.seen.follow(app.asleep as u8 as f32, if app.asleep { Feel::from(2.6) } else { Feel::NORMAL }, dt);
    let seen = show.seen.at.clamp(0.0, 1.0);
    if !app.asleep && seen < 0.01 {
        commands.entity(root).despawn();
        *show = default();
        return;
    }
    if let Ok(mut fade) = roots.get_mut(root) {
        fade.set_if_neq(Fade(seen));
    }

    let Some(mut material) = materials.get_mut(&glass.saver) else { return };
    show.age += dt;
    if show.age > TURN && !show.waiting && show.album.len() > 1 {
        show.turn += 1;
        show.waiting = true;
    }
    let count = show.album.len();
    let current = (count > 0).then(|| &show.album[show.turn % count]);
    let hero = current.and_then(|(_, _, scene, _)| art.hero(scene.as_ref()?, &worker));
    if let Some((_, _, Some(next), _)) =
        (show.age > TURN * 0.6 && count > 1).then(|| &show.album[(show.turn + 1) % count])
    {
        art.hero(next, &worker);
    }
    show.spread.follow(1.0, if still.0 { Feel::from(2.0) } else { Feel::from(1.6) }, dt);
    let failed = current.is_some_and(|(_, _, scene, _)| scene.as_ref().is_some_and(|scene| art.failed(scene)));
    let arrived = show.arrives(hero.is_some(), failed);
    if arrived {
        show.age = 0.0;
        show.spread = Spring::rest(if fresh { 1.0 } else { 0.0 });
        let Hero { sharp, soft } = hero.unwrap_or_default();
        let had = !fresh && material.new_art != Handle::default();
        material.old_art = std::mem::replace(&mut material.new_art, sharp);
        material.old_soft = std::mem::replace(&mut material.new_soft, soft);
        material.scene.has = Vec4::new(had as u8 as f32, (count > 0) as u8 as f32, 0.0, 0.0);
        material.scene.new_tint = theme::DARK.to_linear().to_vec4();
        material.scene.old_tint = material.scene.new_tint;
    }

    let unit = unit(&window, &scale);
    let screen = window.physical_size().as_vec2();
    let side = if show.turn.is_multiple_of(2) { 1.0 } else { -1.0 };
    let scene = &mut material.scene;
    scene.screen = Vec4::new(screen.x, screen.y, unit, time.elapsed_secs());
    // From just beside the screen, so that it crosses as one wave.
    let origin = Vec2::new(if side > 0.0 { 1.08 } else { -0.08 } * screen.x, screen.y * 0.5);
    scene.wave = origin.extend(show.spread.at.min(1.0)).extend(still.0 as u8 as f32);
    // The art comes 3% closer while it is here.
    let closer = if still.0 { 0.3 } else { 0.3 + 0.43 * (show.age / TURN).min(1.0) };
    let dark = match () {
        _ if count == 0 => 1.0,
        _ if is_night(clock::hour()) => 0.72,
        _ => 0.0,
    };
    scene.moves = Vec4::new(side, 0.0, closer, dark);
    scene.shape = Vec4::new(1.0, 0.0, 0.55, 0.0);
    scene.rest = Vec4::new(if still.0 { 1.0 } else { seen }, 1.0 - seen, 0.0, 0.0);

    let words = clock::now(app.config.comfort.clock);
    if arrived {
        for part in show.words.drain(..) {
            if let Ok(mut flow) = flows.get_mut(part) {
                flow.leave(0, Vec2::ZERO);
            }
        }
        // They change sides with every second picture and never stand in quite the same place, so nothing burns in.
        let turn = show.turn;
        let left = (turn / 2).is_multiple_of(2);
        let by = Vec2::new((turn * 7 % 5) as f32 * 4.0, (turn * 3 % 5) as f32 * 4.0);
        let place = |left: bool, bottom: f32| Node {
            position_type: PositionType::Absolute,
            left: if left { px(SIDE + by.x) } else { Val::Auto },
            right: if left { Val::Auto } else { px(SIDE + by.x) },
            bottom: px(bottom + by.y),
            ..default()
        };
        let order = if fresh { 10 } else { 24 };
        let hours = commands
            .spawn((place(left, 34.0), Flow::arrive(order, Vec2::new(0.0, 40.0)), Pickable::IGNORE, ChildOf(root)))
            .with_child((label(&words, 200.0, 800, theme::WHITE), Hours))
            .id();
        show.words.push(hours);
        if let Some((_, title, _, logo)) = show.album.get(turn % count.max(1)) {
            let mut name = commands.spawn((
                place(!left, 76.0),
                Flow::arrive(order + 4, Vec2::new(0.0, 40.0)),
                Pickable::IGNORE,
                ChildOf(root),
            ));
            match logo {
                Some(path) => name.with_child(picture(Some(path.clone()), 900, Fit::Within(LOGO), Node::default())),
                None => name.with_child(label(crate::words::name(title), 40.0, 700, theme::WHITE)),
            };
            show.words.push(name.id());
        }
    }
    for mut text in &mut hours {
        if text.0 != words {
            text.0.clone_from(&words);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_appears_without_any_picture() {
        let picture = |id: &str| (id.to_owned(), String::new(), Some(PathBuf::from(id)), None);
        let mut show = Show { waiting: true, turn: 3, album: vec![picture("a"), picture("b")], ..default() };
        assert!(!show.arrives(false, false), "still loading");
        assert!(!show.arrives(false, true) && !show.arrives(false, true));
        assert!(show.arrives(false, false) && !show.waiting);
        assert!(!show.arrives(false, false), "once");
        let mut show = Show { waiting: true, album: vec![picture("a")], ..default() };
        assert!(show.arrives(true, false) && show.album.len() == 1);
    }
}
