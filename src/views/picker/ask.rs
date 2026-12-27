//! The question: three lines with a word to change in each, and the button.
use super::{
    super::{Screen, differs, home},
    row,
};
use crate::{
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fade, Flow, Icon, Inside, Line, Paint, Pose, Press, Word, at, icon, label, main_button, pill},
    picker::{LINES, Step},
    state::{Action, App},
    theme,
};
use bevy::prelude::*;
use onlauncher_core::{Company, Mood, SpareTime};

const LEADS: [&str; LINES] = ["I have", "to play", "and want"];
/// Middle of the lines and of the button, on a screen that is 1080 high.
const MIDDLES: [f32; LINES + 1] = [332.0, 474.0, 616.0, 774.0];
const PILL: f32 = 112.0;
/// Between the first words of a line and the pill, and from its edge to the word in it.
const GAP: f32 = 26.0;
const PADDING: f32 = 44.0;
const EDGE: f32 = 2.5;
/// Letters of the lines, and what stays free in front of the covers.
const SIZES: [f32; 4] = [76.0, 66.0, 56.0, 50.0];
const FREE: f32 = 24.0;
/// Bold letters this large stand closer than the usual estimate.
const BOLD: f32 = 0.92;
/// Width of the signs that the word can be changed.
const SIGNS: f32 = 50.0;

struct Parts {
    rows: [Entity; LINES + 1],
    pills: [Entity; LINES],
    words: [Entity; LINES],
    signs: [Entity; LINES],
    button: Entity,
    count: Entity,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    lit: [Spring; LINES + 1],
    shown: Option<([&'static str; LINES], usize)>,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(Entity, &Screen)>,
    children: Query<&Children>,
    mut flows: Query<&mut Flow>,
    mut paints: Query<&mut Paint>,
    mut lines: Query<&mut Line>,
    mut fades: Query<&mut Fade>,
    mut words: Query<&mut Word>,
    mut nodes: Query<&mut Node>,
    mut buttons: Query<(&mut Pose, &mut Outline)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let picker = app.picker.as_ref().filter(|picker| picker.step == Step::Ask);
    let Some(picker) = picker else {
        if let Some(parts) = memory.parts.take() {
            for (order, row) in parts.rows.into_iter().enumerate() {
                if let Ok(mut flow) = flows.get_mut(row) {
                    flow.leave(order, Vec2::new(-120.0, 0.0));
                }
            }
        }
        *memory = default();
        return;
    };
    if memory.parts.is_none() {
        let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Picker) else { return };
        memory.parts = Some(spawn(&mut commands, screen, app.answer_words(), picker.count(), window.size() / scale.0));
        memory.lit[picker.line.min(LINES)] = Spring::rest(1.0);
    }
    let Some(parts) = &memory.parts else { return };
    if differs(&mut memory.shown, (app.answer_words(), picker.count())) {
        let count = fitting(picker.count());
        for (entity, now) in parts.words.iter().zip(app.answer_words()) {
            if let Ok(mut word) = words.get_mut(*entity)
                && word.now != now
            {
                word.now = now.into();
            }
        }
        if let Ok(mut word) = words.get_mut(parts.count) {
            word.now = count;
        }
    }
    for index in 0..LINES {
        let on = picker.line == index && !app.menu;
        memory.lit[index].follow(on as u8 as f32, still.feel(Feel::QUICK), dt);
        let light = memory.lit[index].at.clamp(0.0, 1.0);
        let pill = parts.pills[index];
        if let Ok(mut fill) = paints.get_mut(pill) {
            fill.set_if_neq(Paint(theme::WHITE.with_alpha(light)));
        }
        if let Ok(mut line) = lines.get_mut(pill) {
            line.set_if_neq(Line(theme::OUTLINE.with_alpha(0.7 + 0.3 * light)));
        }
        for part in children.iter_descendants(pill) {
            if let Ok(mut paint) = paints.get_mut(part) {
                paint.set_if_neq(Paint(theme::WHITE.mix(&theme::DARK, light)));
            }
        }
        let width = px((SIGNS * light).round());
        if let Ok(mut node) = nodes.get_mut(parts.signs[index])
            && node.width != width
        {
            node.width = width;
        }
        if let Ok(mut fade) = fades.get_mut(parts.signs[index]) {
            fade.set_if_neq(Fade(light));
        }
    }
    let on = picker.line == LINES && !app.menu;
    memory.lit[LINES].follow(on as u8 as f32, Feel::POP, dt);
    let light = memory.lit[LINES].at;
    let possible = if picker.count() == 0 { 0.4 } else { 1.0 };
    if let Ok((mut pose, mut ring)) = buttons.get_mut(parts.button) {
        let wanted = Pose { scale: Vec2::splat(1.0 + 0.04 * light), ..*pose };
        pose.set_if_neq(wanted);
        let color = theme::WHITE.with_alpha(light.clamp(0.0, 1.0) * possible);
        if ring.color != color {
            ring.color = color;
        }
    }
    if let Ok(mut fade) = fades.get_mut(parts.button) {
        fade.set_if_neq(Fade(possible));
    }
}

fn fitting(count: usize) -> String {
    match count {
        0 => "nothing fits".into(),
        1 => "only one fits".into(),
        count => format!("out of {count}"),
    }
}

/// Where the longest line ends that can be chosen, in the words that `say` finds.
fn end(size: f32, say: impl Fn(&str) -> String) -> f32 {
    let answers = [
        SpareTime::ALL.map(|one| one.label()).to_vec(),
        Company::ALL.map(|one| one.label()).to_vec(),
        Mood::ALL.map(|one| one.label()).to_vec(),
    ];
    let wide = |words: &str| home::wrapped(&say(words), size, f32::INFINITY).map_or(0.0, |(width, _)| width * BOLD);
    let lines =
        LEADS.iter().zip(&answers).map(|(lead, all)| wide(lead) + all.iter().map(|one| wide(one)).fold(0.0, f32::max));
    theme::EDGE + lines.fold(0.0, f32::max) + GAP + 2.0 * (PADDING * size / SIZES[0] + EDGE) + SIGNS
}

/// The largest letters that keep every line away from the covers, whatever the answers are.
fn fitting_size(width: f32, say: impl Fn(&str) -> String) -> f32 {
    let fits = |size: &f32| end(*size, &say) + FREE <= row::fan_from(width);
    SIZES.into_iter().find(fits).unwrap_or(SIZES[SIZES.len() - 1])
}

fn spawn(commands: &mut Commands, screen: Entity, answers: [&'static str; LINES], count: usize, room: Vec2) -> Parts {
    let size = fitting_size(room.x, crate::words::say);
    let share = size / SIZES[0];
    let rows = std::array::from_fn(|index| {
        let top = MIDDLES[index] / 1080.0 * room.y - PILL / 2.0;
        let node = Node {
            width: auto(),
            column_gap: px(GAP),
            align_items: AlignItems::Center,
            ..at(theme::EDGE, top, 0.0, PILL)
        };
        commands.spawn((node, Flow::arrive(index, Vec2::new(-90.0, 0.0)), Pickable::IGNORE, ChildOf(screen))).id()
    });
    let mut pills = [Entity::PLACEHOLDER; LINES];
    let (mut words, mut signs) = (pills, pills);
    for index in 0..LINES {
        commands.entity(rows[index]).with_child(label(LEADS[index], size, 800, theme::WHITE));
        let node = Node {
            height: px((PILL * share).round()),
            padding: px((PADDING * share).round()).horizontal(),
            border: px(EDGE).all(),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        };
        let shape = (pill(node, theme::WHITE.with_alpha(0.0)), BorderColor::all(Color::NONE), Line(theme::OUTLINE));
        pills[index] = commands.spawn((shape, Press::default(), Click(Action::Ask(index)), ChildOf(rows[index]))).id();
        words[index] = commands.spawn((Word::new(answers[index], size, 800), ChildOf(pills[index]))).id();
        let node = Node {
            width: px(0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: px(8),
            overflow: Overflow::clip(),
            ..default()
        };
        signs[index] = commands.spawn((node, Fade(0.0), Pickable::IGNORE, ChildOf(pills[index]))).id();
        for sign in [Icon::Higher, Icon::Lower] {
            commands.spawn(((icon(sign, 32.0, theme::DARK), Inside), ChildOf(signs[index])));
        }
    }
    let ring = Outline { width: px(3), offset: px(5), color: Color::NONE };
    let button = (main_button("Pick a game", Icon::Dice), ring, Fade(1.0), Click(Action::Play), ChildOf(rows[LINES]));
    let button = commands.spawn(button).id();
    let node = Node { margin: px(14).left(), ..default() };
    let count = commands.spawn((Word::new(fitting(count), 26.0, 600), node, ChildOf(rows[LINES]))).id();
    Parts { rows, pills, words, signs, button, count }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_line_reaches_the_covers_in_any_language() {
        for language in 0..6 {
            let say = |words: &str| crate::words::say_in(words, language);
            // From the narrowest screen on.
            for width in [1500.0, 1728.0, 1920.0, 2580.0] {
                let size = fitting_size(width, say);
                assert!(end(size, say) + FREE <= row::fan_from(width), "language {language} at {width}");
            }
        }
        assert_eq!(fitting_size(2580.0, str::to_owned), SIZES[0]);
    }
}
