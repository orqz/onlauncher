//! The game that was found: its logo, why it was chosen, and two others.
use super::super::{Screen, differs, home};
use crate::{
    art::Art,
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{
        Fit, Flow, Icon, Paint, Pose, Press, at, filling, label, light_up, main_button, picture, second_button, tag,
    },
    picker::Step,
    state::{Action, App},
    theme,
    worker::Worker,
};
use bevy::{prelude::*, text::LineHeight};

const LOGO: Vec2 = Vec2::new(620.0, 250.0);
const OTHER: Vec2 = Vec2::new(164.0, 246.0);
/// From the bottom of the screen to that of the buttons.
const BOTTOM: f32 = INSET + 64.0;
/// Seconds to wait for a logo before the title is written instead.
const PATIENCE: f32 = 0.8;

/// What is on screen.
#[derive(Clone, PartialEq)]
struct Found {
    game: String,
    /// Its logo is shown.
    logo: bool,
    installed: bool,
    others: Vec<String>,
}

#[derive(Default)]
pub struct Memory {
    shown: Option<Option<Found>>,
    parts: Vec<Entity>,
    /// Play, another one, and the other games.
    buttons: Vec<Entity>,
    lit: Vec<Spring>,
    waited: f32,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    (window, scale): (Single<&Window>, Res<UiScale>),
    app: Res<App>,
    worker: Res<Worker>,
    screens: Query<(Entity, &Screen)>,
    children: Query<&Children>,
    mut art: ResMut<Art>,
    mut flows: Query<&mut Flow>,
    mut paints: Query<&mut Paint>,
    mut buttons: Query<(&mut Pose, &mut Outline)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let picker = app.picker.as_ref();
    // The logo is asked for while the covers still run.
    let coming = picker.filter(|picker| picker.step == Step::Spin).and_then(|picker| picker.row.get(picker.stop));
    if let Some(logo) = coming.and_then(|&at| app.logo(app.games.get(at)?)) {
        art.get(&logo, 800, &worker);
    }
    let found = picker
        .filter(|picker| picker.step == Step::Result)
        .and_then(|picker| Some((picker, app.games.get(*picker.won().first()?)?)));
    let logo = found.and_then(|(_, game)| app.logo(game)).filter(|logo| !art.failed(logo));
    let there = logo.as_ref().is_some_and(|logo| art.get(logo, 800, &worker).is_some());
    memory.waited = if found.is_some() { memory.waited + dt } else { 0.0 };
    // Everything comes at once, so a logo that is almost here is worth a moment.
    let hold = logo.is_some() && !there && memory.waited < PATIENCE;
    let now = found.map(|(picker, game)| Found {
        game: game.id.clone(),
        logo: there,
        installed: picker.won().iter().all(|at| *at < app.installed),
        others: picker.others.iter().filter_map(|&at| Some(app.games.get(at)?.id.clone())).collect(),
    });
    let installed = now.as_ref().is_some_and(|now| now.installed);
    let kept = memory
        .shown
        .as_ref()
        .is_some_and(|shown| shown.as_ref().zip(now.as_ref()).is_some_and(|(a, b)| a.game == b.game));
    if (!hold || kept) && differs(&mut memory.shown, now) {
        for (order, part) in memory.parts.drain(..).enumerate() {
            if let Ok(mut flow) = flows.get_mut(part) {
                flow.leave(order.min(3), Vec2::new(0.0, 40.0));
            }
        }
        memory.buttons.clear();
        if let (Some((picker, game)), Some((screen, _))) =
            (found, screens.iter().find(|(_, screen)| **screen == Screen::Picker))
        {
            let count = picker.others.len() as f32;
            let width = (count * (OTHER.x + 24.0) - 24.0).max(200.0);
            // The other games stand at the right.
            let room = window.width() / scale.0 - 2.0 * theme::EDGE - if count > 0.0 { width + 40.0 } else { 0.0 };
            let node = Node {
                position_type: PositionType::Absolute,
                left: px(theme::EDGE),
                bottom: px(BOTTOM),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                ..default()
            };
            let column = commands.spawn((node, Flow::arrive(0, Vec2::ZERO), Pickable::IGNORE, ChildOf(screen))).id();
            memory.parts.push(column);
            let from = Vec2::new(0.0, 46.0);
            commands.spawn((
                tag(picker.tag.as_str(), 21.0, theme::WHITE, theme::OUTLINE),
                Flow::arrive(1, from),
                ChildOf(column),
            ));
            let around = Node { margin: UiRect::vertical(px(36)), align_items: AlignItems::FlexEnd, ..default() };
            let around = commands.spawn((around, Flow::arrive(2, from), Pickable::IGNORE, ChildOf(column))).id();
            match logo.filter(|_| there) {
                Some(logo) => {
                    _ = commands.spawn((picture(Some(logo), 800, Fit::Within(LOGO), Node::default()), ChildOf(around)))
                }
                None => {
                    let (words, size) = home::fit(
                        &crate::words::name(&game.title),
                        room.min(900.0),
                        &[(84.0, 1), (66.0, 2), (52.0, 3)],
                    );
                    commands.spawn((theme::text(words, size, 800, Color::NONE), Paint(theme::WHITE), ChildOf(around)));
                }
            }
            for (index, reason) in picker.reasons.iter().take(2).enumerate() {
                let (words, size) = home::fit(reason, room, &[(40.0, 1), (32.0, 2)]);
                let words = theme::text(words, size, if index == 0 { 700 } else { 500 }, Color::NONE);
                let node = Node { max_width: px(room), ..default() };
                let look = (LineHeight::RelativeToFont(1.2), Paint(theme::WHITE), node);
                commands.spawn((words, look, Flow::arrive(3 + index, from), ChildOf(column)));
            }
            let row = Node { margin: px(38).top(), column_gap: px(28), align_items: AlignItems::Center, ..default() };
            let row = commands.spawn((row, Flow::arrive(5, from), Pickable::IGNORE, ChildOf(column))).id();
            let ring = || Outline { width: px(3), offset: px(5), color: Color::NONE };
            let play = if installed { "Play" } else { "Install" };
            let play =
                commands.spawn((main_button(play, Icon::Play), ring(), Click(Action::Ask(0)), ChildOf(row))).id();
            let again =
                commands.spawn((second_button("Another one", Icon::Again), Click(Action::Ask(1)), ChildOf(row))).id();
            memory.buttons = vec![play, again];

            if count > 0.0 {
                let place = Node {
                    right: px(theme::EDGE),
                    left: auto(),
                    top: auto(),
                    bottom: px(BOTTOM),
                    ..at(0.0, 0.0, width, OTHER.y + 50.0)
                };
                let around = commands.spawn((place, Flow::arrive(6, from), Pickable::IGNORE, ChildOf(screen))).id();
                memory.parts.push(around);
                commands
                    .entity(around)
                    .with_child((label("Or one of these", 23.0, 600, theme::WHITE), at(0.0, 0.0, 200.0, 30.0)));
                for (index, &other) in picker.others.iter().enumerate() {
                    let Some(other) = app.games.get(other) else { continue };
                    let round = || BorderRadius::all(px(20));
                    let node =
                        Node { border_radius: round(), ..at(index as f32 * (OTHER.x + 24.0), 50.0, OTHER.x, OTHER.y) };
                    let card = (
                        node,
                        BackgroundColor(Color::NONE),
                        Paint(Color::srgb(0.086, 0.086, 0.106)),
                        Pose::default(),
                        Press::default(),
                    );
                    let card = commands.spawn((card, ring(), Click(Action::Ask(2 + index)), ChildOf(around))).id();
                    if app.cover(other).is_none() {
                        let (words, size) =
                            home::fit(&crate::words::name(&other.title), OTHER.x - 28.0, &[(22.0, 4), (18.0, 6)]);
                        let node = Node {
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            padding: px(14).all(),
                            ..filling()
                        };
                        let words = (
                            theme::text(words, size, 700, Color::NONE),
                            TextLayout::justify(Justify::Center),
                            Paint(theme::SOFT),
                        );
                        commands.spawn((node, Pickable::IGNORE, ChildOf(card))).with_child(words);
                    }
                    let node = Node { border_radius: round(), ..filling() };
                    commands.spawn((picture(app.cover(other), 320, Fit::Cover(2.0 / 3.0), node), ChildOf(card)));
                    memory.buttons.push(card);
                }
            }
            memory.lit = vec![Spring::rest(0.0); memory.buttons.len()];
        }
    }
    let Some((picker, _)) = found else { return };
    for (index, (&button, lit)) in memory.buttons.iter().zip(&mut memory.lit).enumerate() {
        lit.follow((picker.at == index && !app.menu) as u8 as f32, still.feel(Feel::POP), dt);
        let light = lit.at.clamp(0.0, 1.0);
        if index == 1 {
            light_up(button, light, &mut paints, &children);
        } else if let Ok((mut pose, mut ring)) = buttons.get_mut(button) {
            let wanted = Pose { scale: Vec2::splat(1.0 + 0.05 * lit.at), ..*pose };
            pose.set_if_neq(wanted);
            let color = theme::WHITE.with_alpha(light);
            if ring.color != color {
                ring.color = color;
            }
        }
    }
}
