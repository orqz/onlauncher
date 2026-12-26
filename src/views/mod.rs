//! Everything drawn over the backdrop. This file holds the parts every screen shares.
mod add;
mod deals;
mod library;
mod page;
mod parts;

use crate::{
    backdrop::Boot,
    input::Click,
    state::{Action, App, Strip, Tab},
    theme::{self, text},
};
use bevy::prelude::*;

/// Systems that draw the current state. Input runs before this, animation after.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Draw;

/// The root node of one screen. Each screen fills its own root and is hidden when not in use.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Library,
    Page,
    Deals,
    Add,
}

impl Screen {
    pub fn of(app: &App) -> Self {
        match app.tab {
            Tab::Library if app.page_open => Screen::Page,
            Tab::Library => Screen::Library,
            Tab::Deals => Screen::Deals,
            Tab::Add => Screen::Add,
        }
    }
}

/// Space kept free for the tabs at the top and the button hints at the bottom.
pub const TOP: f32 = 140.0;
pub const BOTTOM: f32 = 96.0;

#[derive(Component)]
struct Tabs;
#[derive(Component)]
struct Hints;
#[derive(Component)]
struct Toast;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_plugins((library::plugin, page::plugin, deals::plugin, add::plugin, parts::plugin))
        .add_systems(Startup, setup)
        .add_systems(Update, (switch, tabs, hints, toast, power_on).in_set(Draw));
}

/// True once each time the state changed. Give every system its own `Local`.
pub fn changed(app: &App, seen: &mut u64) -> bool {
    std::mem::replace(seen, app.revision) != app.revision
}

fn setup(mut commands: Commands) {
    for screen in [Screen::Library, Screen::Page, Screen::Deals, Screen::Add] {
        commands.spawn((
            screen,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                display: Display::None,
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
        ));
    }
    commands.spawn((
        Tabs,
        Node {
            position_type: PositionType::Absolute,
            left: px(theme::EDGE + 92.0),
            top: px(50),
            column_gap: px(40),
            ..default()
        },
        Pickable::IGNORE,
        GlobalZIndex(10),
    ));
    commands.spawn((
        Hints,
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::EDGE),
            bottom: px(38),
            column_gap: px(34),
            ..default()
        },
        Pickable::IGNORE,
        GlobalZIndex(10),
    ));
    commands.spawn((
        Toast,
        Node { position_type: PositionType::Absolute, left: px(theme::EDGE), bottom: px(38), ..default() },
        Pickable::IGNORE,
        GlobalZIndex(12),
    ));
}

fn switch(app: Res<App>, mut screens: Query<(&Screen, &mut Node)>) {
    let current = Screen::of(&app);
    for (screen, mut node) in &mut screens {
        let display = if *screen == current { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Nothing shows until the logo has switched on.
fn power_on(
    boot: Res<Boot>,
    mut roots: Query<&mut Visibility, Or<(With<Screen>, With<Tabs>, With<Hints>, With<Toast>)>>,
) {
    let wanted = if boot.0 < 1.6 { Visibility::Hidden } else { Visibility::Inherited };
    for mut visibility in &mut roots {
        visibility.set_if_neq(wanted);
    }
}

fn tabs(app: Res<App>, root: Single<Entity, With<Tabs>>, mut commands: Commands, mut seen: Local<u64>) {
    if !changed(&app, &mut seen) {
        return;
    }
    commands.entity(*root).despawn_related::<Children>().with_children(|row| {
        for (tab, name) in Tab::ALL {
            let on = tab == app.tab;
            row.spawn((Click(Action::Open(tab)), Node { padding: px(8).vertical(), ..default() })).with_child(text(
                name,
                26.0,
                if on { 650 } else { 450 },
                if on { theme::PAPER } else { theme::MUTED },
            ));
        }
    });
}

fn hints(app: Res<App>, root: Single<Entity, With<Hints>>, mut commands: Commands, mut seen: Local<u64>) {
    if !changed(&app, &mut seen) {
        return;
    }
    // Controller name, keyboard name, what it does, and the action when clicked.
    type Hint = (&'static str, &'static str, &'static str, Action);
    let hints: &[Hint] = match Screen::of(&app) {
        Screen::Library if app.shown.is_empty() => &[("LT RT", "[ ]", "Filter", Action::FilterStep(1))],
        Screen::Library => &[
            ("A", "Enter", "Open", Action::Accept),
            ("Menu", "Space", "Play", Action::Play),
            ("X", "X", "Shelf", Action::Shelf),
            ("LT RT", "[ ]", "Filter", Action::FilterStep(1)),
        ],
        Screen::Page if app.strip == Strip::Screenshots => {
            &[("A", "Enter", "Enlarge", Action::Accept), ("B", "Esc", "Back", Action::Back)]
        }
        Screen::Page if app.strip == Strip::Offers => {
            &[("A", "Enter", "Open store", Action::Accept), ("B", "Esc", "Back", Action::Back)]
        }
        Screen::Page => &[
            ("A", "Enter", "Select", Action::Accept),
            ("X", "X", "Shelf", Action::Shelf),
            ("B", "Esc", "Back", Action::Back),
        ],
        Screen::Deals if matches!(app.deals, Some(Err(_))) => {
            &[("A", "Enter", "Try again", Action::Accept), ("B", "Esc", "Back", Action::Back)]
        }
        Screen::Deals if !matches!(&app.deals, Some(Ok(deals)) if !deals.is_empty()) => {
            &[("B", "Esc", "Back", Action::Back)]
        }
        Screen::Deals => &[("A", "Enter", "Open store", Action::Accept), ("B", "Esc", "Back", Action::Back)],
        Screen::Add => &[("A", "Enter", "Choose", Action::Accept), ("B", "Esc", "Back", Action::Back)],
    };
    commands.entity(*root).despawn_related::<Children>().with_children(|row| {
        for &(pad, key, name, action) in hints {
            row.spawn((Click(action), Node { column_gap: px(10), align_items: AlignItems::Center, ..default() }))
                .with_children(|hint| {
                    hint.spawn(text(if app.gamepad { pad } else { key }, 20.0, 700, theme::PAPER));
                    hint.spawn(text(name, 20.0, 450, theme::MUTED));
                });
        }
    });
}

fn toast(app: Res<App>, root: Single<Entity, With<Toast>>, mut commands: Commands, mut shown: Local<Option<String>>) {
    let message = app.toast.as_ref().map(|(message, _)| message.clone());
    if *shown == message {
        return;
    }
    let mut root = commands.entity(*root);
    root.despawn_related::<Children>();
    if let Some(message) = &message {
        root.with_child((
            text(message, 24.0, 600, theme::LAMP),
            UiTransform::default(),
            theme::Reveal::new(0, Vec2::new(0.0, 18.0)),
        ));
    }
    *shown = message;
}
