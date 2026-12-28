//! You: the hours of a week, month or year with their games, and the shelves. The content comes from `crate::you`.
mod bar;
mod chart;
mod faces;
mod list;
mod shelf;
mod words;
mod year;

use super::{Draw, Screen, Slide, home, unit};
use crate::{
    backdrop::{INSET, Stage},
    motion::{Feel, Spring, passed},
    parts::label,
    state::App,
    theme,
    views::{drawn, list::OUT},
};
use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
};
pub use words::{number, number_of, pieces};

/// Height of the chart, and the distance of its bottom from that of the screen. The days are written below it.
const CHART: f32 = 200.0;
const BELOW: f32 = INSET + 100.0;
/// Width of the list of games, without the part of the selected one that stands out.
const LIST: f32 = 410.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>()
        .add_systems(Update, systems().in_set(Draw).after(super::switch).run_if(drawn(Screen::You)));
}

fn systems() -> ScheduleConfigs<ScheduleSystem> {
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
}

/// The positions of all parts, in layout units from the top left of the screen.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    /// The right end of the content. The faces of friends are beyond it.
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

    /// Width from the left edge to the end of the content.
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
        // Covers need less of it than white bars and small text.
        let dark = if app.you.is_shelf() { 1.15 } else { 1.35 };
        shade.follow(dark, Feel::NORMAL, passed(&time));
        stage.shade = stage.shade.max(shade.at * slide.seen());
    }
}

fn root(screens: &Query<(Entity, &Screen, &Slide)>) -> Option<Entity> {
    screens.iter().find(|(_, screen, _)| **screen == Screen::You).map(|(root, ..)| root)
}

/// A number or a word, and its label. Both are on the same line, which `AlignItems::Baseline` gets wrong here.
pub fn fact(commands: &mut Commands, row: Entity, number: &str, words: &str) {
    let node = Node { column_gap: px(9), align_items: AlignItems::FlexEnd, flex_shrink: 0.0, ..default() };
    let lifted = Node { margin: px((32.0 - 23.0) * 0.25).bottom(), ..default() };
    commands.spawn((node, Pickable::IGNORE, ChildOf(row))).with_children(|fact| {
        fact.spawn(label(number, 32.0, 700, theme::WHITE));
        fact.spawn((label(words, 23.0, 500, theme::SOFT), lifted));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backdrop::Glass,
        friends::Friends,
        input::Click,
        parts::{Pose, Stars},
        state::{Action, Tab},
        views::testing::{run, stage},
        worker::Worker,
        you::View,
    };

    /// The whole screen without a window, with all of its parts.
    fn screen() -> bevy::app::App {
        let mut app = stage(crate::you::tests::app(), Screen::You);
        app.init_resource::<crate::aside::Trip>()
            .init_resource::<Glass>()
            .init_resource::<Stage>()
            .init_resource::<Friends>()
            .init_resource::<Layout>()
            .add_plugins(crate::parts::plugin)
            .add_systems(Update, systems());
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
    fn days_that_join_a_month_are_removed() {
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
