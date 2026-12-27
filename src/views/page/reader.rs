//! A page to read, over everything: a post about the game, or all about how it runs.
use super::{
    Motion, Nodes,
    shots::{RADIUS, SHAPE},
};
use crate::{
    backdrop::INSET,
    input::{Click, Scroll},
    motion::{Feel, ScrollView, Spring, Still, snap},
    parts::{Fade, Fit, Icon, Paint, Pose, Press, dark_pill, filling, icon, label, picture},
    state::{Action, App},
    theme::{self, text},
    words::name,
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::meta::Line;

const WIDTH: f32 = 900.0;
/// Above the first line and below the last one.
const ABOVE: f32 = 120.0;
const BELOW: f32 = 160.0;
/// How far the page comes from below.
const RISE: f32 = 90.0;
/// New lines in one frame. A page has far more than can be seen at first.
const AT_ONCE: usize = 4;
const SIZE: f32 = 27.0;

struct Open {
    root: Entity,
    page: Entity,
    lines: Vec<Line>,
    post: bool,
    made: usize,
    view: ScrollView,
    goal: f32,
}

#[derive(Default)]
pub struct Memory {
    open: Option<Open>,
    seen: Spring,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    scroll: Res<Scroll>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    sizes: Query<&ComputedNode>,
    mut app: ResMut<App>,
    mut looks: Query<(&mut Pose, &mut Fade)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let dt = time.delta_secs().min(0.05);
    let reading = motion.open && app.is_reading();
    if reading && memory.open.is_none() {
        let Some(words) = app.reading() else { return };
        let root = (filling(), BackgroundColor(Color::NONE), Paint(theme::GROUND), Pose::default(), Fade(0.0));
        let root = commands.spawn((root, Click(Action::Back), ChildOf(nodes.viewer))).id();
        let holder = Node { justify_content: JustifyContent::Center, align_items: AlignItems::FlexStart, ..filling() };
        let holder = commands.spawn((holder, Pickable::IGNORE, ChildOf(root))).id();
        let page = Node {
            width: px(WIDTH),
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            padding: UiRect::vertical(px(ABOVE)).with_bottom(px(BELOW)),
            ..default()
        };
        let page = commands.spawn((page, Pose::default(), Fade(1.0), Pickable::IGNORE, ChildOf(holder))).id();
        commands.entity(page).with_children(|page| {
            if let Some(path) = words.picture {
                let node = Node {
                    border_radius: BorderRadius::all(px(RADIUS)),
                    margin: px(44).bottom(),
                    align_self: AlignSelf::FlexStart,
                    flex_shrink: 0.0,
                    ..default()
                };
                let load = (WIDTH * motion.unit).ceil() as u32;
                page.spawn(picture(Some(path), load, Fit::Within(Vec2::new(WIDTH, WIDTH / SHAPE)), node));
            }
            let [above, title] =
                if words.post { [words.above, name(&words.title)] } else { [name(&words.above), words.title] };
            page.spawn(label(above, 23.0, 600, theme::MUTED));
            let title = (text(title, 52.0, 800, Color::NONE), LineHeight::RelativeToFont(1.12), Paint(theme::WHITE));
            page.spawn((title, Node { margin: UiRect::new(px(0), px(0), px(8), px(20)), ..default() }));
        });
        let close = Node {
            position_type: PositionType::Absolute,
            right: px(INSET + 46.0),
            top: px(INSET + 40.0),
            width: px(76),
            height: px(76),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        };
        commands.spawn((dark_pill(close), Press::default(), Click(Action::Back), ChildOf(root))).with_child(icon(
            Icon::Close,
            34.0,
            theme::WHITE,
        ));
        memory.seen = Spring::rest(0.0);
        let (lines, post) = (words.lines.into_owned(), words.post);
        memory.open = Some(Open { root, page, lines, post, made: 0, view: ScrollView::rest(0.0), goal: 0.0 });
        return;
    }
    let Some(open) = &mut memory.open else { return };
    memory.seen.follow(reading as u8 as f32, if reading { Feel::NORMAL } else { Feel::QUICK }, dt);
    let seen = memory.seen.at.clamp(0.0, 1.0);
    if !reading && seen < 0.004 {
        commands.entity(open.root).despawn();
        memory.open = None;
        return;
    }
    for at in (open.made..open.lines.len()).take(AT_ONCE) {
        write(&mut commands, open.page, &open.lines[at], at.checked_sub(1).map(|at| &open.lines[at]), open.post);
        open.made = at + 1;
    }

    let unit = motion.unit.max(0.01);
    let height = sizes.get(open.page).map_or(0.0, |node| node.size.y / unit);
    let end = (height - motion.room.0.y - 2.0 * INSET).max(0.0);
    let push = std::mem::take(&mut app.bypass_change_detection().page.more.push);
    if reading {
        // A held direction runs on smoothly.
        if push != 0.0 {
            open.goal = (open.goal + push).clamp(0.0, end);
        }
        if scroll.delta.y != 0.0 {
            open.view.scroll(scroll.delta.y, end);
            open.goal = open.view.at();
            open.view.stay(open.goal);
        }
    }
    open.view.follow(open.goal, still.feel(Feel::NORMAL), dt);
    let away = if still.0 { 0.0 } else { (1.0 - seen) * RISE };
    if let Ok((mut pose, _)) = looks.get_mut(open.page) {
        let at = Vec2::new(0.0, snap(away - open.view.at(), unit));
        if pose.at != at {
            pose.at = at;
        }
    }
    if let Ok((_, mut fade)) = looks.get_mut(open.root) {
        fade.set_if_neq(Fade(seen));
    }
}

fn write(commands: &mut Commands, page: Entity, line: &Line, before: Option<&Line>, post: bool) {
    let words = |words: &String, size, weight, color, height| {
        (
            text(if post { name(words) } else { words.clone() }, size, weight, Color::NONE),
            LineHeight::RelativeToFont(height),
            Paint(color),
        )
    };
    let soft = theme::WHITE.with_alpha(0.86);
    match line {
        Line::Heading(heading) => {
            let node = Node { margin: UiRect::new(px(0), px(0), px(34), px(6)), ..default() };
            commands.spawn((words(heading, 34.0, 700, theme::WHITE, 1.2), node, ChildOf(page)));
        }
        Line::Text(line) => {
            let node = Node { margin: px(14).top(), ..default() };
            commands.spawn((words(line, SIZE, 500, soft, 1.45), node, ChildOf(page)));
        }
        Line::Item(line) => {
            let first = !matches!(before, Some(Line::Item(_)));
            let row = Node { column_gap: px(18), margin: px(if first { 14 } else { 6 }).top(), ..default() };
            commands.spawn((row, Pickable::IGNORE, ChildOf(page))).with_children(|row| {
                let dot = Node {
                    width: px(7),
                    height: px(7),
                    margin: UiRect::new(px(4), px(0), px(16), px(0)),
                    border_radius: BorderRadius::MAX,
                    flex_shrink: 0.0,
                    ..default()
                };
                row.spawn((dot, BackgroundColor(Color::NONE), Paint(theme::MUTED), Pickable::IGNORE));
                let node = Node { flex_shrink: 1.0, ..default() };
                row.spawn((words(line, SIZE, 500, soft, 1.45), node));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{place::Room, setup},
        *,
    };
    use crate::{
        state::{Piece, more_tests},
        views::{
            Screen,
            parts::tests::{run, stage},
        },
        worker::Worker,
    };

    #[test]
    fn a_post_comes_over_everything_and_leaves_again() {
        let mut state = more_tests::page(Ok(2), 0);
        state.act(Action::Piece(Piece::News(0)), &Worker::default());
        let mut app = stage(state, Screen::Page);
        app.init_resource::<Still>()
            .insert_resource(Motion { open: true, unit: 1.0, room: Room(Vec2::new(2544.0, 1044.0)), ..default() })
            .add_systems(Startup, setup)
            .add_systems(Update, update);
        run(&mut app, 1.5);
        let viewer = app.world().resource::<Nodes>().viewer;
        let root = app.world().get::<Children>(viewer).unwrap()[0];
        assert!(app.world().get::<Fade>(root).unwrap().0 > 0.99);
        assert!(app.world_mut().query::<&Text>().iter(app.world()).any(|text| text.0 == "Post 0"));
        app.world_mut().resource_mut::<App>().act(Action::Back, &Worker::default());
        run(&mut app, 1.5);
        assert!(app.world().get_entity(root).is_err());
    }
}
