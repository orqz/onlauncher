//! Everything about one game, in two halves: the game itself, then screenshots and prices below.
mod build;
mod words;

use super::{Draw, Screen, TOP, changed};
use crate::{
    art::Art,
    input::Click,
    state::{Action, App, Strip},
    theme,
    worker::Worker,
};
use bevy::{image::TRANSPARENT_IMAGE_HANDLE, input::mouse::AccumulatedMouseScroll, prelude::*};
use build::{Arrivals, LOGO, PEEK};
use std::path::PathBuf;

/// Holds the page and moves when it scrolls.
#[derive(Component)]
struct Content;
/// The part of the content that is rebuilt when the facts change.
#[derive(Component)]
struct Body;
/// The line under whatever is in focus.
#[derive(Component)]
struct Marker;
/// Shows one screenshot across the whole screen.
#[derive(Component)]
struct Viewer;

/// Something that can be in focus.
#[derive(Component, Clone, Copy, PartialEq)]
struct Item(Strip, usize);

/// The row of screenshots, which slides to keep the chosen one in view.
#[derive(Component)]
struct Reel {
    step: f32,
    length: f32,
}

#[derive(Component)]
enum Picture {
    Logo(PathBuf),
    Shot(PathBuf),
    Full(PathBuf),
}

/// Decides when something can be seen.
#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Main,
    TitleBehindLogo,
    /// The first heading of the lower half, dimly visible from the upper one.
    Peek,
    More,
    Viewer,
}

/// Text or a picture that fades with its layer and with the focus.
#[derive(Component, Clone)]
struct Part {
    layer: Layer,
    /// Appears this many seconds after the page opened.
    since: f32,
    item: Option<Item>,
    strip: Option<Strip>,
    /// How strongly the focus lights it, once drawn.
    lit: Option<f32>,
}

impl Part {
    fn new(layer: Layer, since: f32, order: usize) -> Self {
        Self { layer, since: since + order as f32 * 0.03, item: None, strip: None, lit: None }
    }

    /// Lights up only while this item is in focus.
    fn of(self, strip: Strip, index: usize) -> Self {
        Self { item: Some(Item(strip, index)), ..self }
    }

    /// Lights up while anything in this strip is in focus.
    fn under(self, strip: Strip) -> Self {
        Self { strip: Some(strip), ..self }
    }

    fn wanted_light(&self, app: &App) -> f32 {
        match (self.item, self.strip) {
            (Some(item), _) if item == Item(app.strip, app.focus) => 1.0,
            (Some(_), _) if self.layer == Layer::Viewer => 0.0,
            (Some(Item(Strip::Screenshots, _)), _) => 0.42,
            (Some(_), _) => 0.62,
            (None, Some(strip)) if strip != app.strip => 0.62,
            _ => 1.0,
        }
    }
}

/// A value that glides to its target without overshooting, at any frame rate.
#[derive(Default, Clone, Copy)]
struct Glide {
    at: f32,
    speed: f32,
}

impl Glide {
    fn to(&mut self, target: f32, stiffness: f32, dt: f32) {
        let away = self.at - target;
        let pull = (self.speed + stiffness * away) * dt;
        let decay = (-stiffness * dt).exp();
        self.speed = (self.speed - stiffness * pull) * decay;
        self.at = target + (away + pull) * decay;
        if (self.at - target).abs() < 0.0005 && self.speed.abs() < 0.001 {
            self.stay(target);
        }
    }

    fn stay(&mut self, target: f32) {
        *self = Self { at: target, speed: 0.0 };
    }
}

#[derive(Resource, Default)]
struct Motion {
    open: bool,
    /// Seconds since the page opened.
    age: f32,
    /// 1 while open, falling to 0 as the page leaves.
    presence: f32,
    /// 0 at the upper half, 1 at the lower.
    scroll: Glide,
    reel: Glide,
    reel_target: f32,
    /// Middle and width of the marker.
    marker: [Glide; 3],
    viewer: Glide,
    /// The facts the page was last built from.
    built: String,
    game: String,
    arrivals: Arrivals,
}

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Motion>()
        .add_systems(Startup, setup.after(super::setup))
        .add_systems(Update, wheel.before(Draw))
        .add_systems(Update, (draw, pictures, travel, mark, fade).chain().in_set(Draw).after(super::switch));
}

fn setup(screens: Query<(Entity, &Screen)>, mut commands: Commands) {
    let full =
        || Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Page) else { return };
    commands.entity(root).with_children(|root| {
        root.spawn((Content, full(), UiTransform::default(), Pickable::IGNORE)).with_children(|content| {
            content.spawn((Body, full(), Pickable::IGNORE));
            content.spawn((
                Marker,
                Node { position_type: PositionType::Absolute, width: px(MARKER.x), height: px(MARKER.y), ..default() },
                BackgroundColor(Color::NONE),
                UiTransform::default(),
                Pickable::IGNORE,
            ));
        });
        root.spawn((
            Viewer,
            Click(Action::Back),
            Node { display: Display::None, ..full() },
            BackgroundColor(Color::NONE),
            UiTransform::default(),
            GlobalZIndex(30),
        ));
    });
}

const MARKER: Vec2 = Vec2::new(100.0, 4.0);

/// The mouse wheel moves between the strips, one step per nudge.
fn wheel(
    time: Res<Time>,
    wheel: Res<AccumulatedMouseScroll>,
    worker: Res<Worker>,
    mut app: ResMut<App>,
    mut rest: Local<f32>,
) {
    *rest -= time.delta_secs();
    if wheel.delta.y == 0.0 || *rest > 0.0 || Screen::of(&app) != Screen::Page || app.viewing {
        return;
    }
    *rest = 0.18;
    app.act(if wheel.delta.y > 0.0 { Action::Up } else { Action::Down }, &worker);
}

fn draw(
    app: Res<App>,
    mut motion: ResMut<Motion>,
    body: Single<Entity, With<Body>>,
    viewer: Single<Entity, With<Viewer>>,
    mut commands: Commands,
    mut seen: Local<u64>,
) {
    if !changed(&app, &mut seen) {
        return;
    }
    let open = Screen::of(&app) == Screen::Page;
    let opened = open && !motion.open;
    motion.open = open;
    let Some(game) = app.game().filter(|_| open) else { return };
    if opened {
        motion.age = 0.0;
        motion.arrivals = default();
        motion.scroll.stay(0.0);
        motion.reel.stay(0.0);
        motion.reel_target = 0.0;
    }

    let details = app.details.get(&game.id);
    let needs = app.needs.get(&game.id);
    let offers = app.offers(game);
    let beat = app.beat(game);
    let facts = format!("{game:?}{details:?}{needs:?}{offers:?}{beat:?}{:?}", app.shelf(game));
    if facts == motion.built {
        return;
    }
    // Only what is new fades in; the rest is replaced without a trace.
    if !opened && motion.game == game.id {
        let now = motion.age;
        let old = std::mem::take(&mut motion.built);
        let is_new = |fact: String| !old.contains(&fact);
        if is_new(format!("{details:?}")) {
            motion.arrivals.details = now;
        }
        if is_new(format!("{needs:?}")) {
            motion.arrivals.needs = now;
        }
        if is_new(format!("{beat:?}")) {
            motion.arrivals.beat = now;
        }
        if is_new(format!("{offers:?}")) {
            motion.arrivals.offers = now;
        }
    }
    motion.built = facts;
    motion.game = game.id.clone();

    let arrivals = motion.arrivals;
    commands.entity(*body).despawn_related::<Children>().with_children(|body| build::page(body, &app, game, arrivals));
    let shots = app.detail(game).map_or(&[][..], |d| &d.screenshots);
    commands.entity(*viewer).despawn_related::<Children>().with_children(|viewer| build::viewer(viewer, shots));
}

/// Fills in pictures as they finish loading.
fn pictures(
    motion: Res<Motion>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    mut art: ResMut<Art>,
    mut nodes: Query<(Ref<Picture>, &mut ImageNode, &mut Node, &mut Part)>,
) {
    if !motion.open {
        return;
    }
    let screen = window.size() / scale.0;
    for (picture, mut image, mut node, mut part) in &mut nodes {
        let (path, max) = match &*picture {
            Picture::Logo(path) => (path, 640),
            Picture::Shot(path) | Picture::Full(path) => (path, 1920),
        };
        let Some(handle) = art.get(path, max, &worker) else { continue };
        let Some(size) = images.get(&handle).map(|i| i.size_f32()).filter(|s| s.min_element() > 0.0) else { continue };
        let fresh = image.image != handle;
        if fresh {
            image.image = handle;
            if !picture.is_added() {
                part.since = part.since.max(motion.age);
            }
        }
        match &*picture {
            Picture::Logo(_) if fresh => {
                let size = size * (LOGO / size).min_element();
                (node.width, node.height) = (px(size.x), px(size.y));
            }
            // Fills the frame, cutting the edges of pictures with another shape.
            Picture::Shot(_) if fresh => {
                let kept = Vec2::new(size.x.min(size.y * 16.0 / 9.0), size.y.min(size.x * 9.0 / 16.0));
                image.rect = Some(Rect::from_center_size(size / 2.0, kept));
            }
            Picture::Full(_) => {
                let size = size * (screen / size).min_element();
                let place = (screen - size) / 2.0;
                let wanted = (px(place.x), px(place.y), px(size.x), px(size.y));
                if (node.left, node.top, node.width, node.height) != wanted {
                    (node.left, node.top, node.width, node.height) = wanted;
                }
            }
            _ => {}
        }
    }
}

/// Opening, closing, scrolling and sliding.
fn travel(
    time: Res<Time>,
    app: Res<App>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut motion: ResMut<Motion>,
    mut roots: Query<(&Screen, &mut Node), Without<Viewer>>,
    mut content: Single<&mut UiTransform, (With<Content>, Without<Viewer>, Without<Reel>)>,
    mut reels: Query<(&Reel, &mut UiTransform), Without<Viewer>>,
    viewer: Single<(&mut Node, &mut UiTransform, &mut BackgroundColor), With<Viewer>>,
) {
    let dt = time.delta_secs().min(0.05);
    let motion = &mut *motion;
    motion.age += dt;
    motion.presence = if motion.open { 1.0 } else { theme::approach(motion.presence, 0.0, 22.0, dt) };
    if motion.presence < 0.02 {
        motion.presence = 0.0;
        return;
    }
    // The page is still leaving after the library is back.
    if let Some((_, mut node)) = roots.iter_mut().find(|(s, _)| **s == Screen::Page)
        && node.display != Display::Flex
    {
        node.display = Display::Flex;
    }

    let screen = window.size() / scale.0;
    if motion.open {
        motion.scroll.to((app.strip != Strip::Buttons) as u8 as f32, 13.0, dt);
    }
    let arrive = ease(motion.age / 0.5);
    let distance = screen.y - PEEK - TOP;
    let grown = (0.93 + 0.07 * arrive) * (0.96 + 0.04 * motion.presence);
    content.set_if_neq(UiTransform {
        translation: Val2::px(0.0, -motion.scroll.at * distance),
        scale: Vec2::splat(grown),
        ..default()
    });

    for (reel, mut transform) in &mut reels {
        if app.strip == Strip::Screenshots {
            let room = (reel.length - (screen.x - 2.0 * theme::EDGE)).max(0.0);
            motion.reel_target = (app.focus as f32 * reel.step).min(room);
        }
        motion.reel.to(motion.reel_target, 14.0, dt);
        transform.set_if_neq(UiTransform::from_translation(Val2::px(-motion.reel.at, 0.0)));
    }

    let viewing = app.viewing && motion.open;
    motion.viewer.to(viewing as u8 as f32, 18.0, dt);
    let (mut node, mut transform, mut background) = viewer.into_inner();
    let display = if motion.viewer.at > 0.01 { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
    transform.set_if_neq(UiTransform::from_scale(Vec2::splat(0.94 + 0.06 * motion.viewer.at)));
    background.set_if_neq(BackgroundColor(theme::INK.with_alpha(motion.viewer.at)));
}

/// Moves the line to what is in focus.
fn mark(
    time: Res<Time>,
    app: Res<App>,
    mut motion: ResMut<Motion>,
    items: Query<(&Item, &ComputedNode, &UiGlobalTransform)>,
    content: Single<(&ComputedNode, &UiGlobalTransform), With<Content>>,
    marker: Single<(&mut UiTransform, &mut BackgroundColor), With<Marker>>,
) {
    let motion = &mut *motion;
    let dt = time.delta_secs().min(0.05);
    let (mut transform, mut color) = marker.into_inner();
    let alpha = ease((motion.age - 0.12) / 0.3) * motion.presence;
    color.set_if_neq(BackgroundColor(theme::LAMP.with_alpha(alpha)));

    let focus = Item(app.strip, app.focus);
    let Some((_, node, place)) = items.iter().find(|(i, node, _)| **i == focus && !node.is_empty()) else { return };
    if !motion.open {
        return;
    }
    let (page, origin) = *content;
    let unscaled = page.inverse_scale_factor;
    let Some(into_page) = origin.try_inverse() else { return };
    let middle = into_page.transform_point2(place.affine().translation) + page.size / 2.0;
    let slide = if app.strip == Strip::Screenshots { motion.reel.at - motion.reel_target } else { 0.0 };
    let targets =
        [middle.x * unscaled + slide, (middle.y + node.size.y / 2.0) * unscaled + 9.0, node.size.x * unscaled];
    for (glide, target) in motion.marker.iter_mut().zip(targets) {
        if motion.age < 0.1 { glide.stay(target) } else { glide.to(target, 24.0, dt) }
    }
    let [x, y, width] = motion.marker.map(|glide| glide.at);
    transform.set_if_neq(UiTransform {
        translation: Val2::px(x - MARKER.x / 2.0, y - MARKER.y / 2.0),
        scale: Vec2::new(width / MARKER.x, 1.0),
        ..default()
    });
}

/// Sets how clearly each part can be seen. Untouched while nothing is moving.
fn fade(
    time: Res<Time>,
    app: Res<App>,
    motion: Res<Motion>,
    mut parts: Query<(&mut Part, Option<&mut TextColor>, Option<(&mut ImageNode, &Picture)>)>,
) {
    if motion.presence == 0.0 {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let scroll = motion.scroll.at;
    let has_logo = parts.iter().any(|(_, _, picture)| {
        picture.is_some_and(|(i, p)| matches!(p, Picture::Logo(_)) && i.image != TRANSPARENT_IMAGE_HANDLE)
    });
    for (mut part, text, picture) in &mut parts {
        let light = part.wanted_light(&app);
        let lit = part.lit.map_or(light, |lit| theme::approach(lit, light, 16.0, dt));
        if part.lit != Some(lit) {
            part.lit = Some(lit);
        }
        let layer = match part.layer {
            // Gone before it reaches the tabs.
            Layer::Main => 1.0 - scroll * 5.0,
            Layer::TitleBehindLogo if has_logo => 0.0,
            Layer::TitleBehindLogo => ease((motion.age - 0.6) / 0.3) - scroll * 5.0,
            Layer::Peek => 1.0,
            Layer::More => scroll * 1.6 - 0.4,
            Layer::Viewer => motion.viewer.at,
        };
        let shown = layer.clamp(0.0, 1.0) * motion.presence * ease((motion.age - part.since) / 0.4);
        if let Some(mut text) = text {
            if text.0.alpha() != shown * lit {
                text.0.set_alpha(shown * lit);
            }
        } else if let Some((mut image, picture)) = picture {
            // Screenshots darken instead of letting the art behind them through.
            let color = match picture {
                Picture::Shot(_) => Color::srgba(lit, lit, lit, shown),
                _ => Color::WHITE.with_alpha(shown * lit),
            };
            if image.color != color {
                image.color = color;
            }
        }
    }
}

/// Fast at first, then settling. Takes and gives 0 to 1.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}
