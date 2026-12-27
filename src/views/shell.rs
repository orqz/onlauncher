//! What stays on every screen: the logo, the menu, the profile and messages.
use super::{Draw, differs, unit};
use crate::{
    backdrop::{Boot, INSET},
    clock,
    friends::Friends,
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{
        self, Covered, Exit, Flow, Icon, Line, Paint, Pose, Press, at, avatar, dark_pill, filling, icon, label, plate,
    },
    state::{Action, App, Tab, Zone},
    theme,
};
use bevy::prelude::*;

/// Distance of everything that floats from the edge of the screen.
const EDGE: f32 = INSET + 46.0;
const TOP: f32 = INSET + 40.0;
/// Size of the logo and the width of the menu.
const LOGO: f32 = 76.0;
/// Size of the circle the logo starts as. The shader opens the window from the same size.
const CIRCLE: f32 = 168.0;
/// Size of a menu button, and from one to the next.
const BUTTON: f32 = 64.0;
const PITCH: f32 = 74.0;
const PADDING: f32 = 6.0;

#[derive(Component)]
struct Logo;
#[derive(Component)]
struct MenuPlate;
#[derive(Component)]
struct MenuIcon;
#[derive(Component)]
struct Clock;
#[derive(Component)]
struct Profile;
/// The colours of something in the profile, also while the pill is white.
#[derive(Component)]
struct Turns(Color, Color);
#[derive(Component)]
struct Toasts;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Startup, setup)
        .add_systems(Update, (logo, build.run_if(ready), menu, profile, light, tick, toast).chain().in_set(Draw));
}

fn ready(boot: Res<Boot>, mut done: Local<bool>) -> bool {
    boot.ready() && !std::mem::replace(&mut *done, boot.ready())
}

fn setup(mut commands: Commands) {
    let place = Node { position_type: PositionType::Absolute, left: px(EDGE), top: px(TOP), ..default() };
    commands.spawn((
        Logo,
        parts::logo(place),
        Press::default(),
        Click(Action::Open(Tab::Library)),
        Exit::towards(0, Vec2::new(0.0, -200.0)),
        GlobalZIndex(20),
    ));
    commands.spawn((Toasts, filling(), Pickable::IGNORE, GlobalZIndex(45)));
}

/// The logo starts large in the middle and goes to its corner while the window opens.
fn logo(
    time: Res<Time>,
    boot: Res<Boot>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut pose: Single<&mut Pose, With<Logo>>,
    mut away: Local<Option<Spring>>,
) {
    let mut spring = away.unwrap_or(Spring::rest(1.0));
    if boot.opening() {
        spring.follow(0.0, still.feel(Feel::from(9.5)), time.delta_secs().min(0.033));
    }
    *away = Some(spring);
    let middle = window.size() / scale.0 / 2.0;
    let corner = Vec2::new(EDGE, TOP) + LOGO / 2.0;
    let size = boot.circle.at.max(0.0) * (1.0 + (CIRCLE / LOGO - 1.0) * spring.at);
    let wanted = Pose { at: (middle - corner) * spring.at, scale: Vec2::splat(size), ..**pose };
    pose.set_if_neq(wanted);
}

/// Spawns the rest once the window is open, each part coming from its own edge.
fn build(mut commands: Commands) {
    const ICONS: [Icon; 5] = [Icon::Home, Icon::Search, Icon::Deals, Icon::Add, Icon::Settings];
    let height = PITCH * (ICONS.len() - 1) as f32 + BUTTON + 2.0 * PADDING;
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(EDGE),
        top: percent(50),
        margin: px(-height / 2.0).top(),
        width: px(LOGO),
        height: px(height),
        overflow: Overflow::clip(),
        ..default()
    };
    let button = |index: usize| Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(PADDING, PADDING + index as f32 * PITCH, BUTTON, BUTTON)
    };
    let menu = (
        dark_pill(node),
        Flow::arrive(0, Vec2::new(-160.0, 0.0)),
        Exit::towards(1, Vec2::new(-200.0, 0.0)),
        GlobalZIndex(10),
    );
    commands.spawn(menu).with_children(|menu| {
        for (index, picture) in ICONS.into_iter().enumerate() {
            menu.spawn((button(index), Click(Action::Open(Tab::ALL[index])), Press::default()))
                .with_child((icon(picture, 30.0, theme::FAINT), MenuIcon));
        }
        let circle = menu.spawn((plate(at(PADDING, PADDING, BUTTON, BUTTON), BUTTON / 2.0), MenuPlate)).id();
        menu.spawn((filling(), Covered(circle), Pickable::IGNORE)).with_children(|dark| {
            for (index, picture) in ICONS.into_iter().enumerate() {
                dark.spawn((button(index), Pickable::IGNORE)).with_child(icon(picture, 30.0, theme::DARK));
            }
        });
    });

    let node = Node {
        position_type: PositionType::Absolute,
        right: px(EDGE),
        top: px(TOP),
        width: px(356),
        height: px(76),
        padding: UiRect { left: px(9), right: px(28), ..default() },
        column_gap: px(16),
        align_items: AlignItems::Center,
        ..default()
    };
    commands.spawn((
        Profile,
        dark_pill(node),
        Press::default(),
        Click(Action::You),
        Flow::arrive(2, Vec2::new(0.0, -160.0)),
        Exit::towards(2, Vec2::new(0.0, -200.0)),
        GlobalZIndex(10),
    ));
}

/// The white circle goes to the current screen.
fn menu(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    plate: Option<Single<&mut Pose, With<MenuPlate>>>,
    mut icons: Query<&mut Paint, With<MenuIcon>>,
    mut place: Local<Spring>,
    mut focus: Local<Spring>,
    mut gone: Local<Spring>,
) {
    let Some(mut plate) = plate else { return };
    let dt = time.delta_secs().min(0.05);
    let index = Tab::ALL.iter().position(|tab| *tab == app.tab).unwrap_or(0);
    place.follow(snap(index as f32 * PITCH, unit(&window, &scale)), still.feel(Feel::POP), dt);
    focus.follow(app.menu as u8 as f32, Feel::QUICK, dt);
    // Stretches more than the plate of the list, since it is small and round.
    // On You the profile is white in its place.
    gone.follow((app.tab == Tab::You && !app.menu) as u8 as f32, still.feel(Feel::QUICK), dt);
    let shape = stretch(place.speed() * 2.2) * (1.0 + 0.07 * focus.at) * (1.0 - gone.at);
    let wanted = Pose { at: Vec2::new(0.0, place.at), scale: shape, ..**plate };
    plate.set_if_neq(wanted);
    for mut icon in &mut icons {
        icon.set_if_neq(Paint(theme::FAINT.mix(&theme::WHITE, focus.at.clamp(0.0, 1.0) * 0.75)));
    }
}

/// The name of the account on this computer.
fn user() -> String {
    let name = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let mut letters = name.trim().chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).take(14).collect(),
        None => "Player".into(),
    }
}

fn profile(
    app: Res<App>,
    friends: Res<Friends>,
    root: Option<Single<Entity, With<Profile>>>,
    mut commands: Commands,
    mut shown: Local<Option<(bool, usize)>>,
) {
    let Some(root) = root else { return };
    if !differs(&mut shown, (friends.connected, app.installed)) {
        return;
    }
    let status = match (friends.connected, app.installed) {
        (true, _) => "Online".into(),
        (false, 1) => "1 game".into(),
        (false, games) => format!("{games} games"),
    };
    let name = user();
    commands.entity(*root).despawn_related::<Children>().with_children(|row| {
        row.spawn((
            avatar(&name, None, theme::FACE, friends.connected.then_some(theme::ONLINE)),
            Turns(theme::FACE, theme::DARK),
        ));
        let column = Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() };
        row.spawn((column, Pickable::IGNORE)).with_children(|column| {
            column.spawn((label(name, 23.0, 700, theme::WHITE), Turns(theme::WHITE, theme::DARK)));
            column.spawn((label(status, 18.0, 500, theme::MUTED), Turns(theme::MUTED, theme::QUIET_DARK)));
        });
        row.spawn((
            label(clock::now(app.config.comfort.clock), 24.0, 600, theme::WHITE),
            Clock,
            Turns(theme::WHITE, theme::DARK),
        ));
    });
}

/// The profile is white while You is open or it is in focus.
fn light(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    root: Option<Single<(Entity, &mut Pose), With<Profile>>>,
    children: Query<&Children>,
    turns: Query<&Turns>,
    mut paints: Query<&mut Paint>,
    mut lines: Query<&mut Line>,
    mut lit: Local<Spring>,
    mut grown: Local<Spring>,
) {
    let Some(root) = root else { return };
    let (root, mut pose) = root.into_inner();
    let dt = time.delta_secs().min(0.05);
    let focus = app.tab == Tab::Library && app.zone == Zone::Profile && !app.page_open && !app.menu;
    lit.follow((app.tab == Tab::You || focus) as u8 as f32, Feel::QUICK, dt);
    grown.follow(focus as u8 as f32, still.feel(Feel::POP), dt);
    let wanted = Pose { scale: Vec2::splat(1.0 + 0.04 * grown.at), ..*pose };
    pose.set_if_neq(wanted);
    let light = lit.at.clamp(0.0, 1.0);
    if let Ok(mut fill) = paints.get_mut(root) {
        fill.set_if_neq(Paint(theme::PILL.mix(&theme::WHITE, light)));
    }
    for part in children.iter_descendants(root) {
        if let (Ok(Turns(dark, white)), Ok(mut paint)) = (turns.get(part), paints.get_mut(part)) {
            paint.set_if_neq(Paint(dark.mix(white, light)));
        }
        // The ring that keeps the dot apart from the picture.
        if let Ok(mut line) = lines.get_mut(part)
            && line.0.alpha() > 0.0
        {
            line.set_if_neq(Line(theme::DARK.mix(&theme::WHITE, light)));
        }
    }
}

fn tick(time: Res<Time>, app: Res<App>, clock: Option<Single<&mut Text, With<Clock>>>, mut last: Local<f32>) {
    let Some(mut clock) = clock else { return };
    if time.elapsed_secs() - *last < 1.0 {
        return;
    }
    *last = time.elapsed_secs();
    clock.set_if_neq(Text::new(clock::now(app.config.comfort.clock)));
}

fn toast(
    app: Res<App>,
    root: Single<Entity, With<Toasts>>,
    mut toasts: Query<&mut Flow>,
    mut commands: Commands,
    mut shown: Local<Option<(String, Entity)>>,
) {
    let message = app.toast.as_ref().map(|(message, _)| message);
    if message == shown.as_ref().map(|(message, _)| message) {
        return;
    }
    let below = Vec2::new(0.0, 90.0);
    if let Some((_, old)) = shown.take()
        && let Ok(mut old) = toasts.get_mut(old)
    {
        old.leave(0, below);
    }
    let Some(message) = message else { return };
    let row = Node {
        position_type: PositionType::Absolute,
        bottom: px(INSET + 30.0),
        width: percent(100),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let node = Node { height: px(62), padding: px(32).horizontal(), align_items: AlignItems::Center, ..default() };
    let toast = commands
        .spawn((row, Flow::arrive(0, below), Pickable::IGNORE, ChildOf(*root)))
        .with_children(|row| {
            row.spawn((dark_pill(node), Pickable::IGNORE)).with_child(label(message, 23.0, 600, theme::WHITE));
        })
        .id();
    *shown = Some((message.clone(), toast));
}
