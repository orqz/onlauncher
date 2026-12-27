//! Everything about one game, in two parts that move into each other.
//!
//! The selected game on the left belongs to the home screen and stays where it is when the page opens; `front.rs`
//! only moves it. The three small screenshots of the first part are the large ones of the second.
mod cards;
mod front;
mod panel;
mod place;
mod shots;
mod trailer;
mod viewer;
mod words;
mod yours;

pub use front::{MoreButtons, PlaySpot, Recedes};
pub use words::shorten;

use super::{Draw, Screen, Slide, home::Home, unit};
use crate::{
    backdrop::{Boot, INSET, Stage},
    motion::{Feel, Spring, Still},
    parts::{Fade, Pose, at, filling, plate},
    state::{App, Button, Strip},
};
use bevy::prelude::*;
use place::Room;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Motion>()
        .init_resource::<yours::Icons>()
        .add_systems(Startup, setup.after(super::setup))
        .add_systems(
            Update,
            (
                (advance, front::buttons, front::ready, front::title, front::travel).chain().run_if(front_shown),
                (
                    shots::update,
                    cards::update,
                    yours::systems(),
                    travel_plate,
                    panel::update,
                    viewer::update,
                    trailer::update,
                )
                    .chain()
                    .run_if(shown),
            )
                .chain()
                .in_set(Draw)
                .after(Home)
                .after(super::switch),
        );
}

/// The nodes that are always there, from back to front.
#[derive(Resource, Clone, Copy)]
struct Nodes {
    /// The inside of the window. Whatever reaches over its edge is cut off.
    window: Entity,
    cards: Entity,
    plate: Entity,
    shots: Entity,
    /// The dark copy of the cards, which shows only where the plate is.
    covered: Entity,
    /// Those of the third part.
    yours: yours::Layers,
    viewer: Entity,
}

#[derive(Resource, Default)]
struct Motion {
    room: Room,
    /// Pixels per unit.
    unit: f32,
    open: bool,
    /// The game that the page is about, also while it leaves.
    game: String,
    /// Seconds since the page opened.
    age: f32,
    /// 0 in the first part, 1 in the second.
    down: Spring,
    /// How blurred the art is. Mostly the same, but it also clears up when another screen comes.
    soft: Spring,
    /// The third part: 0 above it, 1 in it. Then the list of achievements.
    deep: Spring,
    list: Spring,
    /// 0 while nothing may travel.
    far: f32,
    /// Where the logo in the top row ends.
    head: f32,
    /// 1 when the first part shows one screenshot less, for a longer row of buttons.
    fewer: Spring,
    reel: Spring,
    reel_goal: f32,
    /// What is in focus, and where it is now.
    focus: Option<Focus>,
}

/// The place of the thing in focus, for the plate.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Focus {
    item: (Strip, usize),
    place: Rect,
    radius: f32,
    press: f32,
}

impl Motion {
    fn down(&self) -> f32 {
        self.down.at.clamp(0.0, 1.0)
    }
}

fn setup(screens: Query<(Entity, &Screen)>, mut commands: Commands) {
    let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Page) else { return };
    let inside = Node {
        position_type: PositionType::Absolute,
        left: px(INSET),
        right: px(INSET),
        top: px(INSET),
        bottom: px(INSET),
        overflow: Overflow::clip(),
        ..default()
    };
    let window = commands.spawn((inside, Pickable::IGNORE, ChildOf(root))).id();
    let layer = |commands: &mut Commands| {
        commands.spawn((filling(), Pose::default(), Fade(1.0), Pickable::IGNORE, ChildOf(window))).id()
    };
    let cards = layer(&mut commands);
    let between = |commands: &mut Commands| [(); 3].map(|()| layer(commands));
    let (yours, [white, shots, covered]) = yours::layers(&mut commands, layer, between);
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, 0.0), 0.0), Fade(0.0), ChildOf(white))).id();
    commands.entity(covered).insert(crate::parts::Covered(plate));
    yours.cover(&mut commands, plate);
    let viewer = commands.spawn((filling(), Pickable::IGNORE, GlobalZIndex(30), ChildOf(root))).id();
    commands.insert_resource(Nodes { window, cards, plate, shots, covered, yours, viewer });
}

fn shown(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Page && slide.seen() > 0.0);
    boot.ready() && (leaving || Screen::of(&app) == Screen::Page)
}

fn front_shown(boot: Res<Boot>, screens: Query<(&Screen, &Slide)>) -> bool {
    boot.ready() && screens.iter().any(|(screen, slide)| *screen == Screen::Front && slide.seen() > 0.0)
}

/// Moves from one part to the other.
fn advance(
    time: Res<Time>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(&Screen, &Slide)>,
    mut app: ResMut<App>,
    mut stage: ResMut<Stage>,
    mut motion: ResMut<Motion>,
) {
    let dt = time.delta_secs().min(0.05);
    motion.room = Room(window.size() / scale.0 - 2.0 * INSET);
    motion.unit = unit(&window, &scale);
    motion.age += dt;

    let open = Screen::of(&app) == Screen::Page;
    if open && !motion.open {
        // Going back in while the page still leaves carries on from there.
        let gone = screens.iter().any(|(screen, slide)| *screen == Screen::Page && slide.seen() < 0.02);
        if gone {
            motion.down = Spring::rest(0.0);
            (motion.deep, motion.list) = default();
        }
        motion.reel = Spring::rest(0.0);
        motion.reel_goal = 0.0;
        motion.focus = None;
        motion.age = 0.0;
    }
    motion.open = open;
    if let Some(game) = app.game().filter(|_| open)
        && motion.game != game.id
    {
        motion.game = game.id.clone();
    }

    if open {
        let fewer = (motion.room.is_tight() && app.buttons().contains(&Button::Prices)) as u8 as f32;
        if motion.age == 0.0 {
            motion.fewer = Spring::rest(fewer);
        }
        motion.fewer.follow(fewer, still.feel(Feel::SOFT), dt);
    }

    let lower = open && app.strip != Strip::Buttons;
    // Another screen takes the page away as it is.
    if open || app.tab == crate::state::Tab::Library {
        motion.down.follow(lower as u8 as f32, still.feel(Feel::SOFT), dt);
    } else if screens.iter().any(|(screen, slide)| *screen == Screen::Front && slide.seen() < 0.02) {
        motion.down = Spring::rest(0.0);
    }
    motion.soft.follow(lower as u8 as f32, Feel::SOFT, dt);
    let soft = motion.soft.at.clamp(0.0, 1.0);
    (stage.blur, stage.veil) = (stage.blur.max(soft), stage.veil.max(Vec2::splat(0.62 * soft)));

    let offers = motion.room.offers(cards::times_expected(&app));
    if app.page.offers != offers {
        app.page.offers = offers;
    }
}

/// The plate goes with what it lies under, and travels when the focus changes.
#[derive(Default)]
struct Travel {
    last: Option<Focus>,
    /// Way left: two corners and the radius.
    left: [Spring; 5],
}

fn travel_plate(
    time: Res<Time>,
    still: Res<Still>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    mut plates: Query<(&mut Node, &mut Pose, &mut Fade)>,
    mut travel: Local<Travel>,
) {
    let Ok((mut node, mut pose, mut fade)) = plates.get_mut(nodes.plate) else { return };
    let Some(focus) = motion.focus else {
        travel.last = None;
        fade.set_if_neq(Fade(0.0));
        // Without a size there is no place for dark copies to show in.
        size(&mut node, Vec2::ZERO, 0.0);
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let edges =
        |focus: Focus| [focus.place.min.x, focus.place.min.y, focus.place.max.x, focus.place.max.y, focus.radius];
    // The way to go is what separates the old thing from the new one, both where they are now.
    match travel.last {
        Some(last) if last.item != focus.item => {
            for ((left, old), new) in travel.left.iter_mut().zip(edges(last)).zip(edges(focus)) {
                left.at += old - new;
            }
        }
        Some(_) => {}
        None => travel.left = default(),
    }
    travel.last = Some(focus);
    for left in &mut travel.left {
        left.follow(0.0, still.feel(Feel::from(19.0)), dt);
    }
    // The wheel is faster than the plate, which waits at the edge of the list instead of leaving it.
    if let Some((top, bottom)) = yours::limits(&focus, motion.room) {
        let (above, below) =
            (top - focus.place.min.y - travel.left[1].at, focus.place.max.y + travel.left[3].at - bottom);
        let back = above.max(0.0) - below.max(0.0);
        travel.left[1].at += back;
        travel.left[3].at += back;
    }
    let mut now = edges(focus);
    now.iter_mut().zip(&travel.left).for_each(|(edge, left)| *edge += left.at);
    let [left, top, right, bottom, radius] = now;
    size(&mut node, Vec2::new(right - left, bottom - top).max(Vec2::ZERO), radius);
    pose.set_if_neq(Pose { at: Vec2::new(left, top), press: focus.press, ..*pose });
    // Under the first screenshot nobody sees it, so it is there before it is needed.
    fade.set_if_neq(Fade((motion.down() * 5.0).min(1.0)));
}

/// Changes the size of a node that lies on nothing else, and only when it has to.
fn size(node: &mut Mut<Node>, size: Vec2, radius: f32) {
    // Two edges that move together differ by a hair in every frame, and each new size costs a new layout.
    let even = |value: f32| px((value * 32.0).round() / 32.0);
    let wanted = (even(size.x), even(size.y), BorderRadius::all(even(radius)));
    if (node.width, node.height, node.border_radius) != wanted {
        (node.width, node.height, node.border_radius) = wanted;
    }
}
