//! Everything about one game, in parts below each other that turn into one another.
//!
//! The selected game on the left belongs to the home screen and does not move when the page opens; `front.rs` only
//! animates it. The three small screenshots of the first part are the large ones of the second.
mod cards;
mod front;
mod more;
mod own;
mod panel;
mod place;
mod reader;
mod shots;
mod trailer;
mod viewer;
mod words;
mod yours;

pub use front::{MoreButtons, PlaySpot, Recedes};
pub use words::shorten;

use super::{Draw, Screen, Slide, home::Home, unit};
use crate::{
    backdrop::{INSET, Stage},
    motion::{Feel, Spring, Still, passed},
    parts::{Fade, Paint, Pose, at, filling, fit, label, plate},
    state::{App, Strip},
    theme::text,
    views::drawn,
};
use bevy::{prelude::*, text::LineHeight};
use place::Room;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Motion>()
        .init_resource::<yours::Icons>()
        .add_systems(Startup, setup.after(super::setup))
        .add_systems(
            Update,
            (
                (advance, front::buttons, front::ready, front::title, front::travel)
                    .chain()
                    .run_if(drawn(Screen::Front)),
                (
                    shots::update,
                    cards::update,
                    yours::systems(),
                    own::update,
                    more::update,
                    travel_plate,
                    panel::update,
                    reader::update,
                    viewer::update,
                    trailer::update,
                )
                    .chain()
                    .run_if(drawn(Screen::Page)),
            )
                .chain()
                .in_set(Draw)
                .after(Home)
                .after(super::switch),
        );
}

/// How far the plate extends beyond the edge of a picture.
const RING: f32 = 8.0;
/// The distance that new parts rise.
const FROM: Vec2 = Vec2::new(0.0, 26.0);

#[derive(Resource, Clone, Copy)]
struct Nodes {
    /// The inside of the window, which clips its content.
    window: Entity,
    cards: Entity,
    plate: Entity,
    shots: Entity,
    /// The dark copy of the cards, which is only visible on the plate.
    covered: Entity,
    /// The layers of the third part.
    yours: yours::Layers,
    viewer: Entity,
}

#[derive(Resource, Default)]
struct Motion {
    room: Room,
    /// Pixels per unit.
    unit: f32,
    open: bool,
    /// The game of the page, also while it leaves.
    game: String,
    /// Seconds since the page opened.
    age: f32,
    /// 0 in the first part, 1 in the second.
    down: Spring,
    /// The blur of the art. Follows the page, but it also gets sharp when another screen comes.
    soft: Spring,
    /// The third part: 0 above it, 1 in it. The next one is the list of achievements.
    deep: Spring,
    list: Spring,
    /// The fourth part, below the third.
    last: Spring,
    /// Beyond the third part: in the user's own pictures or below them.
    past: Spring,
    /// The scroll position of those pictures, and their offset from their place.
    own: Vec2,
    /// 0 with reduced motion, 1 otherwise.
    far: f32,
    /// Right end of the buttons of the first part, and the corner of the screenshots that make room for them.
    buttons: f32,
    first: [Spring; 2],
    /// Right end of the logo in the top row.
    head: f32,
    reel: Spring,
    reel_goal: f32,
    /// The element in focus, and its current place.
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

/// Moves from one part to the next.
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
    let dt = passed(&time);
    motion.room = Room(window.size() / scale.0 - 2.0 * INSET);
    motion.unit = unit(&window, &scale);
    motion.age += dt;

    let open = Screen::of(&app) == Screen::Page;
    if open && !motion.open {
        // Opening it again while it still leaves continues from there.
        let gone = screens.iter().any(|(screen, slide)| *screen == Screen::Page && slide.seen() < 0.02);
        if gone {
            motion.down = Spring::rest(0.0);
            (motion.deep, motion.list, motion.last, motion.past) = default();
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

    let lower = open && app.strip != Strip::Buttons;
    let options = app.options.is_some();
    // Another screen hides the page as it is.
    if open || options || app.tab == crate::state::Tab::Library {
        motion.down.follow((lower || options) as u8 as f32, still.feel(Feel::SOFT), dt);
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

/// The plate moves with the element in focus, and glides when the focus changes.
#[derive(Default)]
struct Travel {
    last: Option<Focus>,
    /// Remaining distance: two corners and the radius.
    left: [Spring; 5],
    /// How far it has faded out, once the page closes.
    gone: Spring,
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
        // Without a size the dark copies are not visible anywhere.
        size(&mut node, Vec2::ZERO, 0.0);
        return;
    };
    let dt = passed(&time);
    if motion.open {
        travel.gone = Spring::rest(0.0);
    } else if focus.item.0 == Strip::Screenshots {
        // The picture has its own frame now.
        travel.gone = Spring::rest(1.0);
    } else {
        // Before the card on it gets transparent, or an empty frame would remain.
        travel.gone.follow(1.0, Feel::from(60.0), dt);
    }
    let edges =
        |focus: Focus| [focus.place.min.x, focus.place.min.y, focus.place.max.x, focus.place.max.y, focus.radius];
    // The distance is the difference between the old element and the new one, both at their current places.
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
    let there = 1.0 - travel.gone.at;
    let area = if there > 0.05 { Vec2::new(right - left, bottom - top).max(Vec2::ZERO) } else { Vec2::ZERO };
    size(&mut node, area, radius);
    pose.set_if_neq(Pose { at: Vec2::new(left, top), press: focus.press, ..*pose });
    // Hidden behind the first screenshot, so it is there before it is needed.
    fade.set_if_neq(Fade((motion.down() * 5.0).min(1.0) * there));
}

/// Changes the size of a node without a position of its own, and only when necessary.
fn size(node: &mut Mut<Node>, size: Vec2, radius: f32) {
    // Two edges that move together differ slightly in every frame, and each new size needs a new layout.
    let even = |value: f32| px((value * 32.0).round() / 32.0);
    let wanted = (even(size.x), even(size.y), BorderRadius::all(even(radius)));
    if (node.width, node.height, node.border_radius) != wanted {
        (node.width, node.height, node.border_radius) = wanted;
    }
}

/// A large text, and its label below it.
fn fact(column: &mut ChildSpawnerCommands, word: &str, about: &'static str, wide: f32, colors: [Color; 2]) {
    let (word, size) = fit(word, wide, &[62.0, 50.0, 42.0, 36.0, 32.0].map(|size| (size, 1)));
    let big = text(word, size, 800, Color::NONE);
    column.spawn((big, TextLayout::no_wrap(), LineHeight::RelativeToFont(1.0), Paint(colors[0])));
    column.spawn(label(about, 23.0, 600, colors[1]));
}

/// The page on a wide screen, without a window.
#[cfg(test)]
fn staged(state: App) -> bevy::app::App {
    let mut app = super::testing::stage(state, Screen::Page);
    let room = Room(Vec2::new(2544.0, 1044.0));
    app.init_resource::<yours::Icons>()
        .insert_resource(Motion { open: true, unit: 1.0, room, game: "steam:7".into(), ..default() })
        .add_systems(Startup, setup);
    app
}
