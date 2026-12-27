//! The covers, and the white plate that travels between them.
//!
//! Every cover knows how far it is from where it belongs, and that way shrinks to nothing. So sorting, filtering,
//! another size of the grid and the flight from the home screen are all the same movement.
use super::{Flight, GAP, Kind, Layout, TWO_LINES, WORDS};
use crate::{
    backdrop::{INSET, Stage},
    friends::Friends,
    grid::Part,
    input::{Click, Scroll},
    motion::{Feel, ScrollView, Spring, Still, snap, stretch},
    parts::{Covered, Fade, Fit, Icon, Line, Paint, Picture, Pose, Press, at, icon, label, picture, plate, tag},
    state::{Action, App, Tab},
    theme,
    views::{Portal, Screen, Slide, home, portal::Slot},
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::Game;

/// Behind covers, and what games without one show.
const CARD: Color = Color::srgb(0.086, 0.086, 0.106);
const RADIUS: f32 = 26.0;
/// How far the plate reaches beyond the cover.
const EDGE: f32 = 12.0;
/// Size of a cover that comes or goes.
const SMALL: f32 = 0.9;
/// How much is seen of the cover of a game that is not installed.
const QUIET: f32 = 0.42;
/// New covers in one frame. The rest follow in the next ones, so that none of them takes long.
const AT_ONCE: usize = 5;
/// Seconds after a change in which new covers grow into place. Later ones come from scrolling and are just there.
const FRESH: f32 = 0.3;
/// Room below the last row for the words that lead to the settings.
const BELOW: f32 = 130.0;

struct Card {
    id: String,
    index: usize,
    installs: bool,
    root: Entity,
    cover: Entity,
    /// The sign for installing, on games that are not.
    sign: Option<Entity>,
    /// The circle that says whether it is chosen, while games are being chosen.
    check: Option<(Entity, bool)>,
    words: Option<Words>,
    /// Way left to its place, and its size compared to what it should be.
    way: [Spring; 2],
    size: [Spring; 2],
    seen: Spring,
    bright: Spring,
    wait: f32,
    leaving: bool,
    /// Where its middle was drawn last, and how large.
    drawn: Rect,
}

/// The tag and the title below a cover. They show only where the plate is.
struct Words {
    root: Entity,
    column: Entity,
    tag: Option<String>,
}

/// Where the last row ends on the screen.
#[derive(Resource, Default)]
pub struct Bottom(pub f32);

#[derive(Default)]
pub struct Memory {
    layout: Option<Layout>,
    /// Everything, the plate, and the covers above it.
    parts: Option<[Entity; 3]>,
    cards: Vec<Card>,
    /// What was shown last.
    shown: Vec<usize>,
    game: Option<String>,
    selected: usize,
    view: ScrollView,
    /// The plate, in units from the left and in rows from the top.
    x: Spring,
    row: Spring,
    /// Way left for the plate to be where it belongs, and its size.
    way: [Spring; 2],
    size: [Spring; 2],
    /// How much the plate is there.
    here: Spring,
    /// Height of the words below the selected cover.
    words: Spring,
    fresh: f32,
}

/// What the row in the middle of `view` would be if a wheel turned that far.
fn row_at(layout: &Layout, scroll: f32) -> f32 {
    scroll / layout.pitch.y + if scroll > 0.0 { layout.lead as f32 } else { 0.0 }
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<Layout>,
    scroll: Res<Scroll>,
    friends: Res<Friends>,
    screens: Query<(Entity, &Screen, &Slide)>,
    sizes: Query<&ComputedNode>,
    mut app: ResMut<App>,
    (mut flight, mut portal): (ResMut<Flight>, ResMut<Portal>),
    mut stage: ResMut<Stage>,
    mut bottom: ResMut<Bottom>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut pictures: Query<&mut Picture>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let find = |wanted| screens.iter().find(|(_, screen, _)| **screen == wanted);
    let Some((screen, _, slide)) = find(Screen::Search) else { return };
    let open = Screen::of(&app) == Screen::Search;
    // The covers go back to the list while the home screen comes in.
    let landing = !open && app.tab == Tab::Library;
    let mut from_home = false;
    if std::mem::replace(&mut flight.closed, false) || memory.parts.is_none() {
        from_home = find(Screen::Library).is_some_and(|(.., slide)| slide.seen() > 0.5) && !still.0;
        if let Some([root, ..]) = memory.parts.take() {
            commands.entity(root).despawn();
        }
        *memory = default();
        memory.parts = Some(spawn(&mut commands, screen, &layout));
    }
    let Some([_, plate, top]) = memory.parts else { return };
    let first = memory.layout.is_none();

    // What changed since the last frame. On the way out nothing does.
    let resized = open && memory.layout != Some(*layout);
    let old = memory.layout.unwrap_or(*layout);
    if resized {
        memory.layout = Some(*layout);
        resize(&mut commands, plate, &layout);
    }
    let layout = memory.layout.unwrap_or(*layout);
    let sorted = open && memory.shown != app.grid.shown;
    if sorted {
        memory.shown.clone_from(&app.grid.shown);
    }
    let count = if open { app.grid.shown.len() } else { memory.shown.len().min(app.grid.shown.len()) };
    let rows = layout.rows(count);
    let game = app.grid.shown.get(app.grid.selected).map(|&at| app.games[at].id.clone());
    let same = memory.game == game;

    // The wheel moves the view freely, and the selection comes along when it would get lost.
    let hinted = app.grid_hint().is_some() && layout.kind == Kind::Grid;
    let end = layout.rest(rows.saturating_sub(1) as f32);
    let words_end = layout.top + rows as f32 * layout.pitch.y + BELOW - (layout.screen.y - INSET);
    let furthest = if hinted { end.max(words_end) } else { end };
    let mut wheeled = false;
    if open && layout.kind == Kind::Grid && scroll.delta.y != 0.0 && !app.menu && app.choices.is_none() && count > 0 {
        // The words of the selected game push the last row down, and with it what comes below.
        let lower = if hinted { memory.words.at * memory.here.at.clamp(0.0, 1.0) } else { 0.0 };
        memory.view.scroll(scroll.delta.y, if hinted { end.max(words_end + lower) } else { end });
        let near = row_at(&layout, memory.view.at());
        let (from, to) = ((near - 1.0).ceil().max(0.0) as usize, (near + 0.6).floor() as usize);
        let row = layout.row(app.grid.selected).clamp(from.min(rows - 1), to.min(rows - 1).max(from.min(rows - 1)));
        if row != layout.row(app.grid.selected) && app.grid.part == Part::Games {
            app.grid.selected = (row * layout.columns + layout.column(app.grid.selected)).min(count - 1);
            app.settle = 0.0;
            wheeled = true;
        }
    }
    let selected = app.grid.selected.min(count.saturating_sub(1));
    let game = if wheeled { app.grid.shown.get(selected).map(|&at| app.games[at].id.clone()) } else { game };

    // Where the plate goes. A held direction already leans towards the next game.
    let playing = open && app.grid.part == Part::Games && count > 0;
    let lean = if playing && !wheeled { app.lean } else { Vec2::ZERO };
    let columns = layout.columns.min(count.max(1));
    let column = (layout.column(selected) as f32 + lean.x).clamp(0.0, (columns - 1) as f32);
    let row = (layout.row(selected) as f32 + lean.y).clamp(0.0, rows.saturating_sub(1) as f32);
    let x = layout.left + column * layout.pitch.x + layout.card.x / 2.0;
    let place = match app.grid.part {
        Part::Hint if hinted => furthest,
        _ => layout.rest(row),
    };
    let jumped = first || resized || (sorted && (!same || memory.selected != selected));
    if memory.selected != selected || memory.game != game {
        let (from, to) = (memory.selected as isize, selected as isize);
        let by = to - from;
        stage.travel = match by.unsigned_abs() {
            _ if sorted => Vec2::ZERO,
            0 => stage.travel,
            1 => Vec2::new(by.signum() as f32, 0.0),
            _ => Vec2::new(0.0, by.signum() as f32),
        };
        memory.selected = selected;
        memory.game.clone_from(&game);
    }

    // After sorting everything is where it belongs at once, and only the way there is left to go.
    let base = Vec2::new(layout.card.x + 2.0 * EDGE, layout.card.y + EDGE + WORDS);
    let spot = |x: f32, row: f32, words: f32, view: f32| {
        let top = layout.top + row * layout.pitch.y - view - EDGE;
        Vec2::new(x, top + (EDGE + layout.card.y + words) / 2.0)
    };
    if jumped {
        let before = spot_of(&old, memory);
        memory.view = ScrollView::rest(place);
        (memory.x, memory.row) = (Spring::rest(x), Spring::rest(row));
        if first {
            memory.words = Spring::rest(WORDS);
            memory.size = [Spring::rest(1.0); 2];
            memory.here = Spring::rest((playing && !from_home) as u8 as f32);
            if from_home && playing {
                // The plate of the list comes along.
                let way = flight.plate.center() - spot(x, row, WORDS, place);
                memory.way = [Spring::rest(way.x), Spring::rest(way.y)];
                memory.size =
                    [Spring::rest(flight.plate.width() / base.x), Spring::rest(flight.plate.height() / base.y)];
                memory.here = Spring::rest(1.0);
            }
        } else {
            let way = before - spot(x, row, memory.words.at, place);
            (memory.way[0].at, memory.way[1].at) = (way.x, way.y);
            for (size, now) in memory.size.iter_mut().zip([layout.card.x / old.card.x, layout.card.y / old.card.y]) {
                size.at /= now;
            }
        }
    } else {
        let near = 3.0;
        memory.row.at = memory.row.at.clamp(row - near, row + near);
        memory.row.follow(row, still.feel(Feel::QUICK), dt);
        memory.x.follow(x, still.feel(Feel::QUICK), dt);
        if wheeled {
            memory.view.stay(place);
        }
        if open {
            memory.view.follow(place, still.feel(Feel::from(17.0)), dt);
        }
    }
    let view = memory.view.at();
    if let Some(tile) = flight.tile.take().filter(|_| playing) {
        let way = tile.center() - spot(memory.x.at, memory.row.at, WORDS, view);
        memory.way = [Spring::rest(way.x), Spring::rest(way.y)];
        memory.size = [Spring::rest(tile.width() / base.x), Spring::rest(tile.height() / base.y)];
        memory.here = Spring::rest(1.0);
    }

    // The row below makes room for the words, as far as the plate is there.
    memory.here.follow((playing || landing && memory.here.at > 0.5) as u8 as f32, Feel::QUICK, dt);
    let here = memory.here.at.clamp(0.0, 1.0);
    let height = memory.cards.iter().find(|card| card.index == selected && !card.leaving).and_then(|card| {
        let words = sizes.get(card.words.as_ref()?.column).ok()?.size.y / layout.unit;
        (words > 0.0).then_some((words + 39.0).clamp(WORDS - 34.0, TWO_LINES))
    });
    memory.words.follow(height.unwrap_or(memory.words.at), still.feel(Feel::NORMAL), dt);
    let push = memory.words.at * here;
    let plate_row = memory.row.at;
    let target = |index: usize| {
        let place = layout.place(index);
        let below = (layout.row(index) as f32 - plate_row).clamp(0.0, 1.0);
        Vec2::new(place.x, snap(place.y - view, layout.unit) + push * below)
    };

    // The rows that can be seen, and one more at each end so that pictures are there in time.
    let above = ((view - layout.top - layout.card.y) / layout.pitch.y).floor().max(0.0) as usize;
    let below = ((view + layout.screen.y - layout.top) / layout.pitch.y).ceil().max(0.0) as usize + 1;
    let wanted = (above * layout.columns).min(count)..(below * layout.columns).min(count);

    for card in &mut memory.cards {
        let there = app.grid.shown.get(card.index).is_some_and(|&at| app.games[at].id == card.id);
        let index =
            if there { Some(card.index) } else { app.grid.shown.iter().position(|&at| app.games[at].id == card.id) };
        let Some(index) = index else {
            card.leaving |= open;
            continue;
        };
        card.leaving = false;
        if index != card.index {
            card.index = index;
            commands.entity(card.root).insert(Click(Action::Pick(index)));
        }
        if resized {
            let size = [layout.card.x / old.card.x, layout.card.y / old.card.y];
            card.size.iter_mut().zip(size).for_each(|(spring, by)| spring.at /= by);
            commands.entity(card.root).insert(frame(&layout));
            if let Some(words) = card.words.take() {
                commands.entity(words.root).despawn();
            }
        }
        if jumped || sorted || resized {
            let way = card.drawn.center() - target(index);
            (card.way[0].at, card.way[1].at) = (way.x, way.y);
        }
    }

    // New covers.
    memory.fresh = if first || sorted || resized { FRESH } else { memory.fresh - dt };
    let mut made = 0;
    if open {
        for index in wanted.clone() {
            let at = app.grid.shown[index];
            let (game, installs) = (&app.games[at], at >= app.installed);
            if let Some(place) = memory.cards.iter().position(|card| card.id == game.id) {
                if memory.cards[place].installs == installs {
                    continue;
                }
                // It was installed in the meantime.
                commands.entity(memory.cards.swap_remove(place).root).despawn();
            }
            let fanned = flight.fan.remove(&game.id).filter(|_| memory.fresh > 0.0 && !still.0);
            let from = flight.spots.get(&game.id).copied().filter(|_| from_home).or(fanned);
            if from.is_none() {
                if made == AT_ONCE {
                    continue;
                }
                made += 1;
            }
            let mut card = card(&mut commands, top, &layout, game, installs, index, app.cover(game).is_some());
            match from {
                Some(from) => {
                    let way = from.center() - target(index);
                    card.way = [Spring::rest(way.x), Spring::rest(way.y)];
                    card.size =
                        [Spring::rest(from.width() / layout.card.x), Spring::rest(from.height() / layout.card.y)];
                }
                None if memory.fresh > 0.0 => {
                    card.seen = Spring::rest(0.0);
                    card.size = [Spring::rest(SMALL); 2];
                    card.wait = 0.03 + made as f32 * 0.008;
                }
                None => {}
            }
            memory.cards.push(card);
        }
    }

    let chosen = IVec2::new(layout.column(selected) as i32, layout.row(selected) as i32);
    if app.tab == Tab::Search
        && let Some(game) = app.grid.shown.get(selected).map(|&at| &app.games[at])
    {
        let place = Rect::from_center_size(target(selected), layout.card);
        portal.starts_at(Slot { place, radius: RADIUS, cover: app.cover(game).map(|path| (path, layout.pixels())) });
    }
    flight.carried.clear();
    let settled = 1.0 - (Vec2::new(memory.way[0].at, memory.way[1].at).length() / 80.0).min(1.0);
    let glide = still.feel(if landing { Feel::from(15.0) } else { Feel::NORMAL });
    memory.cards.retain_mut(|card| {
        card.wait -= dt;
        let index = card.index;
        let near = layout.row(index).abs_diff(layout.row(selected)) <= 1
            && layout.column(index).abs_diff(layout.column(selected)) <= 1;
        let home = flight.spots.get(&card.id).copied().filter(|_| landing && !still.0 && card.seen.at > 0.5);
        let place = if card.leaving { card.drawn.center() } else { target(index) };
        let (way, size, seen) = match home {
            Some(spot) => (spot.center() - place, spot.size() / layout.card, 1.0),
            None if card.leaving || landing => (Vec2::ZERO, Vec2::splat(SMALL), 0.0),
            None => (Vec2::ZERO, Vec2::ONE, 1.0),
        };
        // It goes on in the fan of its collection.
        if card.leaving && app.grid.in_tiles() && flight.cards.contains_key(&card.id) {
            commands.entity(card.root).despawn();
            return false;
        }
        if card.wait <= 0.0 {
            if !card.leaving {
                card.way[0].follow(way.x, glide, dt);
                card.way[1].follow(way.y, glide, dt);
            }
            card.size[0].follow(size.x, if still.0 { Feel::from(f32::INFINITY) } else { glide }, dt);
            card.size[1].follow(size.y, if still.0 { Feel::from(f32::INFINITY) } else { glide }, dt);
            card.seen.follow(seen, if seen > 0.0 { Feel::NORMAL } else { Feel::QUICK }, dt);
        }
        let middle = if card.leaving { place } else { place + Vec2::new(card.way[0].at, card.way[1].at) };
        let size = Vec2::new(card.size[0].at, card.size[1].at);
        card.drawn = Rect::from_center_size(middle, layout.card * size);

        let outside = card.drawn.max.y < INSET || card.drawn.min.y > layout.screen.y;
        let gone = if card.leaving { card.seen.at < 0.02 || outside } else { !wanted.contains(&index) && outside };
        if gone && !landing {
            commands.entity(card.root).despawn();
            return false;
        }
        if home.is_some() || from_home || open && flight.spots.contains_key(&card.id) && slide.seen() > 0.0 {
            flight.carried.insert(card.id.clone());
        }

        let corner = card.drawn.center() - layout.card / 2.0 - INSET;
        // A game that opens makes room for itself.
        let side = IVec2::new(layout.column(index) as i32, layout.row(index) as i32) - chosen;
        let aside = portal.push(Screen::Search, side);
        home::put(&mut commands, &mut poses, card.root, corner + aside, size);
        // Covers go before they get below the filters.
        let hidden = match card.leaving || home.is_some() {
            true => 0.0,
            false => (layout.top - 4.0 - (place.y - layout.card.y / 2.0)) / (layout.card.y * 0.8),
        };
        let seen = card.seen.at.clamp(0.0, 1.0) * (1.0 - hidden.clamp(0.0, 1.0));
        fade(&mut commands, &mut fades, card.root, seen);

        let game = (!card.leaving).then(|| app.grid.shown.get(index).map(|&at| &app.games[at])).flatten();
        let Some(game) = game else { return true };
        check(&mut commands, card, app.grid.marks.as_ref().map(|marks| marks.games.contains(&game.id)));
        if let Ok(mut picture) = pictures.get_mut(card.cover) {
            let path = app.cover(game);
            if picture.path() != path.as_ref() {
                picture.set(path);
            }
        }
        if let Some(sign) = card.sign {
            let chosen = (playing && index == selected) as u8 as f32;
            card.bright.follow(chosen, Feel::QUICK, dt);
            fade(&mut commands, &mut fades, card.cover, QUIET + (1.0 - QUIET) * card.bright.at.clamp(0.0, 1.0));
            fade(&mut commands, &mut fades, sign, 1.0 - 0.15 * card.bright.at);
        }
        // Only the covers the plate can reach next need words.
        if near {
            let tag = if card.installs { Some("Not installed".into()) } else { home::reason(&app, &friends, game) };
            if card.words.as_ref().is_none_or(|words| words.tag != tag) {
                if let Some(old) = card.words.take() {
                    commands.entity(old.root).despawn();
                }
                card.words = Some(words(&mut commands, card.root, plate, &layout, game, tag));
            }
            if let Some(words) = &card.words {
                // On its way the plate is behind several covers, and only the words of its own belong on it.
                let own = if card.index == selected { 1.0 } else { settled };
                fade(&mut commands, &mut fades, words.root, here * slide.seen() * own);
            }
        } else if let Some(old) = card.words.take() {
            commands.entity(old.root).despawn();
        }
        true
    });

    // The first ones fly into the fan when the collection closes.
    if app.grid.open.is_some() {
        flight.cards.clear();
        let first = memory.cards.iter().filter(|card| card.index < 3 && !card.leaving);
        flight.cards.extend(first.map(|card| (card.id.clone(), card.drawn)));
    }

    let aim = match landing && !still.0 && memory.here.at > 0.5 {
        true => {
            let way = flight.plate.center() - spot(memory.x.at, memory.row.at, memory.words.at, view);
            [way.x, way.y, flight.plate.width() / base.x, flight.plate.height() / base.y]
        }
        false => [0.0, 0.0, 1.0, 1.0],
    };
    memory.way[0].follow(aim[0], glide, dt);
    memory.way[1].follow(aim[1], glide, dt);
    memory.size[0].follow(aim[2], glide, dt);
    memory.size[1].follow(aim[3], glide, dt);
    let middle = spot_of(&layout, memory);
    let grown = Vec2::new(memory.size[0].at, memory.size[1].at * (EDGE + layout.card.y + memory.words.at) / base.y);
    let speed = Vec2::new(memory.x.speed(), memory.row.speed() * layout.pitch.y);
    let soft = if speed.x.abs() > speed.y.abs() { stretch(speed.x * 0.7).yx() } else { stretch(speed.y * 0.7) };
    let press = memory.cards.iter().find(|card| card.index == selected && !card.leaving);
    let press = press.and_then(|card| poses.get(card.root).ok()).map_or(1.0, |pose| pose.press);
    let scale = grown * soft * press * (0.94 + 0.06 * here);
    home::put(&mut commands, &mut poses, plate, middle - base / 2.0 - INSET, scale);
    let shown = here * if landing { slide.seen() } else { 1.0 };
    fade(&mut commands, &mut fades, plate, shown);
    bottom.0 = layout.top + rows as f32 * layout.pitch.y - GAP - view + push;
    if open {
        stage.card = (base * scale / 2.0).extend(32.0);
        stage.origin = middle;
    }
}

/// The middle of the plate on the screen.
fn spot_of(layout: &Layout, memory: &Memory) -> Vec2 {
    let top = layout.top + memory.row.at * layout.pitch.y - memory.view.at() - EDGE;
    let middle = Vec2::new(memory.x.at, top + (EDGE + layout.card.y + memory.words.at) / 2.0);
    middle + Vec2::new(memory.way[0].at, memory.way[1].at)
}

fn fade(commands: &mut Commands, fades: &mut Query<&mut Fade>, part: Entity, seen: f32) {
    match fades.get_mut(part) {
        Ok(mut fade) => _ = fade.set_if_neq(Fade(seen)),
        Err(_) => _ = commands.entity(part).insert(Fade(seen)),
    }
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> [Entity; 3] {
    // Clipped like the window. Its round corners are further out than any cover.
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(INSET),
        top: px(INSET),
        right: px(INSET),
        bottom: px(INSET),
        overflow: Overflow::clip(),
        ..default()
    };
    let root = commands.spawn((node, Pickable::IGNORE, ChildOf(screen))).id();
    let size = Vec2::new(layout.card.x + 2.0 * EDGE, layout.card.y + EDGE + WORDS);
    let plate = plate(at(0.0, 0.0, size.x, size.y), 32.0);
    let plate = commands.spawn((plate, Fade(0.0), ChildOf(root))).id();
    let layer = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    let top = commands.spawn((layer, Pickable::IGNORE, ChildOf(root))).id();
    [root, plate, top]
}

fn resize(commands: &mut Commands, plate: Entity, layout: &Layout) {
    let node = at(0.0, 0.0, layout.card.x + 2.0 * EDGE, layout.card.y + EDGE + WORDS);
    commands.entity(plate).insert(Node { border_radius: BorderRadius::all(px(32)), ..node });
}

fn check(commands: &mut Commands, card: &mut Card, chosen: Option<bool>) {
    if card.check.map(|(_, on)| on) == chosen {
        return;
    }
    let before = card.check.take().map(|(old, _)| commands.entity(old).despawn()).is_some();
    let Some(on) = chosen else { return };
    let node = Node {
        border: px(2.5).all(),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        left: auto(),
        right: px(EDGE),
        ..at(0.0, EDGE, 46.0, 46.0)
    };
    let fill = if on { theme::WHITE } else { theme::PILL.with_alpha(0.6) };
    let circle = (
        crate::parts::pill(node, fill),
        BorderColor::all(Color::NONE),
        Line(theme::WHITE),
        Pickable::IGNORE,
        ChildOf(card.root),
    );
    let mut press = Press::default();
    if before {
        press.tap();
    }
    let circle = commands.spawn((circle, press)).id();
    if on {
        commands.entity(circle).with_child(icon(Icon::Check, 30.0, theme::DARK));
    }
    card.check = Some((circle, on));
}

fn frame(layout: &Layout) -> Node {
    Node { border_radius: BorderRadius::all(px(RADIUS)), ..at(0.0, 0.0, layout.card.x, layout.card.y) }
}

fn card(
    commands: &mut Commands,
    top: Entity,
    layout: &Layout,
    game: &Game,
    installs: bool,
    index: usize,
    has_cover: bool,
) -> Card {
    let fill = || Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        border_radius: BorderRadius::all(px(RADIUS)),
        ..default()
    };
    let shape =
        (frame(layout), BackgroundColor(Color::NONE), Paint(CARD), Press::default(), Click(Action::Pick(index)));
    let root = commands.spawn((shape, Fade(0.0), ChildOf(top))).id();
    if !has_cover {
        // Lies below the cover, in case one is found later.
        let (words, size) =
            home::fit(&crate::words::name(&game.title), layout.card.x - 48.0, &[(30.0, 3), (25.0, 4), (22.0, 5)]);
        let node = Node { align_items: AlignItems::Center, padding: px(24).all(), ..fill() };
        commands.spawn((node, Pickable::IGNORE, ChildOf(root))).with_child((
            theme::text(words, size, 700, Color::NONE),
            TextLayout::justify(Justify::Center),
            Node { width: percent(100), ..default() },
            LineHeight::RelativeToFont(1.15),
            Paint(theme::SOFT),
        ));
    }
    let cover = picture(None, layout.pixels(), Fit::Cover(2.0 / 3.0), fill());
    let cover = commands.spawn((cover, Fade(if installs { QUIET } else { 1.0 }), ChildOf(root))).id();
    let small = |left: f32, height: f32| Node {
        position_type: PositionType::Absolute,
        left: px(left),
        top: px(EDGE),
        height: px(height),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let sign = installs.then(|| {
        // Logos stand at the top of most covers, so it keeps to the lower corner.
        let node =
            Node { width: px(42), left: auto(), top: auto(), right: px(EDGE), bottom: px(EDGE), ..small(0.0, 42.0) };
        let sign = (crate::parts::pill(node, theme::PILL), Fade(1.0), Pickable::IGNORE, ChildOf(root));
        commands.spawn(sign).with_child(icon(Icon::Download, 24.0, theme::WHITE)).id()
    });
    if let Some(console) = App::console(game) {
        let node = Node { padding: px(13).horizontal(), ..small(EDGE, 31.0) };
        commands.spawn((crate::parts::pill(node, theme::PILL), Pickable::IGNORE, ChildOf(root))).with_child(label(
            console,
            17.0,
            600,
            theme::WHITE,
        ));
    }
    Card {
        id: game.id.clone(),
        index,
        installs,
        root,
        cover,
        sign,
        check: None,
        words: None,
        way: [Spring::rest(0.0); 2],
        size: [Spring::rest(1.0); 2],
        seen: Spring::rest(1.0),
        bright: Spring::rest(0.0),
        wait: 0.0,
        leaving: false,
        drawn: Rect::default(),
    }
}

fn words(
    commands: &mut Commands,
    card: Entity,
    plate: Entity,
    layout: &Layout,
    game: &Game,
    reason: Option<String>,
) -> Words {
    let width = layout.card.x - 6.0;
    let node = Node { overflow: Overflow::clip(), ..at(6.0, layout.card.y + GAP - 1.0, width, TWO_LINES) };
    let root = commands.spawn((node, Covered(plate), Pickable::IGNORE, ChildOf(card))).id();
    let node = Node {
        position_type: PositionType::Absolute,
        width: px(width),
        flex_direction: FlexDirection::Column,
        row_gap: px(5),
        ..default()
    };
    let column = commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id();
    if let Some(reason) = &reason {
        commands.spawn((tag(reason.as_str(), 17.0, theme::DARK, theme::OUTLINE_DARK), ChildOf(column)));
    }
    let (title, _) = home::fit(&crate::words::name(&game.title), width, &[(23.0, 2)]);
    let title = (theme::text(title, 23.0, 700, Color::NONE), LineHeight::RelativeToFont(1.22), Paint(theme::DARK));
    commands.spawn((title, ChildOf(column)));
    Words { root, column, tag: reason }
}
