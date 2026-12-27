//! What the page does with the selected game on the left: buttons of its own next to Play, and the way to the top
//! row, where the logo and Play stand above the second part.
use super::{
    Motion, Nodes,
    place::{BESIDE, EDGE, HEAD, Room, TOP, early},
};
use crate::{
    art::Art,
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring},
    parts::{Drawn, Fade, Flow, Icon, Inside, Paint, Pose, Press, Word, icon, light_up, pill, second_button},
    state::{Action, App, Button},
    theme::{self, English, text},
    views::{GameLogo, PlayButton, home::words::fit},
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::Shelf;

/// Goes away on the way to the second part.
#[derive(Component)]
#[require(Pose, Fade)]
pub struct Recedes;

/// Holds Play, and takes it to the top row.
#[derive(Component)]
#[require(Pose, Fade)]
pub struct PlaySpot;

/// The row of buttons after Play.
#[derive(Component)]
pub struct MoreButtons;

/// The title in the top row, for games without a logo.
#[derive(Component)]
pub struct TopTitle;

/// Largest size of the logo in the top row, and the space between it and Play.
const LOGO: Vec2 = Vec2::new(300.0, HEAD);
const GAP: f32 = 44.0;
const TITLE: f32 = 440.0;
/// How far the rest moves up while it fades.
const AWAY: f32 = 300.0;

/// Whether there is no room for the word of the last button next to all screenshots.
fn is_long(app: &App, shelf: &str, room: Room) -> bool {
    let words = app.buttons().into_iter().map(|button| match button {
        Button::Play => "Play",
        Button::Favourite => "Favourite",
        Button::Shelf => shelf,
        Button::Trailer => "Trailer",
        Button::Prices => "Prices",
        Button::Options => "Options",
    });
    // Close enough for every language.
    let wide = |words: &str| crate::words::say(words).chars().count() as f32 * 14.0 + 78.0;
    EDGE + words.map(wide).sum::<f32>() + BESIDE > room.shots(0.0).1.x
}

/// Shelf, trailer, prices and options.
#[derive(Default)]
pub struct Extra {
    shelf: Option<(Entity, Spring)>,
    trailer: Option<(Entity, Spring)>,
    prices: Option<(Entity, Spring)>,
    options: Option<(Entity, Spring)>,
    /// The options are only an icon.
    short: bool,
}

pub fn buttons(
    time: Res<Time>,
    app: Res<App>,
    row: Option<Single<Entity, With<MoreButtons>>>,
    children: Query<&Children>,
    mut words: Query<&mut Word>,
    mut nodes: Query<&mut Node>,
    areas: Query<(&ComputedNode, &UiGlobalTransform, &Pose)>,
    motion: Res<Motion>,
    mut flows: Query<&mut Flow>,
    mut presses: Query<&mut Press>,
    mut paints: Query<&mut Paint>,
    mut commands: Commands,
    mut extra: Local<Extra>,
) {
    let Some(row) = row else { return };
    let dt = time.delta_secs().min(0.05);
    let game = app.game().filter(|_| app.page_open);
    let shelf = game.map(|game| match app.shelf(game) {
        Shelf::None => "No shelf",
        Shelf::Backlog => "Backlog",
        Shelf::Playing => "Playing",
        Shelf::Finished => "Finished",
    });
    let trailer = app.buttons().contains(&Button::Trailer).then_some("Trailer").filter(|_| game.is_some());
    let prices = app.buttons().contains(&Button::Prices).then_some("Prices").filter(|_| game.is_some());
    let Extra { shelf: first, trailer: second, prices: third, options: fourth, short } = &mut *extra;
    let long = is_long(&app, shelf.unwrap_or_default(), motion.room);
    // When that changes the old one goes first.
    let same = *short == long || fourth.is_none();
    *short = long;
    let options = app.buttons().contains(&Button::Options).then_some("Options").filter(|_| game.is_some() && same);
    let all = [
        (first, shelf, Icon::Shelf, Button::Shelf, Action::Shelf),
        (second, trailer, Icon::Trailer, Button::Trailer, Action::Trailer),
        (third, prices, Icon::Deals, Button::Prices, Action::Prices),
        (fourth, options, Icon::Settings, Button::Options, Action::Options),
    ];
    let mut new = false;
    for (order, (slot, name, picture, button, action)) in all.into_iter().enumerate() {
        match (&mut *slot, name) {
            (None, Some(name)) => {
                let arrive = Flow::arrive(5 + order * 2, Vec2::new(-40.0, 0.0));
                let node = if button == Button::Options && long {
                    let node = Node {
                        width: px(66),
                        height: px(66),
                        margin: px(-12).left(),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        flex_shrink: 0.0,
                        ..default()
                    };
                    let inside = (icon(picture, 32.0, theme::WHITE), Inside);
                    let button = (
                        pill(node, theme::WHITE.with_alpha(0.0)),
                        Press::default(),
                        Click(action),
                        arrive,
                        ChildOf(*row),
                    );
                    commands.spawn(button).with_child(inside).id()
                } else {
                    let mut button =
                        commands.spawn((second_button(name, picture), Click(action), arrive, ChildOf(*row)));
                    // Their round ends show only in focus, so without this the words stand too far apart.
                    button.entry::<Node>().and_modify(|mut node| node.margin = px(-20).left());
                    button.id()
                };
                *slot = Some((node, Spring::default()));
                new = true;
            }
            (Some((entity, _)), None) => {
                if let Ok(mut flow) = flows.get_mut(*entity) {
                    flow.leave(3 - order, Vec2::new(-40.0, 0.0));
                }
                // It goes from where it stands, although the words before it change their width.
                if let (Ok((button, place, pose)), Ok((all, start, _))) = (areas.get(*entity), areas.get(*row))
                    && let Ok(mut node) = nodes.get_mut(*entity)
                {
                    let unit = motion.unit.max(0.01);
                    let ((middle, wide), (center, room)) = (area(button, place, unit), area(all, start, unit));
                    node.position_type = PositionType::Absolute;
                    node.margin = UiRect::ZERO;
                    node.left = px(middle.x - wide.x / 2.0 - pose.drift.x - (center.x - room.x / 2.0));
                }
                *slot = None;
            }
            (Some((entity, light)), Some(name)) => {
                let focused = app.button() == Some(button);
                light.follow(focused as u8 as f32, Feel::QUICK, dt);
                light_up(*entity, light.at.clamp(0.0, 1.0), &mut paints, &children);
                if focused
                    && app.page.tap
                    && let Ok(mut press) = presses.get_mut(*entity)
                {
                    press.tap();
                }
                for part in children.iter_descendants(*entity) {
                    // Room for the longest word, so that the next button stays where it is.
                    if button == Button::Shelf
                        && words.contains(part)
                        && let Ok(mut node) = nodes.get_mut(part)
                        && node.min_width != px(104)
                    {
                        node.min_width = px(104);
                    }
                    if let Ok(mut word) = words.get_mut(part)
                        && word.now != name
                    {
                        word.now = name.into();
                    }
                }
            }
            (None, None) => {}
        }
    }
    // The others can come later, when more is known about the game, but stand before it.
    if new && let Some((options, _)) = extra.options {
        commands.entity(*row).insert_child(usize::MAX, options);
    }
}

/// Play is see-through while something is missing, and installs what is not there yet.
pub fn ready(
    time: Res<Time>,
    app: Res<App>,
    play: Option<Single<(Entity, &Children, &PlayButton)>>,
    parts: Query<&Children>,
    mut texts: Query<(&mut Text, &mut English)>,
    mut drawn: Query<&mut Drawn>,
    mut paints: Query<&mut Paint>,
    mut missing: Local<f32>,
    mut installs: Local<bool>,
) {
    let Some(play) = play else { return };
    let (button, children, state) = *play;
    let wanted = app.game().is_some_and(|game| app.page_open && app.missing(game));
    *missing = theme::approach(*missing, wanted as u8 as f32, 10.0, time.delta_secs().min(0.05));
    let fill = theme::WHITE.with_alpha(1.0 - 0.88 * *missing);
    let word = theme::DARK.mix(&theme::WHITE.with_alpha(0.62), *missing).mix(&theme::WHITE, state.filled);
    let now = app.page_open && app.installs();
    if app.page_open && *installs != now {
        *installs = now;
        for part in parts.iter_descendants(button) {
            if let Ok((mut word, mut english)) = texts.get_mut(part) {
                english.0 = if now { "Install" } else { "Play" }.into();
                word.0 = crate::words::say(&english.0);
            } else if let Ok(mut icon) = drawn.get_mut(part) {
                icon.set(if now { Icon::Download } else { Icon::Play });
            }
        }
    }
    let word_at = children.iter().find(|part| texts.contains(*part));
    for (part, color) in [(Some(button), fill), (word_at, word)] {
        if let Some(mut paint) = part.and_then(|part| paints.get_mut(part).ok()) {
            paint.set_if_neq(Paint(color));
        }
    }
}

/// Large letters would look rough when they are made small, so the top row has a title of its own size.
pub fn title(
    app: Res<App>,
    art: Res<Art>,
    nodes: Res<Nodes>,
    mut commands: Commands,
    mut shown: Local<Option<(String, Entity)>>,
) {
    let game = app.game().filter(|_| app.page_open || app.options.is_some());
    let Some(game) = game else { return };
    let has_logo = app.logo(game).is_some_and(|path| !art.failed(&path));
    let wanted = (!has_logo).then_some(&game.title);
    if wanted == shown.as_ref().map(|(title, _)| title) {
        return;
    }
    if let Some((_, old)) = shown.take() {
        commands.entity(old).despawn();
    }
    let Some(title) = wanted else { return };
    let (words, size) = fit(&crate::words::name(title), TITLE, &[(40.0, 1), (32.0, 1), (26.0, 2)]);
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(EDGE),
        top: px(TOP),
        height: px(HEAD),
        max_width: px(TITLE),
        align_items: AlignItems::Center,
        ..default()
    };
    let words = (text(words, size, 800, Color::NONE), LineHeight::RelativeToFont(1.1), Paint(theme::WHITE));
    let top = commands
        .spawn((node, TopTitle, Pose::default(), Fade(0.0), Pickable::IGNORE, ChildOf(nodes.window)))
        .with_child(words)
        .id();
    *shown = Some((title.clone(), top));
}

/// Middle and size of a node in layout units.
fn area(node: &ComputedNode, place: &UiGlobalTransform, unit: f32) -> (Vec2, Vec2) {
    (place.translation / unit, node.size / unit)
}

pub fn travel(
    mut motion: ResMut<Motion>,
    mut logos: Query<(&ComputedNode, &mut Pose, &ChildOf), (With<GameLogo>, Without<Recedes>, Without<PlaySpot>)>,
    spot: Option<
        Single<
            (&ComputedNode, &mut Pose, &ChildOf, &mut Fade, &mut Visibility),
            (With<PlaySpot>, Without<Recedes>, Without<TopTitle>),
        >,
    >,
    areas: Query<(&ComputedNode, &UiGlobalTransform)>,
    mut titles: Query<(&ComputedNode, &mut Fade), (With<TopTitle>, Without<Recedes>)>,
    mut away: Query<(&mut Pose, &mut Fade, &mut Visibility), With<Recedes>>,
    mut last: Local<f32>,
) {
    // Ahead of the large screenshot, which would cover Play otherwise.
    let down = early(motion.down());
    let unit = motion.unit.max(0.01);
    let left = INSET + EDGE;
    let middle = INSET + TOP + HEAD / 2.0;
    let move_to = |pose: &mut Mut<Pose>, from: Vec2, to: Vec2, size: f32, aside: f32| {
        let wanted =
            Pose { at: (to - from) * Vec2::new(aside, down), scale: Vec2::splat(1.0 + (size - 1.0) * down), ..**pose };
        pose.set_if_neq(wanted);
    };

    let mut head = 0.0;
    for (node, mut pose, parent) in &mut logos {
        let size = node.size / unit;
        let Ok((block, place)) = areas.get(parent.parent()) else { continue };
        if size.min_element() <= 0.0 {
            continue;
        }
        let (center, room) = area(block, place, unit);
        // It stands in the lower left corner of its block, moved out by the space around its letters.
        let from = Vec2::new(center.x - room.x / 2.0 - 4.0 + size.x / 2.0, center.y + room.y / 2.0 - size.y / 2.0);
        let small = (LOGO / size).min_element();
        head = size.x * small;
        move_to(&mut pose, from, Vec2::new(left + head / 2.0, middle), small, down);
    }
    for (node, mut fade) in &mut titles {
        if head == 0.0 {
            head = node.size.x / unit;
        }
        fade.set_if_neq(Fade((down * 2.5 - 1.5).max(0.0)));
    }

    if let Some(spot) = spot {
        let (node, mut pose, parent, mut fade, mut visibility) = spot.into_inner();
        // The list of achievements has its filters there.
        fade.set_if_neq(Fade(motion.play()));
        visibility.set_if_neq(if motion.play() == 0.0 { Visibility::Hidden } else { Visibility::Inherited });
        if let Ok((row, place)) = areas.get(parent.parent()) {
            let (center, room) = area(row, place, unit);
            motion.buttons = center.x + room.x / 2.0 - INSET;
            let size = node.size / unit;
            let small = HEAD / size.y.max(1.0);
            let from = Vec2::new(center.x - room.x / 2.0 + size.x / 2.0, center.y);
            // Sideways first, around the end of the logo.
            let to = Vec2::new(left + head + GAP + size.x * small / 2.0, middle);
            move_to(&mut pose, from, to, small, early(down));
        }
    }

    motion.head = EDGE + head + GAP;

    // New words can come in while the rest is away, so this also runs at rest.
    if down == 0.0 && *last == 0.0 {
        return;
    }
    *last = down;
    let seen = Fade((1.0 - down * 4.0).max(0.0));
    for (mut pose, mut fade, mut visibility) in &mut away {
        let at = Vec2::new(0.0, -AWAY * down);
        if pose.at != at {
            pose.at = at;
        }
        fade.set_if_neq(seen);
        // What can't be seen can't be clicked either.
        visibility.set_if_neq(if seen.0 == 0.0 { Visibility::Hidden } else { Visibility::Inherited });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_is_still_known_in_english() {
        let state = crate::state::yours_tests::page(onlauncher_core::achievements::Achievements::None, 0);
        let mut app = crate::views::parts::tests::stage(state, crate::views::Screen::Page);
        app.add_systems(Update, ready);
        app.world_mut().spawn(PlayButton::default()).with_child(text("Play", 26.0, 700, theme::DARK));
        for (installed, word) in [(0, "Install"), (1, "Play")] {
            app.world_mut().resource_mut::<App>().installed = installed;
            app.update();
            let (said, english) = app.world_mut().query::<(&Text, &English)>().single(app.world()).unwrap();
            assert_eq!((said.0.as_str(), english.0.as_str()), (crate::words::say(word).as_str(), word));
        }
    }
}
