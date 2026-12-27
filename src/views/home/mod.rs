//! The home screen: the selected game on the left, a list of games, and friends on the right.
mod friends;
mod left;
mod list;
pub mod words;

pub(super) use left::{Facts, Stat, stats};
pub(super) use words::{fit, wrapped};

use super::{Draw, Screen, Slide, launch::Launch, unit};
use crate::words::name;
use crate::{
    backdrop::{Boot, INSET, Stage},
    friends::Friends,
    parts::{Pose, Press},
    state::{App, Zone},
};
use bevy::prelude::*;
use onlauncher_core::Game;

/// Distance of what floats from the edges of the screen.
pub(super) const EDGE: f32 = INSET + 46.0;

/// The systems of the home screen. The page of a game moves some of its parts afterwards.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Home;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>().add_systems(
        Update,
        (
            measure,
            stage,
            tap,
            left::buttons,
            list::update,
            left::words.run_if(later::<1>),
            friends::update.run_if(later::<2>),
        )
            .chain()
            .in_set(Draw)
            .in_set(Home)
            .after(super::switch)
            .run_if(ready),
    );
}

/// What a press in this part of the screen is for.
#[derive(Component)]
struct Target(Zone);

fn tap(mut app: ResMut<App>, mut targets: Query<(&Target, &mut Press)>) {
    let Some(zone) = app.bypass_change_detection().tap.take() else { return };
    for (_, mut press) in targets.iter_mut().filter(|(target, _)| target.0 == zone) {
        press.tap();
    }
}

/// Also while the screen is on its way out. Nothing is built before the window has opened.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Front && slide.seen() > 0.0);
    boot.ready() && (leaving || matches!(Screen::of(&app), Screen::Library | Screen::Page | Screen::Options))
}

/// Building everything takes longer than a frame lasts, so these parts begin some frames after the first.
fn later<const FRAMES: u8>(mut passed: Local<u8>) -> bool {
    *passed = passed.saturating_add(1);
    *passed > FRAMES
}

/// What stands at the right edge.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Side {
    /// Too narrow, and nobody to show.
    #[default]
    Nothing,
    /// A line and a button to connect friends with.
    Invite,
    /// Only the faces of friends.
    Faces,
    Full,
}

impl Side {
    fn width(self) -> f32 {
        match self {
            Side::Nothing => 0.0,
            Side::Faces => 94.0,
            Side::Invite | Side::Full => 356.0,
        }
    }
}

/// Where the parts go on a screen of this size, in layout units.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    side: Side,
    /// The list, without the way the selected game stands out.
    left: f32,
    top: f32,
    width: f32,
}

impl Layout {
    fn new(screen: Vec2, unit: f32, connected: bool) -> Self {
        let side = match (screen.x >= 2200.0, connected) {
            (true, true) => Side::Full,
            (true, false) => Side::Invite,
            (false, true) => Side::Faces,
            (false, false) => Side::Nothing,
        };
        let width = if screen.x < 1700.0 { 340.0 } else { 410.0 };
        let right = EDGE + side.width() + if side == Side::Nothing { 0.0 } else { 46.0 };
        // Below the profile, unless the list stands beside it.
        let least = if side.width() < 300.0 { 158.0 } else { 90.0 };
        Self {
            screen,
            unit,
            side,
            left: screen.x - right - width,
            top: ((screen.y - list::HEIGHT) / 2.0).max(least),
            width,
        }
    }

    /// Room for words on the left, up to where the selected game stands out.
    fn words(&self) -> f32 {
        (self.left - list::OUT - 40.0 - left::EDGE).clamp(300.0, 880.0)
    }

    /// How much is seen of the words and buttons on the left while the panel of friends is this far open. They make way
    /// where it would cover them.
    fn beside(&self, friends: f32) -> f32 {
        let free = self.screen.x - EDGE - friends::WIDTH - left::EDGE;
        if self.words().max(left::BUTTONS) <= free { 1.0 } else { (1.0 - friends * 2.0).max(0.0) }
    }
}

fn measure(
    window: Single<&Window>,
    scale: Res<UiScale>,
    friends: Res<Friends>,
    mut app: ResMut<App>,
    mut layout: ResMut<Layout>,
    mut was_connected: Local<bool>,
) {
    let now = Layout::new(window.size() / scale.0, unit(&window, &scale), friends.connected);
    layout.set_if_neq(now);
    let can_connect = now.side == Side::Invite;
    if app.can_connect != can_connect {
        app.can_connect = can_connect;
    }
    let connected = matches!(now.side, Side::Faces | Side::Full);
    if friends.is_changed() || *was_connected != connected {
        *was_connected = connected;
        app.friends.sync(&friends, connected);
        // What was in focus may be gone.
        if app.zone == Zone::Friends && !app.friends.open && !can_connect {
            app.zone = Zone::List;
        }
    }
}

/// Tells the art how much of this screen is here.
fn stage(screens: Query<(&Screen, &Slide)>, launch: Res<Launch>, layout: Res<Layout>, mut stage: ResMut<Stage>) {
    let Some((_, slide)) = screens.iter().find(|(screen, _)| **screen == Screen::Library) else { return };
    stage.home = slide.seen() * launch.stays();
    if let Some((_, front)) = screens.iter().find(|(screen, _)| **screen == Screen::Front) {
        stage.shade = stage.shade.max(front.seen() * launch.stays());
    }
    let top = layout.top + slide.place().y;
    stage.list = Vec2::new(top, top + list::ROWS);
    stage.fade = list::GAP + 10.0;
}

/// What the tag of a game says. A friend in it is worth more than anything else.
pub(super) fn reason(app: &App, friends: &Friends, game: &Game) -> Option<String> {
    let mut there = friends.online().filter(|friend| {
        friend.playing.as_ref().is_some_and(|playing| playing.title.eq_ignore_ascii_case(game.original_title()))
    });
    match (there.next(), there.count()) {
        (Some(friend), 0) => Some(format!("{} is playing", name(&friend.name.chars().take(16).collect::<String>()))),
        (Some(_), others) => Some(format!("{} friends playing", others + 1)),
        (None, _) => app.tag(game),
    }
}

/// Moves a part, also one that was spawned in this frame and can't be found yet.
pub(super) fn put(commands: &mut Commands, poses: &mut Query<&mut Pose>, part: Entity, at: Vec2, scale: Vec2) {
    match poses.get_mut(part) {
        Ok(mut pose) => {
            let wanted = Pose { at, scale, ..*pose };
            pose.set_if_neq(wanted);
        }
        Err(_) => {
            commands.entity(part).insert(Pose { at, scale, ..default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_overlaps_on_any_screen() {
        for screen in [(2580.0, 1080.0), (1920.0, 1080.0), (1500.0, 1080.0), (1500.0, 1200.0), (3840.0, 1080.0)] {
            for connected in [false, true] {
                let layout = Layout::new(Vec2::from(screen), 1.0, connected);
                assert!(left::EDGE + layout.words() <= layout.left - list::OUT, "{layout:?}");
                assert!(layout.left + layout.width + layout.side.width() <= layout.screen.x - EDGE, "{layout:?}");
                assert!(layout.top + list::HEIGHT <= layout.screen.y - INSET, "{layout:?}");
            }
        }
        let beside = |wide| Layout::new(Vec2::new(wide, 1080.0), 1.0, true).beside(1.0);
        assert_eq!([1500.0, 1728.0, 1920.0, 2580.0].map(beside), [0.0, 0.0, 0.0, 1.0]);
        let first = Layout::new(Vec2::new(2580.0, 1080.0), 4.0 / 3.0, true);
        assert_eq!((first.left, first.top, first.width), (2580.0 - 466.0 - 410.0, 108.0, 410.0));
    }
}
