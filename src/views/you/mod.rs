//! You: the hours of a week, month or year with the games they went to, and the shelves. What is shown is worked out
//! in `crate::you`; here it is only drawn.
mod bar;
mod chart;
mod faces;
mod list;
mod shelf;
mod words;
mod year;

use super::{Draw, Screen, Slide, home, unit};
use crate::{
    backdrop::{Boot, INSET, Stage},
    motion::{Feel, Spring},
    parts::{Fade, Flow, label},
    state::App,
    theme,
};
use bevy::prelude::*;
pub use words::{number, number_of, pieces};

/// Height of the chart, and how far its bottom is from that of the screen. The days are written below it.
const CHART: f32 = 200.0;
const BELOW: f32 = INSET + 100.0;
/// The list of games, without the way the selected one stands out.
const LIST: f32 = 410.0;
const OUT: f32 = 36.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>().add_systems(
        Update,
        (
            measure,
            bar::update,
            year::update,
            words::update,
            chart::update,
            list::update,
            shelf::covers,
            shelf::about,
            shelf::empty,
            faces::update,
        )
            .chain()
            .in_set(Draw)
            .after(super::switch)
            .run_if(ready),
    );
}

/// Also while the screen is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::You && slide.seen() > 0.0);
    boot.ready() && (leaving || Screen::of(&app) == Screen::You)
}

/// Where the parts go, in layout units from the top left of the screen.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    /// Where everything ends on the right. The faces of friends stand beyond it.
    right: f32,
    /// Left edge and width of the list.
    list: f32,
    width: f32,
    /// Width of the chart.
    chart: f32,
    /// There is room for a third number.
    wide: bool,
}

impl Layout {
    fn new(screen: Vec2, unit: f32, friends: bool) -> Self {
        let right = screen.x - if friends { theme::EDGE } else { home::EDGE };
        let width = if screen.x < 1700.0 { 340.0 } else { LIST };
        let list = right - width;
        let chart = (list - OUT - 60.0 - theme::EDGE).min(1330.0);
        Self { screen, unit, right, list, width, chart, wide: screen.x >= 2200.0 }
    }

    /// Width from the left edge to where everything ends.
    fn room(&self) -> f32 {
        self.right - theme::EDGE
    }
}

fn measure(
    window: Single<&Window>,
    scale: Res<UiScale>,
    app: Res<App>,
    screens: Query<(&Screen, &Slide)>,
    time: Res<Time>,
    mut layout: ResMut<Layout>,
    mut stage: ResMut<Stage>,
    mut shade: Local<Spring>,
) {
    layout.set_if_neq(Layout::new(window.size() / scale.0, unit(&window, &scale), app.friends.ready));
    if let Some((_, slide)) = screens.iter().find(|(screen, _)| **screen == Screen::You) {
        // Covers need less of it than white bars and small words.
        let dark = if app.you.is_shelf() { 1.15 } else { 1.35 };
        shade.follow(dark, Feel::NORMAL, time.delta_secs().min(0.05));
        stage.shade = stage.shade.max(shade.at * slide.seen());
    }
}

fn root(screens: &Query<(Entity, &Screen, &Slide)>) -> Option<Entity> {
    screens.iter().find(|(_, screen, _)| **screen == Screen::You).map(|(root, ..)| root)
}

/// Fades a part, also one that was spawned in this frame and can't be found yet.
fn fade(commands: &mut Commands, fades: &mut Query<&mut Fade>, part: Entity, seen: f32) {
    match fades.get_mut(part) {
        Ok(mut fade) => _ = fade.set_if_neq(Fade(seen)),
        Err(_) => _ = commands.entity(part).insert(Fade(seen)),
    }
}

/// A number, or a word, and what it says. Both stand on the same line, which `AlignItems::Baseline` misses here.
pub fn fact(commands: &mut Commands, row: Entity, number: &str, words: &str) {
    let node = Node { column_gap: px(9), align_items: AlignItems::FlexEnd, flex_shrink: 0.0, ..default() };
    let lifted = Node { margin: px((32.0 - 23.0) * 0.25).bottom(), ..default() };
    commands.spawn((node, Pickable::IGNORE, ChildOf(row))).with_children(|fact| {
        fact.spawn(label(number, 32.0, 700, theme::WHITE));
        fact.spawn((label(words, 23.0, 500, theme::SOFT), lifted));
    });
}

/// Sends a part away. It is gone once it can't be seen any more.
fn leave(flows: &mut Query<&mut Flow>, part: Entity, order: usize, to: Vec2) {
    if let Ok(mut flow) = flows.get_mut(part) {
        flow.leave(order, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backdrop::Glass,
        friends::Friends,
        input::Click,
        motion::Still,
        parts::{Pose, Stars},
        state::{Action, Tab},
        views::parts::tests::{run, stage},
        worker::Worker,
        you::View,
    };

    /// The whole screen without a window, with every part that belongs to it.
    fn screen() -> bevy::app::App {
        let mut app = stage(crate::you::tests::app(), Screen::You);
        app.init_resource::<Still>()
            .init_resource::<crate::aside::Trip>()
            .init_resource::<Glass>()
            .init_resource::<Stage>()
            .init_resource::<Friends>()
            .init_resource::<Layout>()
            .add_plugins(crate::parts::plugin)
            .add_systems(
                Update,
                (
                    measure,
                    bar::update,
                    year::update,
                    words::update,
                    chart::update,
                    list::update,
                    shelf::covers,
                    shelf::about,
                    shelf::empty,
                    faces::update,
                )
                    .chain()
                    .in_set(Draw),
            );
        let world = app.world_mut();
        let root = world.query_filtered::<Entity, With<Screen>>().single(world).unwrap();
        world.entity_mut(root).insert(Slide::default());
        app
    }

    fn act(app: &mut bevy::app::App, action: Action) {
        let mut state = app.world_mut().resource_mut::<App>();
        state.act(action, &Worker::default());
        // Nothing counts the time since the last change here.
        state.settle = 1.0;
        run(app, 2.0);
    }

    fn words(app: &mut bevy::app::App) -> Vec<String> {
        let world = app.world_mut();
        world.query::<&Text>().iter(world).map(|text| text.0.clone()).collect()
    }

    #[test]
    fn every_view_shows_its_own_and_leaves_nothing_behind() {
        let mut app = screen();
        act(&mut app, Action::You);
        assert!(words(&mut app).iter().any(|text| text == "Other games"));
        for view in View::ALL {
            act(&mut app, Action::Filter(view.place()));
            let found = words(&mut app);
            let has = |wanted: &str| found.iter().any(|text| text == wanted);
            assert_eq!(has("longest session"), view.period().is_some(), "{view:?}");
            assert_eq!(has("You are not playing anything yet"), view == View::Playing, "{view:?}");
            let world = app.world_mut();
            // Two copies below the cover that has a rating, and those of the selected game.
            let stars = world.query::<&Stars>().iter(world).count();
            assert_eq!(stars, if view == View::Finished { 3 } else { 0 }, "{view:?}");
        }
    }

    #[test]
    fn days_that_join_a_month_are_gone_afterwards() {
        let mut app = screen();
        let bars = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            world.query::<&Click>().iter(world).filter(|click| matches!(click.0, Action::Day(_))).count()
        };
        let parts = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            world.query::<&Node>().iter(world).count()
        };
        act(&mut app, Action::You);
        act(&mut app, Action::Filter(View::Year.place()));
        let (clicks, nodes) = (bars(&mut app), parts(&mut app));
        for view in [View::Month, View::Year, View::Week, View::Year] {
            act(&mut app, Action::Filter(view.place()));
        }
        // Also when it is changed again half way.
        app.world_mut().resource_mut::<App>().act(Action::Filter(View::Month.place()), &Worker::default());
        run(&mut app, 0.1);
        act(&mut app, Action::Filter(View::Year.place()));
        assert_eq!((bars(&mut app), parts(&mut app)), (clicks, nodes));
    }

    #[test]
    fn it_comes_to_rest() {
        let mut app = screen();
        act(&mut app, Action::You);
        for view in View::ALL {
            act(&mut app, Action::Filter(view.place()));
            app.world_mut().clear_trackers();
            app.world_mut().increment_change_tick();
            let since = app.world_mut().change_tick();
            run(&mut app, 0.2);
            let world = app.world_mut();
            let now = world.change_tick();
            let mut poses = world.query::<Ref<Pose>>();
            let moved = poses.iter(world).filter(|pose| pose.last_changed().is_newer_than(since, now)).count();
            assert_eq!(moved, 0, "{view:?}");
        }
        assert_eq!(app.world().resource::<App>().tab, Tab::You);
    }

    #[test]
    fn it_is_as_drawn() {
        let wide = Layout::new(Vec2::new(2580.0, 1080.0), 4.0 / 3.0, true);
        assert_eq!((wide.chart, wide.list, wide.wide), (1330.0, 1956.0, true));
        let usual = Layout::new(Vec2::new(1920.0, 1080.0), 1.0, true);
        assert_eq!((usual.chart, usual.list, usual.wide), (986.0, 1296.0, false));
    }

    #[test]
    fn nothing_overlaps_on_any_screen() {
        for width in [1500.0, 1920.0, 2580.0, 3840.0] {
            for friends in [false, true] {
                let layout = Layout::new(Vec2::new(width, 1080.0), 1.0, friends);
                assert!(layout.chart > 500.0, "{layout:?}");
                assert!(theme::EDGE + layout.chart < layout.list - OUT, "{layout:?}");
                assert!(layout.right <= width - home::EDGE, "{layout:?}");
            }
        }
    }
}
