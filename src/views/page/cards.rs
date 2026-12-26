//! Below the screenshots: how long the game takes, and what it costs.
use super::{
    Focus, Motion, Nodes,
    place::{HEADING, Room},
};
use crate::{
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fade, Flow, Icon, Paint, Pose, Press, at, icon, label},
    state::{Action, App, Below, Strip},
    theme::{self, text},
    views::parts::{Cut, store},
};
use bevy::{ecs::hierarchy::ChildSpawnerCommands, prelude::*, text::LineHeight};
use onlauncher_core::{Game, meta};

const RADIUS: f32 = 26.0;
const CARD: Color = Color::srgba(1.0, 1.0, 1.0, 0.055);
/// Good news in numbers, on dark and on white.
const SAVING: Color = Color::srgb(0.373, 0.843, 0.529);
const SAVING_DARK: Color = Color::srgb(0.06, 0.47, 0.22);
/// Space that the plate leaves around numbers without a card.
const AROUND: Vec2 = Vec2::new(28.0, 14.0);
/// How far the cards come from below.
const DISTANCE: f32 = 380.0;

#[derive(Clone, PartialEq, Debug)]
enum Look {
    Heading(&'static str, Option<String>),
    /// Prices could not be fetched.
    Sorry,
    Waiting,
    Times(Vec<(String, &'static str)>),
    Link,
    Offer {
        store: String,
        price: String,
        saving: Option<String>,
    },
}

struct Card {
    look: Look,
    place: Rect,
    index: Option<usize>,
    light: Entity,
    dark: Option<Entity>,
}

#[derive(Default)]
pub struct Memory {
    game: String,
    cards: Vec<Card>,
    top: Option<Spring>,
    /// What the cards were last compared with, and whether some are still to come.
    seen: Option<(u64, Room)>,
    unfinished: bool,
}

/// Whether there are hours, or may be soon, which need more room than a link.
pub fn times_expected(app: &App) -> bool {
    let Some(game) = app.game() else { return false };
    match app.beat(game) {
        Some(beat) => beat.times.is_some(),
        None => meta::beat_ready(&app.config),
    }
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    nodes: Res<Nodes>,
    mut motion: ResMut<Motion>,
    mut flows: Query<&mut Flow>,
    mut layers: Query<(&mut Pose, &mut Fade, &mut Visibility), Without<Press>>,
    mut presses: Query<(&mut Pose, &mut Press)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    if !motion.open {
        return;
    }
    let Some(game) = app.game() else { return };
    let new_game = memory.game != motion.game;
    memory.game.clone_from(&motion.game);
    // The page itself comes first. After that one card is made in each frame, since new words take time to draw.
    let ready = motion.age > 0.3 || motion.down() > 0.0;
    let now = Some((app.revision, motion.room));
    if new_game || ready && (memory.unfinished || memory.seen != now) {
        memory.seen = now;
        memory.unfinished = !build(memory, looks(&app, game, motion.room), new_game, &nodes, &mut flows, &mut commands);
    }

    // Both layers move as one.
    let dt = time.delta_secs().min(0.05);
    let shots = app.detail(game).is_some_and(|details| !details.screenshots.is_empty());
    let goal = motion.room.cards(shots);
    let top = memory.top.get_or_insert(Spring::rest(goal));
    if motion.down.at == 0.0 {
        *top = Spring::rest(goal);
    }
    top.follow(goal, still.feel(Feel::NORMAL), dt);
    let down = motion.down();
    let place = Vec2::new(0.0, top.at + motion.lift() + if still.0 { 0.0 } else { (1.0 - down) * DISTANCE });
    for layer in [nodes.cards, nodes.covered] {
        if let Ok((mut pose, mut fade, mut visibility)) = layers.get_mut(layer) {
            if pose.at != place {
                pose.at = place;
            }
            let seen = (down * 1.7 - 0.7).max(0.0) * motion.second();
            fade.set_if_neq(Fade(seen));
            // What can't be seen can't be clicked either.
            visibility.set_if_neq(if seen > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
        }
    }

    let first = (app.strip == Strip::Buttons && !shots).then_some(0);
    let focus = first.or((app.strip == Strip::Offers).then_some(app.focus));
    for card in memory.cards.iter().filter(|card| card.index.is_some()) {
        let Ok((pose, mut press)) = presses.get_mut(card.light) else { continue };
        let focused = card.index == focus;
        if focused && app.page.tap && app.strip == Strip::Offers {
            press.tap();
        }
        let press = pose.press;
        if let Some((mut dark, ..)) = card.dark.and_then(|dark| layers.get_mut(dark).ok())
            && dark.press != press
        {
            dark.press = press;
        }
        if focused {
            let around = if matches!(card.look, Look::Times(_)) { AROUND } else { Vec2::ZERO };
            let area = Rect { min: card.place.min + place - around, max: card.place.max + place + around };
            motion.focus =
                Some(Focus { item: (Strip::Offers, focus.unwrap_or(0)), place: area, radius: RADIUS, press });
        }
    }
}

/// Takes away what is out of date and adds one new card. True when all of them are there.
fn build(
    memory: &mut Memory,
    wanted: Vec<(Look, Rect, Option<usize>)>,
    new_game: bool,
    nodes: &Nodes,
    flows: &mut Query<&mut Flow>,
    commands: &mut Commands,
) -> bool {
    memory.cards.retain_mut(|card| {
        let same = wanted.iter().find(|(look, place, _)| (look, place) == (&card.look, &card.place));
        match same {
            Some((_, _, index)) if !new_game => {
                if card.index != *index
                    && let Some(index) = *index
                {
                    commands.entity(card.light).insert(Click(Action::PickOn(Strip::Offers, index)));
                }
                card.index = *index;
                return true;
            }
            _ => {}
        }
        for part in [Some(card.light), card.dark].into_iter().flatten() {
            match flows.get_mut(part) {
                Ok(mut flow) if !new_game => flow.leave(0, Vec2::ZERO),
                _ => commands.entity(part).despawn(),
            }
        }
        false
    });
    let mut missing = wanted
        .into_iter()
        .filter(|(look, place, _)| !memory.cards.iter().any(|card| card.place == *place && card.look == *look));
    let Some((look, place, index)) = missing.next() else { return true };
    let last = missing.next().is_none();
    let from = Vec2::new(0.0, 26.0);
    let light = commands.spawn((card(place, &look), Flow::arrive(0, from), ChildOf(nodes.cards))).id();
    commands.entity(light).with_children(|inside| fill(inside, &look, false));
    let dark = index.map(|index| {
        commands.entity(light).insert((Click(Action::PickOn(Strip::Offers, index)), Press::default()));
        let node = Node { overflow: Overflow::clip(), ..node(place) };
        commands
            .spawn((node, Flow::arrive(0, from), Pickable::IGNORE, ChildOf(nodes.covered)))
            .with_children(|inside| fill(inside, &look, true))
            .id()
    });
    memory.cards.push(Card { look, place, index, light, dark });
    last
}

/// What belongs below the screenshots at the moment, where, and its place in the order of focus.
fn looks(app: &App, game: &Game, room: Room) -> Vec<(Look, Rect, Option<usize>)> {
    let times = times_expected(app);
    let heading = |look, over: Rect| (look, Rect::new(over.min.x, -HEADING, over.max.x, 30.0 - HEADING), None);
    let mut looks = vec![];
    for (index, below) in app.below(game).into_iter().enumerate() {
        match below {
            Below::Beat => {
                let place = Room::beat(times);
                let known = app.beat(game).and_then(|beat| beat.times.as_ref());
                // Whoever knows the hours has to be named next to them.
                looks.push(heading(Look::Heading("How long to beat", known.map(|times| times.source.clone())), place));
                let look = known.map_or(Look::Link, |known| {
                    let all =
                        [(known.main, "Main story"), (known.extras, "Main + extras"), (known.complete, "Everything")];
                    let known = all.into_iter().filter_map(|(hours, about)| Some((super::words::hours(hours?), about)));
                    Look::Times(known.collect())
                });
                looks.push((look, place, Some(index)));
            }
            Below::Offer(at) => {
                let Some(offer) = app.offers(game).get(at) else { continue };
                let look = Look::Offer {
                    store: store(offer),
                    price: meta::money(offer.price, &offer.currency),
                    saving: (offer.savings_percent > 0).then(|| format!("−{}%", offer.savings_percent)),
                };
                looks.push((look, room.price(at, times), Some(index)));
            }
        }
    }
    let first = room.price(0, times);
    match app.offers.get(&game.id) {
        Some(Some(Ok(offers))) if offers.is_empty() => {}
        Some(Some(Err(_))) => {
            looks.push(heading(Look::Heading("Best prices", None), first));
            looks.push((Look::Sorry, first, None));
        }
        known => {
            looks.push(heading(Look::Heading("Best prices", None), first));
            if !matches!(known, Some(Some(_))) {
                looks.extend((0..room.offers(times)).map(|at| (Look::Waiting, room.price(at, times), None)));
            }
        }
    }
    looks
}

fn node(place: Rect) -> Node {
    Node { border_radius: BorderRadius::all(px(RADIUS)), ..at(place.min.x, place.min.y, place.width(), place.height()) }
}

fn card(place: Rect, look: &Look) -> impl Bundle {
    let color = match look {
        Look::Offer { .. } | Look::Link | Look::Waiting => CARD,
        _ => Color::NONE,
    };
    (node(place), BackgroundColor(Color::NONE), Paint(color))
}

/// The words of a card, for the glass below the plate or for the plate itself.
fn fill(card: &mut ChildSpawnerCommands, look: &Look, dark: bool) {
    let strong = if dark { theme::DARK } else { theme::WHITE };
    let soft = if dark { theme::DARK.with_alpha(0.72) } else { theme::WHITE.with_alpha(0.78) };
    let row = |gap: f32| Node {
        width: percent(100),
        height: percent(100),
        column_gap: px(gap),
        align_items: AlignItems::Center,
        ..default()
    };
    let sides = |gap| Node { padding: px(32).horizontal(), justify_content: JustifyContent::SpaceBetween, ..row(gap) };
    let column = || Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(1),
        flex_grow: 1.0,
        flex_basis: px(0),
        overflow: Overflow::clip(),
        ..default()
    };
    match look {
        Look::Heading(words, source) => {
            _ = card.spawn((row(14.0), Pickable::IGNORE)).with_children(|row| {
                row.spawn(label(*words, 25.0, 700, strong));
                if let Some(source) = source {
                    row.spawn(label(format!("from {source}"), 19.0, 500, soft));
                }
            })
        }
        Look::Sorry => {
            let place = Node { align_items: AlignItems::FlexStart, ..row(0.0) };
            card.spawn((place, Pickable::IGNORE)).with_child(label("No prices right now", 23.0, 500, soft));
        }
        Look::Waiting => {}
        Look::Times(times) => {
            _ = card.spawn((row(76.0), Pickable::IGNORE)).with_children(|row| {
                for (hours, about) in times {
                    let column =
                        Node { flex_direction: FlexDirection::Column, row_gap: px(12), flex_shrink: 0.0, ..default() };
                    row.spawn((column, Pickable::IGNORE)).with_children(|column| {
                        let line = Node { column_gap: px(8), align_items: AlignItems::Baseline, ..default() };
                        column.spawn((line, Pickable::IGNORE)).with_children(|line| {
                            let number = text(hours.as_str(), 62.0, 800, Color::NONE);
                            line.spawn((number, TextLayout::no_wrap(), LineHeight::RelativeToFont(1.0), Paint(strong)));
                            line.spawn(label("h", 32.0, 800, strong));
                        });
                        column.spawn(label(*about, 23.0, 600, soft));
                    });
                }
            })
        }
        Look::Link => {
            _ = card.spawn((sides(20.0), Pickable::IGNORE)).with_children(|row| {
                row.spawn((column(), Pickable::IGNORE)).with_children(|column| {
                    column.spawn(label("See the hours on", 21.0, 600, soft));
                    column.spawn(label("HowLongToBeat", 30.0, 700, strong));
                });
                row.spawn(icon(Icon::Out, 34.0, strong));
            })
        }
        Look::Offer { store, price, saving } => {
            _ = card.spawn((sides(16.0), Pickable::IGNORE)).with_children(|row| {
                row.spawn((column(), Pickable::IGNORE)).with_children(|column| {
                    column.spawn((label(store.as_str(), 21.0, 600, soft), Cut::new(store.as_str())));
                    column.spawn(label(price.as_str(), 34.0, 700, strong));
                });
                if let Some(saving) = saving {
                    row.spawn(label(saving.as_str(), 27.0, 700, if dark { SAVING_DARK } else { SAVING }));
                }
            })
        }
    }
}
