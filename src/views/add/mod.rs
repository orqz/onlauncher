//! Add games: a list of folders and files on the right, the covers found in the selected one in the middle, and what
//! it is and what to do with it on the left. Questions about a file use the same parts.
mod buttons;
mod fan;
mod left;
mod list;
mod words;

use super::{Draw, Screen, Slide, unit};
use crate::{
    backdrop::{Boot, INSET, Stage},
    parts::Pose,
    state::App,
};
use bevy::prelude::*;

/// Left edge of the words, and the space below the buttons.
const EDGE: f32 = INSET + 46.0 + 150.0;
const BOTTOM: f32 = INSET + 62.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>().add_systems(
        Update,
        (measure, stage, list::update, left::update, buttons::update, fan::update)
            .chain()
            .in_set(Draw)
            .after(super::switch)
            .run_if(ready),
    );
}

/// Also while the screen is on its way out, and once more when it is gone, so that its glass goes too.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>, mut last: Local<bool>) -> bool {
    let here = screens.iter().any(|(screen, slide)| *screen == Screen::Add && slide.seen() > 0.0);
    let now = boot.ready() && (here || Screen::of(&app) == Screen::Add);
    std::mem::replace(&mut *last, now) || now
}

/// Where the parts go on a screen of this size, in layout units.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    /// The list, without the way the selected row stands out.
    left: f32,
    top: f32,
    width: f32,
    /// Room for words on the left.
    words: f32,
    /// Middle of the front cover, and how large the covers are.
    fan: Vec2,
    size: f32,
}

impl Layout {
    fn new(screen: Vec2, unit: f32) -> Self {
        // Friends stand at the right edge: the whole panel, or a column of faces.
        let (right, least) = if screen.x >= 2200.0 { (466.0, 90.0) } else { (204.0, 158.0) };
        let width = if screen.x < 1700.0 { 340.0 } else { 410.0 };
        let left = screen.x - right - width;
        let top = ((screen.y - list::HEIGHT) / 2.0 - 7.0).max(least);
        let end = left - list::OUT;
        let beside = ((end - EDGE - 520.0) / fan::WIDTH).min(1.0);
        // Next to the words, or above them where that would leave the covers too small.
        let (words, fan, size) = if beside > 0.5 {
            let half = fan::WIDTH / 2.0 * beside;
            ((end - 2.0 * half - EDGE - 20.0).min(880.0), Vec2::new(end - half, screen.y / 2.0 - 3.0), beside)
        } else {
            let size = 0.6;
            (end - 40.0 - EDGE, Vec2::new(EDGE + fan::WIDTH / 2.0 * size - 20.0, 335.0), size)
        };
        Self { screen, unit, left, top, width, words, fan, size }
    }
}

fn measure(window: Single<&Window>, scale: Res<UiScale>, mut layout: ResMut<Layout>) {
    layout.set_if_neq(Layout::new(window.size() / scale.0, unit(&window, &scale)));
}

/// The art behind this screen is blurred.
fn stage(screens: Query<(&Screen, &Slide)>, mut stage: ResMut<Stage>) {
    let Some((_, slide)) = screens.iter().find(|(screen, _)| **screen == Screen::Add) else { return };
    stage.blur = stage.blur.max(slide.seen());
    // Darker on the left, below the words.
    stage.veil = stage.veil.max(Vec2::new(0.69, 0.302) * slide.seen());
}

/// Moves a part, also one that was spawned in this frame and can't be found yet.
fn put(commands: &mut Commands, poses: &mut Query<&mut Pose>, part: Entity, at: Vec2, scale: Vec2, tilt: f32) {
    match poses.get_mut(part) {
        Ok(mut pose) => {
            let wanted = Pose { at, scale, tilt, ..*pose };
            pose.set_if_neq(wanted);
        }
        Err(_) => {
            commands.entity(part).insert(Pose { at, scale, tilt, ..default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_overlaps_on_any_screen() {
        for screen in
            [(2580.0, 1080.0), (1920.0, 1080.0), (1700.0, 1080.0), (1500.0, 1080.0), (1500.0, 1200.0), (3840.0, 1080.0)]
        {
            let layout = Layout::new(Vec2::from(screen), 1.0);
            let half = fan::WIDTH / 2.0 * layout.size;
            assert!(layout.words >= 480.0 && layout.size >= 0.5, "{layout:?}");
            assert!(EDGE + layout.words <= layout.left - list::OUT, "{layout:?}");
            assert!(layout.fan.x + half <= layout.left - list::OUT + 1.0, "{layout:?}");
            // Beside the words, or above them.
            let above = layout.fan.y + fan::HEIGHT / 2.0 * layout.size < layout.screen.y - 520.0;
            assert!(layout.fan.x - half >= EDGE + layout.words || above, "{layout:?}");
            assert!(layout.top + list::HEIGHT <= layout.screen.y - INSET, "{layout:?}");
        }
        let first = Layout::new(Vec2::new(2580.0, 1080.0), 4.0 / 3.0);
        assert_eq!((first.left, first.width, first.size), (1704.0, 410.0, 1.0));
    }
}
