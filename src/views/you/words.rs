//! What stands above the chart: which time it is about, the hours, and what else is known about them.
use super::{BELOW, CHART, Layout, OUT, fact, leave, root};
use crate::{
    parts::{Count, Flow, Paint, label, tag},
    state::App,
    theme,
    views::{Screen, Slide, home::fit},
    you::{self, Report, View},
};
use bevy::{
    prelude::*,
    text::{LetterSpacing, LineHeight},
};
use onlauncher_core::history::Period;

const BIG: f32 = 200.0;
const SMALL: f32 = 84.0;

/// A number and what it says.
type Fact = (String, String);

#[derive(Clone, PartialEq, Debug)]
struct Shown {
    view: View,
    visit: u32,
    title: String,
    /// In minutes, as nothing smaller is shown.
    minutes: u64,
    facts: Vec<Fact>,
    /// In place of the facts and the chart's colours.
    sentence: Option<&'static str>,
    /// Several games share the bars.
    several: bool,
    layout: Layout,
}

/// What the time is called. While counting began in it, that is worth more than its name.
fn title(report: &Report, view: View) -> String {
    match (report.since, view) {
        (Some(since), _) if since == report.today => "Since today".into(),
        (Some(since), _) => format!("Since {}", you::day(since, report.today)),
        (None, View::Week) => "This week".into(),
        (None, View::Year) => report.from.year.to_string(),
        (None, _) => you::month(report.from).into(),
    }
}

fn facts(report: &Report, view: View, wide: bool, saved: Option<String>) -> Vec<Fact> {
    let fact = |number: String, words: &str| (number, words.to_owned());
    let many =
        |count: usize, one: &str, more: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {more}") };
    if report.never {
        return vec![];
    }
    let mut facts = match report.days {
        // The longest session of a single day says little.
        0 | 1 if report.since.is_some() => vec![fact(many(report.games.len(), "game", "games"), "so far")],
        days => vec![fact(you::time(report.longest), "longest session"), fact(many(days, "day", "days"), "played")],
    };
    if report.seconds == 0 {
        facts.clear();
    }
    // Never drawn as days, since Steam does not say when it was.
    if let (Some(hours), true) = (report.steam, report.since.is_some()) {
        facts.push(fact(format!("{hours} h"), "on Steam before this"));
    }
    if let Some(before) = report.before.filter(|_| wide) {
        let (name, same) = match view.period() {
            Some(Period::Week) => ("last week".into(), "as last week".into()),
            Some(Period::Year) => ((report.from.year - 1).to_string(), format!("as in {}", report.from.year - 1)),
            _ => {
                let month = you::month(report.from.plus(-1));
                (month.to_owned(), format!("as in {month}"))
            }
        };
        facts.push(match report.seconds.abs_diff(before) / 3600 {
            0 => fact("About as much".into(), &same),
            hours if report.seconds > before => fact(format!("{hours} h more"), &format!("than {name}")),
            hours => fact(format!("{hours} h less"), &format!("than {name}")),
        });
    }
    facts.extend(saved.map(|money| fact(money, "saved in sales so far")));
    facts
}

/// The big number in pieces: figures, and the letters after them.
pub fn pieces(minutes: u64) -> Vec<(u32, &'static str)> {
    match (minutes / 60, minutes % 60) {
        (0, minutes @ 1..) => vec![(minutes as u32, "m")],
        (hours @ ..10, minutes @ 1..) => vec![(hours as u32, "h"), (minutes as u32, "m")],
        (hours, _) => vec![(hours as u32, "h")],
    }
}

/// Such as "4 h 10 m" in the largest letters there are. `count` lets it run up to that.
pub fn number(commands: &mut Commands, row: Entity, pieces: &[(u32, &'static str)], count: bool) {
    number_of(commands, row, pieces, count, [BIG, SMALL]);
}

/// The same with sizes of its own for figures and letters.
pub fn number_of(
    commands: &mut Commands,
    row: Entity,
    pieces: &[(u32, &'static str)],
    count: bool,
    [big, small]: [f32; 2],
) {
    for &(number, letter) in pieces {
        let tight = (LetterSpacing::Px(big * -0.05), LineHeight::RelativeToFont(0.95));
        // The unseen final number keeps the space, so that the letter stays put while it counts.
        let space = commands.spawn((Node::default(), Pickable::IGNORE, ChildOf(row))).id();
        let last = if count { Color::NONE } else { theme::WHITE };
        commands.spawn((label(number.to_string(), big, 800, last), ChildOf(space))).insert(tight);
        if count {
            // It ends where the final one does: some figures are wider, and must not run into the letter.
            let place = Node { position_type: PositionType::Absolute, right: px(0), top: px(0), ..default() };
            let running = (label("", big, 800, theme::WHITE), Count::new(number, ""), place, ChildOf(space));
            commands.spawn(running).insert(tight);
        }
        if letter.is_empty() {
            continue;
        }
        // On the same line as the number, whose letters stand a quarter of the difference in size higher.
        let margin = UiRect { left: px(8), right: px(22), bottom: px((big - small) * 0.125), ..default() };
        commands
            .spawn((label(letter, small, 800, theme::WHITE), Node { margin, ..default() }, ChildOf(row)))
            .insert(LineHeight::RelativeToFont(0.95));
    }
}

struct Group {
    shown: Shown,
    root: Entity,
    /// Everything that moves on its own, from top to bottom.
    parts: Vec<Entity>,
    /// Holds the colours of the bars, and the game named there.
    key: Entity,
    game: Option<String>,
}

#[derive(Default)]
pub struct Memory {
    group: Option<Group>,
    /// Groups on their way out, and the seconds they have left.
    old: Vec<(Entity, f32)>,
    /// The visit on which the hours were counted up.
    counted: u32,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    memory.old.retain_mut(|(root, left)| {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            commands.entity(*root).despawn();
        }
        *left > 0.0
    });
    let shown = app.you.report.as_ref().map(|report| Shown {
        view: app.you.view,
        visit: app.you.visits,
        title: title(report, app.you.view),
        minutes: if report.seconds > 0 { (report.seconds / 60).max(1) } else { 0 },
        facts: facts(report, app.you.view, layout.wide, app.saved()),
        sentence: report.never.then_some("Play something and it shows up here"),
        several: report.games.len() > 1,
        layout: *layout,
    });
    if let Some(group) = memory.group.take_if(|group| shown.as_ref() != Some(&group.shown)) {
        for (order, part) in group.parts.iter().enumerate() {
            leave(&mut flows, *part, order, Vec2::new(0.0, -40.0));
        }
        // From an earlier visit nothing is left to see.
        let earlier = shown.as_ref().is_some_and(|shown| shown.visit != group.shown.visit);
        memory.old.push((group.root, if earlier { 0.0 } else { 1.0 }));
    }
    let Some(shown) = shown else { return };
    if memory.group.is_none() {
        let Some(screen) = root(&screens) else { return };
        let count = std::mem::replace(&mut memory.counted, shown.visit) != shown.visit;
        memory.group = Some(spawn(&mut commands, screen, shown, count));
    }
    let Some(group) = &mut memory.group else { return };
    let game = app.you.item().map(|item| item.title.clone()).filter(|_| group.shown.several);
    if group.game != game {
        commands.entity(group.key).despawn_related::<Children>();
        if let Some(game) = &game {
            let (game, _) = fit(&crate::words::name(game), 620.0, &[(19.0, 1)]);
            let entries = [(game, theme::WHITE), ("Other games".into(), theme::WHITE.with_alpha(super::chart::OTHER))];
            for (words, color) in entries {
                let square =
                    Node { width: px(14), height: px(14), border_radius: BorderRadius::all(px(5)), ..default() };
                let entry = Node { column_gap: px(10), align_items: AlignItems::Center, ..default() };
                commands.spawn((entry, Pickable::IGNORE, ChildOf(group.key))).with_children(|entry| {
                    entry.spawn((square, BackgroundColor(Color::NONE), Paint(color), Pickable::IGNORE));
                    entry.spawn(label(words, 19.0, 600, theme::WHITE.with_alpha(0.8)));
                });
            }
        }
        group.game = game;
    }
}

fn spawn(commands: &mut Commands, screen: Entity, shown: Shown, count: bool) -> Group {
    let layout = shown.layout;
    let column = Node {
        position_type: PositionType::Absolute,
        left: px(theme::EDGE),
        bottom: px(BELOW + CHART),
        width: px(layout.list - OUT - 40.0 - theme::EDGE),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        ..default()
    };
    let root = commands.spawn((column, Pickable::IGNORE, ChildOf(screen))).id();
    let mut parts = vec![];
    let mut part = |commands: &mut Commands, node: Node| {
        // The words before need a moment to leave.
        let flow = Flow::arrive(parts.len() + 1, Vec2::new(0.0, 40.0));
        let part = commands.spawn((node, flow, Pickable::IGNORE, ChildOf(root))).id();
        parts.push(part);
        part
    };
    let head = part(commands, Node::default());
    commands.spawn((tag(shown.title.as_str(), 21.0, theme::WHITE, theme::OUTLINE), ChildOf(head)));

    let node = Node {
        margin: UiRect { left: px(-5), top: px(18), bottom: px(26), ..default() },
        align_items: AlignItems::FlexEnd,
        ..default()
    };
    let row = part(commands, node);
    number(commands, row, &pieces(shown.minutes), count);

    let facts =
        part(commands, Node { height: px(40), column_gap: px(36), align_items: AlignItems::Center, ..default() });
    for (number, words) in &shown.facts {
        fact(commands, facts, number, words);
    }
    if let Some(sentence) = shown.sentence {
        commands.spawn((label(sentence, 27.0, 500, theme::WHITE), ChildOf(facts)));
    }
    let margin = if shown.several { UiRect { top: px(34), bottom: px(62), ..default() } } else { px(45).vertical() };
    let height = px(if shown.several { 23 } else { 0 });
    let key = part(commands, Node { margin, height, column_gap: px(28), align_items: AlignItems::Center, ..default() });
    Group { shown, root, parts, key, game: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::history::{Date, History, Part, PlaySession};

    fn report(sessions: &[(&str, u64, u64)], today: Date) -> Report {
        let played = sessions.iter().map(|&(id, start, minutes)| PlaySession {
            id: id.into(),
            title: id.into(),
            parts: vec![Part { start, seconds: minutes * 60 }],
        });
        Report::new(&History::of(played), Period::Month, today)
    }

    #[test]
    fn minutes_are_only_shown_while_they_matter() {
        assert_eq!(pieces(0), [(0, "h")]);
        assert_eq!(pieces(40), [(40, "m")]);
        assert_eq!(pieces(100), [(1, "h"), (40, "m")]);
        assert_eq!((pieces(120), pieces(47 * 60 + 9)), (vec![(2, "h")], vec![(47, "h")]));
    }

    #[test]
    fn the_first_days_are_told_as_such() {
        // Noon in UTC on the 15th of January 2027.
        let start = 1_800_014_400;
        let today = Date::of_play(start);
        let first = Report { steam: Some(142), ..report(&[("a", start, 100)], today) };
        assert_eq!(title(&first, View::Month), "Since today");
        let said = [("1 game", "so far"), ("142 h", "on Steam before this")].map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(facts(&first, View::Month, true, None), said);
        let later = report(&[("a", start, 100), ("b", start + 3 * 86_400, 50)], today.plus(3));
        assert_eq!(title(&later, View::Month), format!("Since {} January", today.day));
        assert_eq!(facts(&later, View::Month, true, None)[1], ("2 days".into(), "played".into()));
        let never = report(&[], today);
        assert!(facts(&never, View::Month, true, None).is_empty());
        assert_eq!(title(&never, View::Month), "January");
    }

    #[test]
    fn a_month_is_compared_where_there_is_room() {
        let start = 1_800_014_400;
        let today = Date::of_play(start);
        let report =
            report(&[("a", start - 70 * 86_400, 60), ("a", start - 31 * 86_400, 120), ("a", start, 600)], today);
        let last = |wide| facts(&report, View::Month, wide, None).pop();
        assert_eq!(last(true), Some(("8 h more".into(), "than December".into())));
        assert_eq!(last(false), Some(("1 day".into(), "played".into())));
    }
}
