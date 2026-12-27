//! The pages of `sheet.rs`: a board in the middle of a dark screen, and the test of the controller.
use super::Draw;
use crate::{
    backdrop::Boot,
    input::HELD_TO_LEAVE,
    lock::CODE,
    motion::{Feel, Spring, Still},
    parts::{
        Fade, Icon, Paint, Pose, at,
        board::{self, Board, Card, End, Face, Head, How, Items, Row, Touched},
        filling, icon, label, pill,
        prompt::{Prompt, prompt},
    },
    settings::{Control, title},
    sheet::{Line, Page},
    state::{Action, App},
    theme,
    worker::Worker,
};
use bevy::prelude::*;
use onlauncher_core::pad::{self, Place};

const DARK: Color = Color::srgba(0.027, 0.027, 0.039, 0.97);

#[derive(Component)]
struct Sheet;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, touch.before(Draw))
        .add_systems(Update, (sheet, light_up).chain().in_set(Draw).run_if(|boot: Res<Boot>| boot.ready()));
}

fn touch(
    mut touched: MessageReader<Touched>,
    boards: Query<(), With<Sheet>>,
    worker: Res<Worker>,
    mut app: ResMut<App>,
) {
    for touch in touched.read().filter(|touch| touch.how == How::Click && boards.contains(touch.board)) {
        if app.sheet.is_some() {
            app.gamepad = false;
            app.act(Action::Row(touch.id as usize), &worker);
        }
    }
}

#[derive(Default)]
struct Shown {
    root: Option<Entity>,
    /// The board of a page, or the test.
    inside: Option<Entity>,
    page: Option<Page>,
    seen: Spring,
}

fn sheet(
    app: Res<App>,
    time: Res<Time>,
    still: Res<Still>,
    mut fades: Query<&mut Fade>,
    mut boards: Query<&mut Board, With<Sheet>>,
    mut poses: Query<&mut Pose>,
    mut shown: Local<Shown>,
    mut commands: Commands,
) {
    if app.sheet.is_none() && shown.root.is_none() {
        return;
    }
    let shown = &mut *shown;
    let open = app.sheet.is_some();
    shown.seen.follow(open as u8 as f32, Feel::NORMAL, time.delta_secs().min(0.05));
    let seen = shown.seen.at.clamp(0.0, 1.0);
    if !open && seen < 0.01 {
        if let Some(root) = shown.root {
            commands.entity(root).despawn();
        }
        *shown = default();
        return;
    }
    let root = *shown.root.get_or_insert_with(|| {
        // It takes every click, so that nothing below it is pressed.
        let root = commands.spawn((filling(), Fade(0.0), GlobalZIndex(38))).id();
        commands.spawn((filling(), BackgroundColor(Color::NONE), Paint(DARK), Pickable::IGNORE, ChildOf(root)));
        root
    });
    if let Ok(mut fade) = fades.get_mut(root) {
        fade.set_if_neq(Fade(seen));
    }
    if let Some(inside) = shown.inside
        && let Ok(mut pose) = poses.get_mut(inside)
    {
        let at = Vec2::new(0.0, if still.0 { 0.0 } else { (1.0 - seen) * 60.0 });
        if pose.at != at {
            pose.at = at;
        }
    }
    let Some(page) = app.sheet.as_ref().map(|sheet| sheet.page) else { return };
    // Every page of the first start is the same board, whose cards replace each other.
    let same = shown.page.is_some_and(|old| old == page || matches!((old, page), (Page::Tour(_), Page::Tour(_))));
    if !same {
        if let Some(old) = shown.inside.take() {
            commands.entity(old).despawn();
        }
        shown.inside = Some(match page {
            Page::Test => test(&mut commands, root, &app),
            _ => {
                let node = Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    margin: px(-board::WIDTH / 2.0).left(),
                    top: px(40),
                    bottom: px(40),
                    width: px(board::WIDTH),
                    ..default()
                };
                commands.spawn((Sheet, node, contents(&app, page), Pickable::IGNORE, ChildOf(root))).id()
            }
        });
    } else if let Some(mut board) = shown.inside.and_then(|inside| boards.get_mut(inside).ok()) {
        board.set_if_neq(contents(&app, page));
    }
    shown.page = Some(page);
}

fn contents(app: &App, page: Page) -> Board {
    let found = app.installed;
    let (words, note) = match page {
        Page::Keys if app.gamepad => ("Buttons", "Settings, Controller gives them other jobs".into()),
        Page::Keys => ("Keys", String::new()),
        Page::Buttons => ("Buttons", "Choose a job, then press the button for it".into()),
        Page::Test => ("", String::new()),
        Page::Lock | Page::Unlock => {
            let (typed, wrong) = app.sheet.as_ref().map_or((0, false), |sheet| (sheet.code.len(), sheet.wrong));
            let dots = (0..CODE).map(|at| if at < typed { "●" } else { "○" }).collect::<Vec<_>>().join(" ");
            let words = match page {
                _ if wrong => "Not the right buttons",
                Page::Lock => "Choose four. Locks only onlauncher",
                _ => "Press the four buttons of the lock",
            };
            ("Kid lock", format!("{dots}   {words}"))
        }
        Page::Tour(0) => (
            "Welcome",
            match found {
                0 => "All your games in one place".into(),
                1 => "All your games in one place. One is here already".into(),
                _ => format!("All your games in one place. {found} are here already"),
            },
        ),
        Page::Tour(1) => ("Finding your way", "These four are all you need".into()),
        Page::Tour(_) => ("Make it yours", "Settings has all of this and more".into()),
    };
    let lines = app.sheet_lines();
    // As high as they can be, up to the usual height.
    let height = (860.0 / lines.len().max(1) as f32).min(88.0);
    let listening = app.sheet.as_ref().is_some_and(|sheet| sheet.listening);
    let focus = app.sheet_at();
    let rows = lines.iter().enumerate().map(|(at, line)| {
        let row = |picture, words: &str, end| Row { height, end, ..Row::new(at as u32, picture, words) };
        match line {
            Line::Tells(sign, words) => Row { face: Face::Bare, ..row(Icon::Next, words, End::Sign(*sign)) },
            Line::Job(_, words) if listening && focus == Some(at) => {
                row(Icon::Controller, words, End::Value("Press a button".into()))
            }
            Line::Job(job, words) => row(Icon::Controller, words, End::Sign(app.sign(*job))),
            Line::Reset => row(Icon::Again, "As it was", End::Nothing),
            Line::Next(words) => row(Icon::Play, words, End::Nothing),
            Line::Setting(item) => {
                let end = match app.settings.control(&app.config, *item) {
                    Control::Switch(on) => End::Chosen(on),
                    Control::List(words) => End::Value(words),
                    _ => End::Nothing,
                };
                row(Icon::Settings, title(*item), end)
            }
        }
    });
    // Another card for every page of the first start, so that they replace each other.
    let id = if let Page::Tour(at) = page { at as u32 } else { 0 };
    let cards = vec![Card { id, items: Items::Rows(rows.collect()), last: false }];
    Board {
        head: Head::Words(words.into(), note),
        cards,
        focus: focus.map(|at| at as u32),
        centered: true,
        ..default()
    }
}

/// What lights up in the test.
#[derive(Component, Clone, Copy)]
enum Lamp {
    Button(GamepadButton),
    /// The dot of the left or right stick.
    Stick(bool),
    /// How long back has been held.
    Leaving,
}

const FIELD: f32 = 220.0;

fn test(commands: &mut Commands, root: Entity, app: &App) -> Entity {
    let node = Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        row_gap: px(44),
        ..filling()
    };
    let quiet = theme::WHITE.with_alpha(0.03);
    let middle = || Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        column_gap: px(18),
        ..default()
    };
    commands
        .spawn((node, Pose::default(), Pickable::IGNORE, ChildOf(root)))
        .with_children(|page| {
            page.spawn(label("Controller test", 62.0, 800, theme::WHITE));
            page.spawn(middle()).with_children(|row| {
                for stick in [false, true] {
                    row.spawn(pill(
                        Node { width: px(FIELD), height: px(FIELD), margin: px(30).horizontal(), ..default() },
                        quiet,
                    ))
                    .with_child((
                        pill(at(FIELD / 2.0 - 24.0, FIELD / 2.0 - 24.0, 48.0, 48.0), theme::WHITE),
                        Lamp::Stick(stick),
                    ));
                }
            });
            let lamp = |row: &mut ChildSpawnerCommands, button: GamepadButton| {
                let node = Node { min_width: px(92), height: px(92), ..middle() };
                row.spawn((pill(node, quiet), Lamp::Button(button))).with_children(|lamp| {
                    let arrow = |turn: f32| {
                        (icon(Icon::Next, 38.0, theme::WHITE), Pose { tilt: turn.to_radians(), ..default() })
                    };
                    match button {
                        GamepadButton::DPadUp => _ = lamp.spawn(arrow(-90.0)),
                        GamepadButton::DPadDown => _ = lamp.spawn(arrow(90.0)),
                        GamepadButton::DPadLeft => _ = lamp.spawn(arrow(180.0)),
                        GamepadButton::DPadRight => _ = lamp.spawn(arrow(0.0)),
                        GamepadButton::LeftThumb => _ = lamp.spawn(label("L3", 27.0, 700, theme::WHITE)),
                        GamepadButton::RightThumb => _ = lamp.spawn(label("R3", 27.0, 700, theme::WHITE)),
                        _ => {
                            if let Some((_, place)) = crate::input::PAD.iter().find(|(known, _)| *known == button) {
                                lamp.spawn(prompt(Prompt::Sign(pad::sign(*place, app.brand)), 54.0, theme::WHITE));
                            }
                        }
                    }
                });
            };
            use GamepadButton::*;
            for buttons in [
                &[DPadLeft, DPadUp, DPadDown, DPadRight, South, East, West, North][..],
                &[LeftTrigger, LeftTrigger2, LeftThumb, Select, Start, RightThumb, RightTrigger2, RightTrigger],
            ] {
                page.spawn(middle()).with_children(|row| buttons.iter().for_each(|button| lamp(row, *button)));
            }
            page.spawn(Node { column_gap: px(16), ..middle() }).with_children(|row| {
                row.spawn(label("Hold", 27.0, 600, theme::SOFT));
                row.spawn(prompt(app.sign(Place::Right), 46.0, theme::WHITE));
                row.spawn(label("to leave", 27.0, 600, theme::SOFT));
            });
            page.spawn((pill(Node { width: px(0), height: px(8), ..default() }, theme::WHITE), Lamp::Leaving));
        })
        .id()
}

fn light_up(app: Res<App>, pads: Query<&Gamepad>, mut lamps: Query<(&Lamp, &mut Paint, &mut Pose, &mut Node)>) {
    if app.sheet.as_ref().is_none_or(|sheet| sheet.page != Page::Test) {
        return;
    }
    for (lamp, mut paint, mut pose, mut node) in &mut lamps {
        match *lamp {
            Lamp::Button(button) => {
                let on = pads.iter().any(|pad| pad.pressed(button));
                paint.set_if_neq(Paint(theme::WHITE.with_alpha(if on { 0.35 } else { 0.03 })));
            }
            Lamp::Stick(right) => {
                let tilt = pads.iter().map(|pad| if right { pad.right_stick() } else { pad.left_stick() });
                let tilt = tilt.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or_default();
                let at = tilt.clamp_length_max(1.0) * Vec2::new(1.0, -1.0) * (FIELD / 2.0 - 24.0);
                if pose.at != at {
                    pose.at = at;
                }
            }
            Lamp::Leaving => {
                let wide = px((app.down[Place::Right as usize] / HELD_TO_LEAVE).min(1.0) * 320.0);
                if node.width != wide {
                    node.width = wide;
                }
            }
        }
    }
}
