//! Typing a key: what it is, where to get it, and a line to type it in.
use super::{
    LATER,
    place::{Layout, PAD},
    row::{GREY, HALF, centered, lines},
};
use crate::words::say;
use crate::{
    input::Click,
    motion::Still,
    parts::{Fade, Flow, Paint, Pose, Press, at, label, pill},
    settings::{Ask, Field, Service, Spot, Stop},
    state::{Action, App},
    theme,
};
use bevy::prelude::*;

/// More letters than this do not fit, so the first ones go.
const ROOM: usize = 46;

#[derive(Component)]
pub struct Typed {
    dark: bool,
}
#[derive(Component)]
pub struct Caret;
#[derive(Component)]
pub struct Problem;

fn name(service: Service) -> &'static str {
    match service {
        Service::Steam => "Steam friends",
        Service::Beat => "How long to beat",
        Service::KeySites => "Key site prices",
        Service::Stores => "More stores",
    }
}

/// The words above the line.
pub fn head(commands: &mut Commands, panel: Entity, layout: &Layout, field: &Field, from: Vec2) {
    let Ask { title, hint, .. } = field.ask();
    let place = at(PAD, 0.0, layout.panel.y - PAD * 2.0, 200.0);
    commands.spawn((place, Flow::arrive(LATER, from), Pickable::IGNORE, ChildOf(panel))).with_children(|head| {
        let step = match field.steps() {
            1 => name(field.service).to_owned(),
            steps => format!("{}, step {} of {steps}", name(field.service), field.step + 1),
        };
        head.spawn((at(16.0, 34.0, 600.0, 26.0), Pickable::IGNORE)).with_child(label(step, 20.0, 600, theme::MUTED));
        head.spawn((at(16.0, 62.0, 700.0, 44.0), Pickable::IGNORE)).with_child(label(*title, 34.0, 700, theme::WHITE));
        head.spawn((at(16.0, 116.0, layout.panel.y - PAD * 2.0 - 32.0, 80.0), Pickable::IGNORE)).with_child(lines(
            hint,
            21.0,
            theme::MUTED,
        ));
    });
}

pub fn problem(commands: &mut Commands, panel: Entity, from: Vec2) {
    let place = at(PAD + 16.0, 304.0, 600.0, 28.0);
    commands
        .spawn((place, Flow::arrive(LATER + 1, from), Pickable::IGNORE, ChildOf(panel)))
        .with_child((label("", 20.0, 600, theme::BAD), Problem));
}

/// The line, or one of the buttons below it.
pub fn stop(
    commands: &mut Commands,
    parent: Entity,
    layout: &Layout,
    field: &Field,
    stop: Stop,
    dark: bool,
    from: Vec2,
) -> Entity {
    let place = layout.stop(stop);
    let mut node = centered(at(place.min.x, place.min.y, place.width(), place.height()));
    node.border_radius = BorderRadius::all(px(32));
    let words = match stop {
        Stop::Text => "",
        Stop::Page => field.ask().open,
        Stop::Paste => "Paste",
        Stop::Done if field.last() => "Connect",
        Stop::Done => "Next",
    };
    let ink = if dark { theme::DARK } else { theme::WHITE };
    let back = if dark { theme::WHITE } else { HALF };
    if stop == Stop::Text {
        node.justify_content = JustifyContent::FlexStart;
        node.padding = px(30).horizontal();
        node.column_gap = px(3);
        node.overflow = Overflow::clip();
    }
    let order = LATER + 1 + stop as usize;
    let mut part = commands.spawn((
        node,
        BackgroundColor(Color::NONE),
        Paint(back),
        Pose::default(),
        Press::default(),
        Flow::arrive(order, from),
        ChildOf(parent),
    ));
    if dark {
        part.insert(Pickable::IGNORE);
    } else {
        part.insert(Click(Action::Set(Spot::Stop(stop))));
    }
    if stop == Stop::Text {
        part.with_children(|line| {
            line.spawn((label("", 27.0, 600, ink), Typed { dark }));
            let caret = Node { width: px(3), height: px(36), flex_shrink: 0.0, ..default() };
            line.spawn((pill(caret, ink), Caret, Fade::default(), Pickable::IGNORE));
        });
    } else {
        part.with_child(label(words, 24.0, 700, ink));
    }
    part.id()
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    mut typed: Query<(&Typed, &mut Text, &mut Paint)>,
    mut problems: Query<&mut Text, (With<Problem>, Without<Typed>)>,
    mut carets: Query<&mut Fade, With<Caret>>,
    mut since: Local<(usize, f32)>,
) {
    let Some(field) = &app.settings.field else { return };
    let shown = field.shown();
    let count = shown.chars().count();
    since.1 = if since.0 == count { since.1 + time.delta_secs() } else { 0.0 };
    since.0 = count;
    let words = match count {
        0 => say("Type or paste it here"),
        1..=ROOM => shown,
        _ => shown.chars().skip(count - ROOM).collect(),
    };
    for (Typed { dark }, mut text, mut paint) in &mut typed {
        if text.0 != words {
            text.0.clone_from(&words);
        }
        paint.set_if_neq(Paint(match (count, dark) {
            (0, true) => GREY.with_alpha(0.8),
            (0, false) => theme::FAINT,
            (_, true) => theme::DARK,
            (_, false) => theme::WHITE,
        }));
    }
    let problem = say(field.problem.unwrap_or_default());
    for mut text in &mut problems {
        if text.0 != problem {
            text.0.clone_from(&problem);
        }
    }
    // Breathes while nothing is typed.
    let wave = 0.5 + 0.5 * (since.1 * 5.0).cos();
    let seen = if field.stop != Stop::Text || count == 0 {
        0.0
    } else if still.0 {
        1.0
    } else {
        wave
    };
    for mut fade in &mut carets {
        fade.set_if_neq(Fade(seen));
    }
}
