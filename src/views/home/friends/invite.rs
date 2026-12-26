//! What the panel says before any friends are connected: a fan of covers, two lines and a button.
use crate::{
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fit, Flow, Line, Paint, Picture, Pose, Press, at, filling, label, picture, pill},
    state::{Action, App, Zone},
    theme,
    views::home::Target,
};
use bevy::prelude::*;

pub const SIZE: Vec2 = Vec2::new(356.0, 396.0);
/// The middle of the fan.
const MIDDLE: Vec2 = Vec2::new(SIZE.x / 2.0, 109.0);

pub struct Invite {
    pub root: Entity,
    /// Covers from left to right.
    covers: [(Entity, Entity); 3],
    button: Entity,
    /// How far the fan has opened, and how much the button is in focus.
    fan: Spring,
    lit: Spring,
}

pub fn spawn(commands: &mut Commands, panel: Entity) -> Invite {
    let node = Node { left: Val::Auto, right: px(0), ..at(0.0, 0.0, SIZE.x, SIZE.y) };
    let root = commands.spawn((node, Flow::arrive(0, Vec2::ZERO), Pickable::IGNORE, ChildOf(panel))).id();
    let mut cover = |size: Vec2, name: &str| {
        let place = MIDDLE - size / 2.0;
        let round = || BorderRadius::all(px(16));
        let node = Node { border_radius: round(), ..at(place.x, place.y, size.x, size.y) };
        // The ring keeps the covers apart.
        let ring = Outline { width: px(5), offset: px(0), color: Color::NONE };
        let holder =
            (node, BackgroundColor(Color::NONE), Paint(theme::tint(name)), ring, Line(theme::DARK), Pose::default());
        let holder = commands.spawn((holder, Pickable::IGNORE, ChildOf(root))).id();
        let node = Node { border_radius: round(), ..filling() };
        let picture = commands.spawn((picture(None, 220, Fit::Cover(size.x / size.y), node), ChildOf(holder))).id();
        (holder, picture)
    };
    let side = Vec2::new(84.0, 109.0);
    let (left, right) = (cover(side, "left"), cover(side, "right"));
    let covers = [left, cover(Vec2::new(100.0, 130.0), "middle"), right];

    let line = |top: f32, height: f32| Node {
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..at(0.0, top, SIZE.x, height)
    };
    commands.spawn((line(200.0, 34.0), Pickable::IGNORE, ChildOf(root))).with_child(label(
        "See who is playing",
        27.0,
        700,
        theme::WHITE,
    ));
    commands.spawn((line(242.0, 28.0), Pickable::IGNORE, ChildOf(root))).with_child(label(
        "Bring your Steam friends here.",
        20.0,
        500,
        theme::MUTED,
    ));
    let node = Node {
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..at(32.0, 296.0, SIZE.x - 64.0, 68.0)
    };
    let ring = Outline { width: px(3), offset: px(5), color: Color::NONE };
    let button = (
        pill(node, theme::WHITE),
        Press::default(),
        ring,
        Line(Color::NONE),
        Click(Action::Connect),
        Target(Zone::Friends),
    );
    let button = commands.spawn((button, ChildOf(root))).with_child(label("Connect", 24.0, 700, theme::DARK)).id();
    Invite { root, covers, button, fan: default(), lit: default() }
}

pub fn update(
    invite: &mut Invite,
    app: &App,
    still: Still,
    dt: f32,
    poses: &mut Query<&mut Pose>,
    lines: &mut Query<&mut Line>,
    pictures: &mut Query<&mut Picture>,
) {
    let focus = (app.zone == Zone::Friends && !app.menu) as u8 as f32;
    invite.lit.follow(focus, still.feel(Feel::POP), dt);
    let mut covers = app.shown.iter().filter_map(|&at| app.cover(&app.games[at]));
    // The middle one is in front and the first to look at.
    for side in [1, 0, 2] {
        let Some(path) = covers.next() else { break };
        if let Ok(mut picture) = pictures.get_mut(invite.covers[side].1)
            && picture.path() != Some(&path)
        {
            picture.set(Some(path));
        }
    }
    // Opens like a hand of cards, and a little further when the button is in focus.
    if !app.loading {
        invite.fan.follow(1.0 + 0.16 * focus, still.feel(Feel::POP), dt);
    }
    for (at, (holder, _)) in invite.covers.iter().enumerate() {
        let side = at as f32 - 1.0;
        if let Ok(mut pose) = poses.get_mut(*holder) {
            let place = Vec2::new(side * 64.0, 0.0) * invite.fan.at;
            pose.set_if_neq(Pose { at: place, tilt: side * invite.fan.at * 9f32.to_radians(), ..*pose });
        }
    }
    if let Ok(mut pose) = poses.get_mut(invite.button) {
        // It is white already, so a ring and some size show that it is in focus.
        let scale = Vec2::splat(1.0 + 0.03 * invite.lit.at);
        pose.set_if_neq(Pose { scale, ..*pose });
    }
    if let Ok(mut ring) = lines.get_mut(invite.button) {
        ring.set_if_neq(Line(theme::WHITE.with_alpha(invite.lit.at.clamp(0.0, 1.0))));
    }
}
