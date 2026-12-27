//! Everything drawn over the backdrop. This file moves the screens; `shell.rs` has what stays on all of them.
mod add;
mod choices;
mod deals;
mod games;
pub mod home;
pub mod launch;
mod marks;
mod options;
mod page;
pub mod parts;
mod picker;
mod portal;
pub mod quick;
mod review;
mod rows;
mod saver;
mod settings;
mod sheet;
mod shell;
mod toast;
pub mod writing;
mod you;

use crate::{
    backdrop::{Boot, Stage},
    motion::{Feel, Spring, Still},
    parts::{Fade, Pose},
    state::{App, Tab},
};
use bevy::prelude::*;
pub use portal::Portal;

/// Systems that draw the current state. Input runs before this, `parts::Animate` after.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Draw;

/// The root node of one screen. Each screen fills its own root and is hidden when not in use.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Library,
    /// The selected game on the left. It belongs to the home screen and to the game's page, so that opening the page
    /// moves nothing there.
    Front,
    Page,
    /// Those of one game.
    Options,
    Search,
    Deals,
    /// Everything about the price of one game.
    Price,
    Add,
    Settings,
    You,
    /// "What should I play?"
    Picker,
    Review,
}

impl Screen {
    pub const ALL: [Screen; 12] = [
        Screen::Library,
        Screen::Front,
        Screen::Page,
        Screen::Options,
        Screen::Search,
        Screen::Deals,
        Screen::Price,
        Screen::Add,
        Screen::Settings,
        Screen::You,
        Screen::Picker,
        Screen::Review,
    ];

    pub fn of(app: &App) -> Self {
        match app.tab {
            _ if app.shop.sheet.is_some() => Screen::Price,
            _ if app.review.is_some() => Screen::Review,
            _ if app.picker.is_some() => Screen::Picker,
            Tab::Library | Tab::Search | Tab::You if app.options.is_some() => Screen::Options,
            Tab::Library | Tab::Search | Tab::You if app.page_open => Screen::Page,
            Tab::Library => Screen::Library,
            Tab::Search => Screen::Search,
            Tab::Deals => Screen::Deals,
            Tab::Add => Screen::Add,
            Tab::Settings => Screen::Settings,
            Tab::You => Screen::You,
        }
    }

    /// Place in the menu, from top to bottom. The profile is above it.
    pub fn order(self) -> i32 {
        match self {
            Screen::You | Screen::Review => -1,
            Screen::Library | Screen::Front | Screen::Page | Screen::Options | Screen::Picker => 0,
            Screen::Search => 1,
            Screen::Deals | Screen::Price => 2,
            Screen::Add => 3,
            Screen::Settings => 4,
        }
    }

    /// Whether this one is shown while `current` is open.
    fn shown_on(self, current: Screen) -> bool {
        self == current || self == Screen::Front && matches!(current, Screen::Library | Screen::Page | Screen::Options)
    }
}

/// The button that starts the selected game. There is only one.
#[derive(Component, Default)]
pub struct PlayButton {
    /// How far the dark has filled it, from 0 to 1, while a game takes over.
    pub filled: f32,
}

/// The logo of the selected game, or its title when it has none. Those of games just left fade out next to it.
#[derive(Component)]
pub struct GameLogo;

/// Where a screen is on its way in or out. `seen` goes from 0 to 1.
#[derive(Component, Default)]
pub struct Slide {
    place: [Spring; 2],
    seen: Spring,
}

impl Slide {
    pub fn seen(&self) -> f32 {
        self.seen.at.clamp(0.0, 1.0)
    }

    pub fn place(&self) -> Vec2 {
        Vec2::new(self.place[0].at, self.place[1].at)
    }
}

pub fn plugin(app: &mut bevy::app::App) {
    app.add_plugins((
        home::plugin,
        games::plugin,
        page::plugin,
        deals::plugin,
        add::plugin,
        settings::plugin,
        options::plugin,
        parts::plugin,
    ))
    .add_plugins((
        shell::plugin,
        toast::plugin,
        launch::plugin,
        writing::plugin,
        quick::plugin,
        saver::plugin,
        sheet::plugin,
        you::plugin,
    ))
    .add_plugins((picker::plugin, choices::plugin, review::plugin))
    .add_systems(Startup, setup)
    .init_resource::<Portal>()
    .add_systems(Update, (portal::advance, switch, power_on, marks::mark).chain().in_set(Draw));
}

/// True when a value is not what it was the last time. Compare what is shown, so that a tree of nodes
/// is only built again when it would look different.
pub fn differs<T: PartialEq>(shown: &mut Option<T>, now: T) -> bool {
    let differs = shown.as_ref() != Some(&now);
    if differs {
        *shown = Some(now);
    }
    differs
}

/// Pixels per layout unit, for `motion::snap`.
pub fn unit(window: &Window, scale: &UiScale) -> f32 {
    window.scale_factor() * scale.0
}

fn setup(mut commands: Commands) {
    for screen in Screen::ALL {
        commands.spawn((
            screen,
            GlobalZIndex(0),
            Slide::default(),
            Pose::default(),
            Fade(0.0),
            Node { display: Display::None, overflow: Overflow::clip(), ..crate::parts::filling() },
            Pickable::IGNORE,
        ));
    }
}

/// Screens slide and fade past each other in menu order. They keep their speed when the user changes their mind.
fn switch(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    stage: Res<Stage>,
    portal: Res<Portal>,
    mut screens: Query<(&Screen, &mut Slide, &mut Node, &mut Pose, &mut Fade, &mut GlobalZIndex)>,
) {
    let dt = time.delta_secs().min(0.05);
    let current = Screen::of(&app);
    // How much of the home screen was here a moment ago.
    let home =
        screens.iter().find(|(screen, ..)| **screen == Screen::Library).map_or(0.0, |(_, slide, ..)| slide.seen());
    for (&screen, mut slide, mut node, mut pose, mut fade, mut layer) in &mut screens {
        let slide = &mut *slide;
        let on = screen.shown_on(current);
        let wanted = match (screen, current) {
            _ if still.0 || on => Vec2::ZERO,
            // The home screen makes way for the game that opens on top of it.
            (Screen::Library, Screen::Page | Screen::Options) => Vec2::new(460.0, 0.0),
            // It opens on top of them.
            (Screen::Page | Screen::Front | Screen::Library, Screen::Price) | (Screen::Price, Screen::Page) => {
                Vec2::ZERO
            }
            // Here the covers do all the moving.
            (Screen::Library | Screen::Front, Screen::Search)
            | (Screen::Search, Screen::Library | Screen::Page | Screen::Options) => Vec2::ZERO,
            (Screen::You, Screen::Page | Screen::Options) => Vec2::ZERO,
            _ => Vec2::new(0.0, (screen.order() - current.order()).signum() as f32 * 420.0),
        };
        let feel = Feel::from(16.0);
        slide.place[0].follow(wanted.x, still.feel(feel), dt);
        slide.place[1].follow(wanted.y, still.feel(feel), dt);
        // All games stays for the flight of its covers, which are never see-through on the way.
        let flying = screen == Screen::Search && current == Screen::Library;
        if on && screen == Screen::Search && home > 0.02 {
            slide.seen = Spring::rest(1.0);
        }
        let feel = match (on, flying) {
            (true, _) => Feel::NORMAL,
            (_, true) => Feel::from(12.0),
            _ => Feel::GONE,
        };
        slide.seen.follow(on as u8 as f32, feel, dt);
        // A game that opens pushes the screen it is on aside, and what belongs to the game comes on top of it.
        if let Some((around, seen)) = portal.around() {
            if screen == around {
                *slide = Slide { place: default(), seen: Spring::rest(seen) };
            } else if portal.is_moving()
                && (screen == Screen::Page || screen == Screen::Front && around == Screen::Search)
            {
                *slide = Slide { place: default(), seen: Spring::rest(portal.inside()) };
            }
        }
        let above = portal.is_moving() && matches!(screen, Screen::Front | Screen::Page);
        layer.set_if_neq(GlobalZIndex(if above { 2 } else { 0 }));

        let display = if on || slide.seen.at >= 0.01 { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        let at = slide.place();
        if pose.at != at {
            pose.at = at;
        }
        let scale = Vec2::splat(if still.0 { 1.0 } else { 1.0 - 0.015 * stage.sunk });
        if pose.scale != scale {
            pose.scale = scale;
        }
        fade.set_if_neq(Fade(if flying { 1.0 } else { slide.seen() } * (1.0 - stage.covered)));
    }
}

/// Nothing shows until the window has opened.
fn power_on(boot: Res<Boot>, mut roots: Query<&mut Visibility, With<Screen>>) {
    let wanted = if boot.ready() { Visibility::Inherited } else { Visibility::Hidden };
    for mut visibility in &mut roots {
        visibility.set_if_neq(wanted);
    }
}
