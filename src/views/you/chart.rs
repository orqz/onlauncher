//! The chart: a bar for every day, or every month of a year. The white part at the bottom belongs to the selected game.
//!
//! Bars of another period grow out of those that were there: a month splits into its days, and days join into a month.
use super::{BELOW, CHART, Layout, fade, leave, root};
use crate::{
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fade, Flow, Paint, Pose, at, label, pill},
    state::{Action, App},
    theme,
    views::{Screen, Slide, home},
    you::{self, Report, View},
};
use bevy::prelude::*;
use onlauncher_core::history::Date;

/// How white the part of all other games is. Colours are mixed as light, so this looks like 0.36 in a drawing.
pub const OTHER: f32 = 0.17;
/// The space between two bars, compared to the way from one to the next.
const GAP: f32 = 0.34;
/// Between the two parts of a bar.
const SPLIT: f32 = 3.0;
const LEAST: f32 = 8.0;
const DOT: f32 = 8.0;
/// Seconds between one bar and the next.
const STEP: f32 = 0.012;
const NOTE: f32 = 180.0;
/// How much is seen of the other days while one of them is in focus.
const DIMMED: f32 = 0.5;

struct Bar {
    from: Date,
    /// The day after its last one.
    to: Date,
    root: Entity,
    /// The selected game's part, and that of the others.
    parts: [Entity; 2],
    /// Its place now, and the one it belongs to.
    x: Spring,
    goal: f32,
    width: Spring,
    heights: [Spring; 2],
    seen: Spring,
    wait: f32,
}

impl Bar {
    fn follow(&mut self, width: f32, heights: [f32; 2], feel: Feel, dt: f32) {
        self.x.follow(self.goal, feel, dt);
        self.width.follow(width, feel, dt);
        for (height, goal) in self.heights.iter_mut().zip(heights) {
            height.follow(goal, feel, dt);
        }
    }

    fn draw(&self, commands: &mut Commands, poses: &mut Query<&mut Pose>, nodes: &mut Query<&mut Node>) {
        home::put(commands, poses, self.root, Vec2::new(self.x.at, 0.0), Vec2::ONE);
        let [own, other] = self.heights.map(|height| height.at.max(0.0));
        let split = SPLIT * (own.min(other) / LEAST).min(1.0);
        for (part, (bottom, height)) in self.parts.into_iter().zip([(0.0, own), (own + split, other)]) {
            let Ok(mut node) = nodes.get_mut(part) else { continue };
            let wanted = (px(self.width.at), px(height), px(bottom));
            if (node.width, node.height, node.bottom) != wanted {
                (node.width, node.height, node.bottom) = wanted;
            }
        }
    }
}

/// The days of a month on their way together. Its own bar takes their place when they have met.
struct Joining {
    into: usize,
    bars: Vec<Bar>,
}

struct Note {
    root: Entity,
    text: Entity,
    words: String,
    x: Spring,
    y: Spring,
}

/// What the bars were made for.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    view: View,
    from: Date,
    now: usize,
    /// On how many days something was played. The others have a dot.
    days: usize,
    layout: Layout,
    visit: u32,
}

#[derive(Default)]
pub struct Memory {
    root: Option<Entity>,
    shown: Option<Shown>,
    bars: Vec<Bar>,
    joining: Option<Joining>,
    /// Width of a bar.
    wide: f32,
    note: Option<Note>,
}

/// From one bar to the next, and the width of one.
fn measures(width: f32, count: usize) -> (f32, f32) {
    let step = width / (count as f32 - GAP).max(1.0 - GAP);
    (step, step * (1.0 - GAP))
}

/// How high the two parts of a bar are when `most` fills the chart.
fn heights(own: u64, all: u64, most: u64) -> [f32; 2] {
    let high = |seconds: u64| seconds as f32 / most.max(1) as f32 * CHART;
    let other = all.saturating_sub(own);
    let split = if own > 0 && other > 0 { SPLIT } else { 0.0 };
    [if own > 0 { high(own).max(LEAST) } else { 0.0 }, if other > 0 { (high(other) - split).max(LEAST) } else { 0.0 }]
}

/// What stands below the bars: today, and enough others to count from.
fn labels(report: &Report, view: View) -> Vec<(usize, String)> {
    let columns = report.columns.iter().enumerate();
    match view {
        View::Year => columns.map(|(at, column)| (at, you::month(column.from).chars().take(3).collect())).collect(),
        View::Week => columns
            .map(|(at, column)| (at, if at == report.now { "Today".into() } else { you::weekday(column.from).into() }))
            .collect(),
        _ => columns
            .filter_map(|(at, column)| match column.from.day {
                _ if at == report.now => Some((at, "Today".into())),
                // Next to "Today" there is no room.
                day @ (1 | 7 | 14 | 21) if at.abs_diff(report.now) > 1 => Some((at, day.to_string())),
                _ => None,
            })
            .collect(),
    }
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut nodes: Query<&mut Node>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut texts: Query<&mut Text>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let you = &app.you;
    let Some(report) = &you.report else {
        if let Some(root) = memory.root.take() {
            leave(&mut flows, root, 0, Vec2::new(0.0, 40.0));
        }
        *memory = default();
        return;
    };
    let shown = Shown {
        view: you.view,
        from: report.from,
        now: report.now,
        days: report.days,
        layout: *layout,
        visit: you.visits,
    };
    if memory.shown != Some(shown) {
        let Some(screen) = root(&screens) else { return };
        let same_visit = memory.shown.is_some_and(|old| old.visit == shown.visit && old.layout == shown.layout);
        if let Some(old) = memory.root.take() {
            // The new bars start as the old ones, so nothing is missing for a moment.
            commands.entity(old).despawn();
        }
        let mut old = std::mem::take(&mut memory.bars);
        if let Some(joining) = memory.joining.take() {
            old.splice(joining.into..=joining.into, joining.bars);
        }
        if !same_visit || still.0 {
            old.clear();
        }
        spawn(&mut commands, memory, screen, report, you.view, &layout, &old);
        memory.shown = Some(shown);
    }

    let most = report.columns.iter().map(|column| column.seconds).max().unwrap_or(0);
    let id = you.item().map_or("", |item| item.id.as_str());
    for (at, (bar, column)) in memory.bars.iter_mut().zip(&report.columns).enumerate() {
        bar.wait -= dt;
        let feel = still.feel(Feel::NORMAL);
        let goals = heights(column.of(id), column.seconds, most);
        if let Some(joining) = memory.joining.take_if(|joining| joining.into == at) {
            let width = memory.wide / joining.bars.len() as f32;
            let mut joining = joining;
            for part in &mut joining.bars {
                part.follow(width, goals, feel, dt);
                part.draw(&mut commands, &mut poses, &mut nodes);
            }
            let met = joining.bars.iter().all(|part| {
                let high = part.heights.iter().zip(goals).all(|(height, goal)| (height.at - goal).abs() < 0.5);
                high && (part.x.at - part.goal).abs() < 0.3
            });
            if met {
                bar.heights = goals.map(Spring::rest);
                joining.bars.iter().for_each(|part| commands.entity(part.root).despawn());
            } else {
                memory.joining = Some(joining);
            }
        } else if bar.wait <= 0.0 {
            bar.follow(memory.wide, goals, feel, dt);
        }
        let seen = if you.day.is_some_and(|day| day != at) { DIMMED } else { 1.0 };
        bar.seen.follow(seen, Feel::QUICK, dt);
        fade(&mut commands, &mut fades, bar.root, bar.seen.at.clamp(0.0, 1.0));
        bar.draw(&mut commands, &mut poses, &mut nodes);
    }

    // The number belongs to the day in focus, or to the best one.
    let Some(root) = memory.root else { return };
    let noted = you.day.or(report.best()).and_then(|at| Some((memory.bars.get(at)?, report.columns.get(at)?)));
    let Some((bar, column)) = noted else {
        if let Some(note) = memory.note.take() {
            commands.entity(note.root).despawn();
        }
        return;
    };
    let words = you::time(column.seconds);
    let joined = memory.joining.as_ref().filter(|joining| joining.bars[0].goal == bar.goal);
    let shown = joined.map_or(bar, |joining| &joining.bars[0]);
    let high = shown.heights.iter().map(|height| height.at).sum::<f32>().max(DOT);
    let x = bar.goal + memory.wide / 2.0 - NOTE / 2.0;
    let note = memory.note.get_or_insert_with(|| {
        let node = Node { justify_content: JustifyContent::Center, ..at(0.0, 0.0, NOTE, 26.0) };
        let node = Node { top: auto(), bottom: px(10), ..node };
        let root = commands.spawn((node, Flow::arrive(6, Vec2::ZERO), Pickable::IGNORE, ChildOf(root))).id();
        let text = commands.spawn((label(words.as_str(), 21.0, 700, theme::WHITE), ChildOf(root))).id();
        Note { root, text, words: words.clone(), x: Spring::rest(x), y: Spring::rest(high) }
    });
    if note.words != words
        && let Ok(mut text) = texts.get_mut(note.text)
    {
        text.0 = crate::words::say(&words);
        note.words = words;
    }
    note.x.follow(x, still.feel(Feel::QUICK), dt);
    // It stays on a bar that grows, and glides from one bar to the next.
    note.y.follow(high, still.feel(Feel::from(30.0)), dt);
    home::put(&mut commands, &mut poses, note.root, Vec2::new(note.x.at, -note.y.at), Vec2::ONE);
}

fn spawn(
    commands: &mut Commands,
    memory: &mut Memory,
    screen: Entity,
    report: &Report,
    view: View,
    layout: &Layout,
    old: &[Bar],
) {
    let count = report.columns.len();
    let (step, wide) = measures(layout.chart, count);
    let top = layout.screen.y - BELOW - CHART;
    let flow = if old.is_empty() { Flow::arrive(0, Vec2::ZERO) } else { Flow::here() };
    let root =
        commands.spawn((at(theme::EDGE, top, layout.chart, CHART), flow, Pickable::IGNORE, ChildOf(screen))).id();
    (memory.root, memory.wide, memory.note) = (Some(root), wide, None);
    let days: Vec<_> =
        report.columns.iter().enumerate().map(|(at, column)| (column.from, end(report, view, at))).collect();
    for (at, column) in report.columns.iter().enumerate() {
        let goal = at as f32 * step;
        let mut bar = Bar {
            from: column.from,
            to: days[at].1,
            root,
            parts: [root; 2],
            x: Spring::rest(goal),
            goal,
            width: Spring::rest(wide),
            heights: [Spring::rest(0.0); 2],
            seen: Spring::rest(1.0),
            wait: at as f32 * STEP,
        };
        let before: Vec<&Bar> = old.iter().filter(|old| shares(old, days[at])).collect();
        match before[..] {
            [] => {}
            [before] => {
                // Every day starts as its own slice of the month.
                let slices = days.iter().filter(|days| shares(before, **days)).count();
                let slice = days[..at].iter().filter(|days| shares(before, **days)).count();
                let (x, width) = sliced(before.x.at, before.width.at, slice, slices);
                (bar.x, bar.width) = (Spring::rest(x), Spring::rest(width));
                bar.heights = before.heights.map(|height| Spring::rest(height.at));
                bar.wait = 0.0;
            }
            _ => {
                let bars = before.iter().enumerate().map(|(slice, old)| {
                    let (goal, _) = sliced(goal, wide, slice, before.len());
                    let place = Pose::at(old.x.at, 0.0);
                    let holder = self::at(0.0, 0.0, wide, CHART);
                    let holder = commands.spawn((holder, place, Pickable::IGNORE, ChildOf(root))).id();
                    let [own, other] = old.heights.map(|height| Spring::rest(height.at));
                    Bar {
                        from: old.from,
                        to: old.to,
                        root: holder,
                        parts: pieces(commands, holder, 3.0),
                        x: Spring::rest(old.x.at),
                        goal,
                        width: Spring::rest(old.width.at),
                        heights: [own, other],
                        seen: Spring::rest(1.0),
                        wait: 0.0,
                    }
                });
                memory.joining = Some(Joining { into: at, bars: bars.collect() });
            }
        }
        // It reaches from the middle of one gap to the next, and a little over the chart and the words below.
        let area = self::at(-(step - wide) / 2.0, -40.0, step, CHART + 78.0);
        let holder = self::at(0.0, 0.0, wide, CHART);
        bar.root = commands.spawn((holder, Pose::at(bar.x.at, 0.0), Fade(1.0), Pickable::IGNORE, ChildOf(root))).id();
        if !column.coming {
            commands.spawn((area, Click(Action::Day(at)), ChildOf(bar.root)));
        }
        if column.seconds == 0 {
            let node = Node { top: auto(), bottom: px(0), ..self::at((wide - DOT) / 2.0, 0.0, DOT, DOT) };
            let color = theme::WHITE.with_alpha(if column.coming { 0.08 } else { 0.24 });
            commands.spawn((pill(node, color), Pickable::IGNORE, ChildOf(bar.root)));
        }
        bar.parts = pieces(commands, bar.root, (wide / 2.6).min(12.0));
        memory.bars.push(bar);
    }
    for (at, words) in labels(report, view) {
        let middle = at as f32 * step + wide / 2.0;
        let node =
            Node { justify_content: JustifyContent::Center, ..self::at(middle - 60.0, CHART + 15.0, 120.0, 23.0) };
        let words = label(words, 19.0, 600, theme::WHITE.with_alpha(0.72));
        commands.spawn((node, Flow::arrive(2, Vec2::ZERO), Pickable::IGNORE, ChildOf(root))).with_child(words);
    }
}

/// The selected game's part of a bar, and that of the others.
fn pieces(commands: &mut Commands, bar: Entity, radius: f32) -> [Entity; 2] {
    [theme::WHITE, theme::WHITE.with_alpha(OTHER)].map(|color| {
        let radius = BorderRadius::all(px(radius));
        let node = Node { top: auto(), bottom: px(0), border_radius: radius, ..at(0.0, 0.0, 0.0, 0.0) };
        commands.spawn((node, BackgroundColor(Color::NONE), Paint(color), Pickable::IGNORE, ChildOf(bar))).id()
    })
}

/// The day after the last one of a column.
fn end(report: &Report, view: View, at: usize) -> Date {
    let next = report.columns.get(at + 1).map(|next| next.from);
    next.unwrap_or(report.columns[at].from.plus(if view == View::Year { 31 } else { 1 }))
}

fn shares(bar: &Bar, (from, to): (Date, Date)) -> bool {
    bar.from < to && from < bar.to
}

/// Left edge and width of one of `count` equal slices.
fn sliced(x: f32, width: f32, slice: usize, count: usize) -> (f32, f32) {
    let width = width / count.max(1) as f32;
    (x + slice as f32 * width, width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::history::{History, Period};

    #[test]
    fn bars_fill_the_chart_from_edge_to_edge() {
        for count in [7, 12, 31] {
            let (step, wide) = measures(1330.0, count);
            assert!(((count - 1) as f32 * step + wide - 1330.0).abs() < 0.01);
        }
    }

    #[test]
    fn both_parts_of_a_bar_can_be_seen() {
        assert_eq!(heights(0, 0, 100), [0.0, 0.0]);
        assert_eq!(heights(50, 100, 100), [100.0, 97.0]);
        assert_eq!(heights(100, 100, 100), [200.0, 0.0]);
        assert_eq!(heights(1, 100, 100)[0], LEAST);
        assert_eq!(heights(99, 100, 100)[1], LEAST);
    }

    #[test]
    fn words_below_the_bars_never_touch() {
        for day in 1..=31 {
            let report = Report::new(&History::default(), Period::Month, Date { year: 2026, month: 12, day });
            let labels = labels(&report, View::Month);
            assert!(labels.iter().any(|(at, words)| *at == report.now && words == "Today"));
            assert!(labels.windows(2).all(|two| two[1].0 - two[0].0 > 1), "{labels:?}");
        }
    }

    #[test]
    fn the_last_column_ends_as_well() {
        let report = |period| Report::new(&History::default(), period, Date { year: 2026, month: 12, day: 26 });
        let after = Date { year: 2027, month: 1, day: 1 };
        assert_eq!(end(&report(Period::Year), View::Year, 11), after);
        assert_eq!(end(&report(Period::Month), View::Month, 30), after);
        assert_eq!(end(&report(Period::Month), View::Month, 0), Date { year: 2026, month: 12, day: 2 });
    }

    #[test]
    fn slices_cover_a_bar_without_overlapping() {
        assert_eq!(sliced(10.0, 60.0, 0, 3), (10.0, 20.0));
        assert_eq!(sliced(10.0, 60.0, 2, 3), (50.0, 20.0));
        assert_eq!(sliced(10.0, 60.0, 0, 1), (10.0, 60.0));
    }
}
