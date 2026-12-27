//! The fourth part of the page: news as large pictures, and below them how well the game runs, links and add-ons.
//!
//! Like in the third part there are three heights: glass and light words below the white plate, pictures above it, and
//! dark copies of the words that show only where the plate is.
use super::{
    Focus, Motion, Nodes,
    place::{CARD, HEADING, Room},
    shots::{EMPTY, RADIUS, SHAPE, pixels},
    words::shorten,
    yours::Parts,
};
use crate::{
    art::HAZE_PIXELS,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fit, Flow, Icon, Paint, Press, at, filling, icon, label, picture},
    state::{Action, App, LINKS, Piece, Strip},
    theme::{self, text},
    views::{home::words::fit, parts::Cut, settings::row::GREY},
    words::name,
};
use bevy::{
    asset::RenderAssetUsages,
    ecs::hierarchy::ChildSpawnerCommands,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    text::LineHeight,
};

const GLASS: Color = Color::srgba(1.0, 1.0, 1.0, 0.055);
const SAVING: Color = Color::srgb(0.373, 0.843, 0.529);
const SAVING_DARK: Color = Color::srgb(0.06, 0.47, 0.22);
/// How far the plate reaches over the edge of a picture, and around words without a card.
const RING: f32 = 8.0;
const AROUND: Vec2 = Vec2::new(28.0, 14.0);
/// Space around the row of add-ons before it is cut off.
const SLACK: f32 = 12.0;
/// How far new things come from below.
const FROM: Vec2 = Vec2::new(0.0, 26.0);
/// How much later the lower half comes.
const TRAIL: f32 = 90.0;
/// Shape of the pictures of add-ons.
const HEADER: f32 = 460.0 / 215.0;
const ALIKE: &str = "More like this";

#[derive(Clone, PartialEq, Debug)]
enum Look {
    Heading(&'static str),
    /// Stands for something that is still loading.
    Shape,
    Post {
        title: String,
        date: String,
        large: bool,
    },
    Sorry,
    Facts(Vec<(String, &'static str)>),
    Link(&'static str),
    Extra {
        title: String,
        about: String,
        saving: Option<String>,
        sold: bool,
        tight: bool,
    },
}

/// What moves together sideways.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    News,
    Still,
    Extras,
}

#[derive(Clone, PartialEq, Debug)]
struct Wanted {
    look: Look,
    place: Rect,
    row: Row,
    piece: Option<Piece>,
}

struct Card {
    wanted: Wanted,
    copies: Vec<Entity>,
    pictures: Vec<Entity>,
    shade: Option<Shade>,
}

/// The dark below the words of a post.
struct Shade {
    entity: Entity,
    large: bool,
    /// How much of the height the picture takes, if not all.
    part: Option<f32>,
}

/// A row that scrolls only when it has to.
#[derive(Default, Clone, Copy)]
struct Reel {
    at: Spring,
    goal: f32,
}

#[derive(Default)]
pub struct Memory {
    game: String,
    cards: Vec<Card>,
    seen: Option<(u64, Room, (usize, usize))>,
    unfinished: bool,
    news: Reel,
    extras: Reel,
    /// Cuts off the add-ons, on each height.
    windows: Option<([Entity; 3], Rect)>,
    foot: Handle<Image>,
}

/// Rows of the shade, and in how many of them it gets dark.
const ROWS: u32 = 256;
const FADE: f32 = 48.0;

/// The shade below the words on a picture, from top to bottom.
fn foot() -> Image {
    let dots = (0..ROWS).flat_map(|row| {
        let part = (row as f32 / FADE).min(1.0);
        // Light shines through a lot, so this is almost solid.
        [8, 8, 11, (252.0 * part * part * (3.0 - 2.0 * part)) as u8]
    });
    let extent = Extent3d { width: 1, height: ROWS, depth_or_array_layers: 1 };
    Image::new(
        extent,
        TextureDimension::D2,
        dots.collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Where the shade is, and which part of its image. It is dark before the words begin, as many of these pictures have
/// words of their own. Below a whole picture it only hides the edge.
fn shade(large: bool, part: Option<f32>) -> (Node, Rect) {
    let (from, to) = match part {
        // A thinner one has the blurred copy around it, which has to be seen.
        Some(end) if (0.4..0.64).contains(&end) => (end - 0.06, 0.66),
        _ if large => (0.34, 0.66),
        _ => (0.04, 0.54),
    };
    let rows = (FADE * (1.0 - from) / (to - from)).min(ROWS as f32);
    let place = Node {
        top: percent(100.0 * from),
        height: percent(100.0 * (1.0 - from)),
        border_radius: BorderRadius::bottom(px(RADIUS)),
        ..filling()
    };
    (place, Rect::new(0.0, 0.0, 1.0, rows))
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    nodes: Res<Nodes>,
    mut images: ResMut<Assets<Image>>,
    mut motion: ResMut<Motion>,
    mut parts: Parts,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let set = nodes.yours.more;
    let (away, seen) = motion.fourth();
    let here = motion.open && app.strip == Strip::More;
    for layer in set.all() {
        parts.show(layer, Vec2::new(0.0, away), seen);
    }
    // Nothing is made for somebody who only wants to play.
    if !motion.open || memory.game != motion.game {
        if seen == 0.0 || memory.game != motion.game {
            for card in memory.cards.drain(..) {
                card.copies.into_iter().for_each(|copy| parts.commands.entity(copy).despawn());
            }
            (memory.seen, memory.news, memory.extras) = default();
            memory.game.clone_from(&motion.game);
        }
        return;
    }
    if !here && motion.deep.at < 0.5 && memory.cards.is_empty() {
        return;
    }
    if memory.foot == Handle::default() {
        memory.foot = images.add(foot());
    }

    let room = motion.room;
    let dt = time.delta_secs().min(0.05);
    let (count, extras) = (app.news().len(), app.extras().len());
    let last = (extras + app.alike_count()).saturating_sub(1);
    let row = layout(&app, room)[2];
    let piece = app.piece();
    match piece {
        Some(Piece::News(at)) => memory.news.goal = room.reel(at, count, memory.news.goal),
        Some(Piece::Extra(at) | Piece::Own(at)) => {
            let at = if matches!(piece, Some(Piece::Own(_))) { extras + at } else { at };
            let place = Room::extra(row, at).0;
            let end = Room::extra(row, last).0.max.x - row.max.x;
            let goal = memory.extras.goal.clamp(place.max.x - row.max.x, place.min.x - row.min.x);
            memory.extras.goal = goal.clamp(0.0, end.max(0.0));
        }
        _ => {}
    }
    for reel in [&mut memory.news, &mut memory.extras] {
        reel.at.follow(reel.goal, still.feel(Feel::NORMAL), dt);
    }

    if memory.windows.is_none_or(|(_, old)| old != row) {
        let windows = set.all().map(|layer| {
            let place = row.inflate(SLACK);
            // The top changes with the news, so it only matters sideways.
            let node = Node { overflow: Overflow::clip_x(), ..at(place.min.x, 0.0, place.width(), room.0.y) };
            parts.commands.spawn((node, Pickable::IGNORE, ChildOf(layer))).id()
        });
        if let Some((old, _)) = memory.windows.replace((windows, row)) {
            old.into_iter().for_each(|window| parts.commands.entity(window).despawn());
            memory.cards.retain(|card| card.wanted.row != Row::Extras);
        }
    }

    let first = (memory.extras.goal / (Room::extra(row, 1).0.min.x - row.min.x)).round() as usize;
    let view = ((memory.news.goal / 100.0) as usize, first);
    let now = Some((app.revision, room, view));
    if memory.seen != now || memory.unfinished {
        memory.seen = now;
        let wanted = wanted(&app, room, memory.news.goal, first);
        memory.unfinished = !build(memory, wanted, &nodes, &motion, &mut parts);
        for card in &memory.cards {
            let path = match card.wanted.piece {
                Some(Piece::Own(at)) => app.alike(at).and_then(|(game, _)| app.hero(game).or_else(|| app.cover(game))),
                Some(Piece::News(at)) => app.news_picture(at),
                Some(Piece::Extra(at)) => app.extras().get(at).and_then(|extra| extra.image.clone()),
                _ => None,
            };
            for picture in &card.pictures {
                if let Ok(mut picture) = parts.pictures.get_mut(*picture)
                    && picture.path() != path.as_ref()
                {
                    picture.set(path.clone());
                }
            }
        }
    }
    for card in &mut memory.cards {
        let part = card.pictures.last().and_then(|picture| parts.pictures.get(*picture).ok()?.part);
        if let Some(under) = card.shade.as_mut().filter(|shade| shade.part != part) {
            under.part = part;
            let (node, rect) = shade(under.large, part);
            parts.commands.entity(under.entity).insert(node).queue(move |mut entity: EntityWorldMut| {
                if let Some(mut look) = entity.get_mut::<ImageNode>() {
                    look.rect = Some(rect);
                }
            });
        }
    }

    for card in &memory.cards {
        let wanted = &card.wanted;
        let scrolled = match wanted.row {
            Row::News => memory.news.at.at,
            Row::Extras => memory.extras.at.at,
            Row::Still => 0.0,
        };
        let late = if wanted.row == Row::News { 0.0 } else { away / super::yours::PAGE * TRAIL };
        let moved = Vec2::new(-scrolled, late);
        card.copies.iter().for_each(|copy| parts.put(*copy, moved));
        let focused = here && piece.is_some() && wanted.piece == piece;
        if focused
            && app.page.tap
            && let Ok(mut press) = parts.presses.get_mut(card.copies[0])
        {
            press.tap();
        }
        let press = parts.give_way(&card.copies);
        if !focused {
            continue;
        }
        let (around, radius) = match wanted.look {
            Look::Post { .. } | Look::Shape => (Vec2::splat(RING), RADIUS + RING),
            Look::Facts(_) => (AROUND, RADIUS),
            _ => (Vec2::ZERO, RADIUS.min(wanted.place.height() / 2.0)),
        };
        let moved = moved + Vec2::new(0.0, away);
        let place = Rect { min: wanted.place.min + moved - around, max: wanted.place.max + moved + around };
        motion.focus = Some(Focus { item: (Strip::More, app.focus), place, radius, press });
    }
}

fn layout(app: &App, room: Room) -> [Rect; 3] {
    room.facts(app.verdict().1.len().min(room.most_facts()), !app.links().is_empty())
}

/// What belongs here at the moment, and where. `first` is the add-on at the left edge.
fn wanted(app: &App, room: Room, scrolled: f32, first: usize) -> Vec<Wanted> {
    let mut all = vec![];
    let mut put = |look, place, row, piece| all.push(Wanted { look, place, row, piece });
    let pieces = app.pieces();
    for (at, post) in app.news().iter().enumerate() {
        let place = Room::large(at);
        // Those far away are made when somebody goes there.
        if place.min.x - scrolled > room.0.x + 600.0 {
            break;
        }
        let large = at == 0;
        let title = shorten(&post.title, if large { 64 } else { 58 });
        let look = Look::Post { title, date: crate::state::date(post.when), large };
        put(look, place, Row::News, Some(Piece::News(at)));
    }
    if pieces.contains(&Piece::Waiting) {
        (0..5).for_each(|at| put(Look::Shape, Room::large(at), Row::News, (at == 0).then_some(Piece::Waiting)));
    }
    if pieces.contains(&Piece::Again) {
        let from = Room::large(0).min;
        put(Look::Sorry, Rect::from_corners(from, from + Vec2::new(560.0, CARD)), Row::Still, Some(Piece::Again));
    }
    let top = room.cards(!app.news().is_empty() || pieces.contains(&Piece::Waiting) || pieces.contains(&Piece::Again));
    let down = |place: Rect| Rect { min: place.min + Vec2::Y * top, max: place.max + Vec2::Y * top };
    let heading = |over: Rect| down(Rect::new(over.min.x, -HEADING, over.max.x, 30.0 - HEADING));
    let [facts, links, row] = layout(app, room);
    let (words, known) = app.verdict();
    if !known.is_empty() {
        put(Look::Heading(words), heading(facts), Row::Still, None);
        let known = known.into_iter().take(room.most_facts()).collect();
        put(Look::Facts(known), down(facts), Row::Still, Some(Piece::Facts));
    }
    for (at, link) in app.links().into_iter().enumerate() {
        if at == 0 {
            put(Look::Heading("Read more"), heading(links), Row::Still, None);
        }
        let size = (links.size() - 12.0) / 2.0;
        let corner = links.min + Vec2::new((at % LINKS) as f32, (at / LINKS) as f32) * (size + 12.0);
        put(Look::Link(link.name), down(Rect::from_corners(corner, corner + size)), Row::Still, Some(Piece::Link(at)));
    }
    let game = app.game().map_or("", |game| game.original_title());
    let (extras, alike) = (app.extras().len(), app.alike_count());
    // The heading of what is at the left edge stays there, and the next one comes along with its games.
    if extras + alike > 0 {
        let words = if first < extras { "Extras" } else { ALIKE };
        put(Look::Heading(words), heading(Room::extra(row, 0).0), Row::Still, None);
    }
    for (at, extra) in app.extras().iter().enumerate() {
        let place = down(Room::extra(row, at).0);
        let saving = (extra.savings_percent > 0 && !extra.installed).then(|| format!("−{}%", extra.savings_percent));
        let about = match &extra.price {
            _ if extra.installed => "Yours".into(),
            Some(price) => price.clone(),
            None => "Not for sale".into(),
        };
        let title = without(&extra.title, game);
        let look = Look::Extra {
            title,
            about,
            saving,
            sold: !extra.installed && extra.price.is_some(),
            tight: place.width() < 560.0,
        };
        put(look, place, Row::Extras, Some(Piece::Extra(at)));
    }
    for (at, (game, series)) in (0..alike).filter_map(|at| Some((at, app.alike(at)?))) {
        let place = Room::extra(row, extras + at).0;
        if at == 0 && first < extras {
            put(Look::Heading(ALIKE), heading(place), Row::Extras, None);
        }
        let about = if series { "Same series" } else { "In your library" }.into();
        let look =
            Look::Extra { title: game.title.clone(), about, saving: None, sold: false, tight: place.width() < 560.0 };
        put(look, down(place), Row::Extras, Some(Piece::Own(at)));
    }
    all
}

/// "Cake - Icing" is just "Icing" on the page of Cake.
fn without(title: &str, game: &str) -> String {
    let rest = title.strip_prefix(game).map(|rest| rest.trim_start_matches([' ', '-', '–', ':', '™', '®']));
    rest.filter(|rest| rest.chars().count() > 2).unwrap_or(title).to_owned()
}

/// Takes away what is out of date and adds one new thing. True when all of them are there.
fn build(memory: &mut Memory, wanted: Vec<Wanted>, nodes: &Nodes, motion: &Motion, parts: &mut Parts) -> bool {
    memory.cards.retain_mut(|card| {
        if wanted.contains(&card.wanted) {
            return true;
        }
        card.copies.iter().for_each(|copy| parts.leave(*copy, Vec2::ZERO));
        false
    });
    let mut missing = wanted.into_iter().filter(|wanted| !memory.cards.iter().any(|card| card.wanted == *wanted));
    let Some(wanted) = missing.next() else { return true };
    let last = missing.next().is_none();
    let Some((windows, row)) = memory.windows else { return true };
    let set = nodes.yours.more;
    // Inside of its window everything counts from there.
    let (layers, corner) = match wanted.row {
        Row::Extras => (windows, Vec2::new(row.min.x - SLACK, 0.0)),
        _ => (set.all(), Vec2::ZERO),
    };
    let card = spawn(&mut parts.commands, layers, corner, wanted, motion.unit, &memory.foot);
    memory.cards.push(card);
    last
}

fn spawn(
    commands: &mut Commands,
    [light, above, dark]: [Entity; 3],
    corner: Vec2,
    wanted: Wanted,
    unit: f32,
    foot: &Handle<Image>,
) -> Card {
    let place = Rect { min: wanted.place.min - corner, max: wanted.place.max - corner };
    let size = place.size();
    let radius = |radius: f32| BorderRadius::all(px(radius));
    let node = |round: f32| Node { border_radius: radius(round), ..at(place.min.x, place.min.y, size.x, size.y) };
    let flow = || Flow::arrive(0, FROM);
    let click = wanted.piece.map(|piece| (Click(Action::Piece(piece)), Press::default()));
    let mut pictures = vec![];
    let mut under = None;
    let mut copies = vec![];
    match &wanted.look {
        Look::Heading(words) => {
            let root = commands.spawn((node(0.0), flow(), Pickable::IGNORE, ChildOf(light))).id();
            commands.spawn((label(*words, 25.0, 700, theme::WHITE), ChildOf(root)));
            copies.push(root);
        }
        Look::Shape => {
            let root = commands.spawn((
                node(RADIUS),
                BackgroundColor(Color::NONE),
                Paint(EMPTY.with_alpha(0.5)),
                flow(),
                Press::default(),
                Pickable::IGNORE,
                ChildOf(above),
            ));
            copies.push(root.id());
        }
        Look::Post { title, date, large } => {
            let root =
                commands.spawn((node(RADIUS), BackgroundColor(Color::NONE), Paint(EMPTY), flow(), ChildOf(above))).id();
            let full = || Node { border_radius: radius(RADIUS), ..filling() };
            // Behind a picture that leaves room there is a blurred copy of it.
            let haze = picture(None, HAZE_PIXELS, Fit::Cover(SHAPE), full());
            pictures.push(commands.spawn((haze, ChildOf(root))).id());
            let shown = picture(None, pixels(place, unit), Fit::Whole(SHAPE), full());
            pictures.push(commands.spawn((shown, ChildOf(root))).id());
            let (node, rect) = shade(*large, None);
            let look = ImageNode {
                image: foot.clone(),
                image_mode: NodeImageMode::Stretch,
                color: Color::NONE,
                rect: Some(rect),
                ..default()
            };
            let entity = commands.spawn((node, look, Paint(theme::WHITE), Pickable::IGNORE, ChildOf(root))).id();
            under = Some(Shade { entity, large: *large, part: None });
            let (side, bottom) = if *large { (37.0, 30.0) } else { (24.0, 18.0) };
            let column = Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FlexEnd,
                padding: UiRect::new(px(side), px(side), px(0), px(bottom)),
                ..filling()
            };
            commands.spawn((column, Pickable::IGNORE, ChildOf(root))).with_children(|column| {
                let (small, tall) = if *large { (21.0, 44.0) } else { (19.0, 26.0) };
                column.spawn(label(date.as_str(), small, 500, theme::WHITE.with_alpha(0.82)));
                let words = text(name(title), tall, if *large { 800 } else { 700 }, Color::NONE);
                column.spawn((words, LineHeight::RelativeToFont(1.18), Paint(theme::WHITE)));
            });
            copies.push(root);
        }
        _ => {
            let fill = if matches!(wanted.look, Look::Facts(_)) { Color::NONE } else { GLASS };
            let round = RADIUS.min(size.y / 2.0);
            let root =
                commands.spawn((node(round), BackgroundColor(Color::NONE), Paint(fill), flow(), ChildOf(light))).id();
            copies.push(root);
            if matches!(wanted.look, Look::Extra { .. }) {
                let frame = commands.spawn((node(round), flow(), Pickable::IGNORE, ChildOf(above))).id();
                let height = CARD - 24.0;
                let spot = Node { border_radius: radius(16.0), ..at(12.0, 12.0, height * HEADER, height) };
                let empty = commands
                    .spawn((spot, BackgroundColor(Color::NONE), Paint(EMPTY), Pickable::IGNORE, ChildOf(frame)))
                    .id();
                let load = (height * HEADER * unit).ceil() as u32;
                let shown = picture(None, load, Fit::Cover(HEADER), Node { border_radius: radius(16.0), ..filling() });
                pictures.push(commands.spawn((shown, ChildOf(empty))).id());
                copies.push(frame);
            }
            let copy = commands
                .spawn((Node { overflow: Overflow::clip(), ..node(round) }, flow(), Pickable::IGNORE, ChildOf(dark)))
                .id();
            for (root, dark) in [(root, false), (copy, true)] {
                commands.entity(root).with_children(|inside| fill_in(inside, &wanted.look, wanted.place.width(), dark));
            }
            copies.push(copy);
        }
    }
    if let Some(click) = click {
        commands.entity(copies[0]).insert(click);
    }
    Card { wanted, copies, pictures, shade: under }
}

/// The words of a card, for the glass below the plate or for the plate itself.
fn fill_in(card: &mut ChildSpawnerCommands, look: &Look, wide: f32, dark: bool) {
    let strong = if dark { theme::DARK } else { theme::WHITE };
    let soft = if dark { GREY } else { strong.with_alpha(0.78) };
    let row = |gap: f32| Node { column_gap: px(gap), align_items: AlignItems::Center, ..filling() };
    let column =
        || Node { flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, ..default() };
    match look {
        Look::Facts(facts) => {
            _ = card.spawn((row(0.0), Pickable::IGNORE)).with_children(|row| {
                let room = wide / facts.len() as f32;
                for (word, about) in facts {
                    let part = Node { width: px(room), row_gap: px(12), ..column() };
                    row.spawn((part, Pickable::IGNORE)).with_children(|column| {
                        let (word, size) =
                            fit(word, room - 15.0, &[62.0, 50.0, 42.0, 36.0, 32.0].map(|size| (size, 1)));
                        let big = text(word, size, 800, Color::NONE);
                        column.spawn((big, TextLayout::no_wrap(), LineHeight::RelativeToFont(1.0), Paint(strong)));
                        column.spawn(label(*about, 23.0, 600, soft));
                    });
                }
            })
        }
        Look::Link(name) => {
            let sides =
                Node { padding: px(20).horizontal(), justify_content: JustifyContent::SpaceBetween, ..row(8.0) };
            card.spawn((sides, Pickable::IGNORE)).with_children(|row| {
                row.spawn(label(*name, 21.0, 600, strong));
                row.spawn(icon(Icon::Out, 20.0, soft));
            });
        }
        Look::Sorry => {
            let sides =
                Node { padding: px(32).horizontal(), justify_content: JustifyContent::SpaceBetween, ..row(20.0) };
            card.spawn((sides, Pickable::IGNORE)).with_children(|row| {
                row.spawn((column(), Pickable::IGNORE)).with_children(|column| {
                    column.spawn(label("The news could not be loaded", 21.0, 600, soft));
                    column.spawn(label("Try again", 30.0, 700, strong));
                });
                row.spawn(icon(Icon::Again, 34.0, strong));
            });
        }
        Look::Extra { title, about, saving, sold, tight } => {
            let left = 12.0 + (CARD - 24.0) * HEADER + if *tight { 18.0 } else { 22.0 };
            let words = Node {
                position_type: PositionType::Absolute,
                left: px(left),
                right: px(22),
                height: percent(100),
                row_gap: px(2),
                overflow: Overflow::clip(),
                ..column()
            };
            card.spawn((words, Pickable::IGNORE)).with_children(|column| {
                column
                    .spawn((label(name(title), if *tight { 22.0 } else { 26.0 }, 600, strong), Cut::new(name(title))));
                let green = if dark { SAVING_DARK } else { SAVING };
                let color = if saving.is_some() {
                    green
                } else if *sold {
                    strong
                } else {
                    soft
                };
                let words = saving.as_ref().map_or_else(|| about.clone(), |saving| format!("{about}  {saving}"));
                column.spawn(label(words, 23.0, 600, color));
            });
        }
        Look::Heading(_) | Look::Shape | Look::Post { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{super::setup, *};
    use crate::{
        state::more_tests::page,
        views::{
            Screen,
            parts::tests::{run, stage},
        },
    };

    fn part(state: App) -> bevy::app::App {
        let mut app = stage(state, Screen::Page);
        app.init_resource::<Still>()
            .init_resource::<super::super::yours::Icons>()
            .insert_resource(Motion {
                open: true,
                unit: 1.0,
                room: Room(Vec2::new(2544.0, 1044.0)),
                game: "steam:7".into(),
                ..default()
            })
            .add_systems(Startup, setup)
            .add_systems(Update, (super::super::yours::systems(), update).chain());
        run(&mut app, 2.0);
        app
    }

    fn words(app: &mut bevy::app::App) -> Vec<String> {
        app.world_mut().query::<&Text>().iter(app.world()).map(|text| text.0.clone()).collect()
    }

    #[test]
    fn every_state_says_what_to_do() {
        for (news, extras, said) in [
            (Ok(5), 3, vec!["Post 4", "Runs well here", "Verified", "12,345", "ProtonDB", "Extras", "Icing 2"]),
            (Err("Offline.".into()), 0, vec!["Try again", "Read more"]),
            (Ok(0), 0, vec!["Runs well here"]),
        ] {
            let mut app = part(page(news, extras));
            let words = words(&mut app);
            for said in said {
                assert!(words.iter().any(|word| word == said), "{said} in {words:?}");
            }
            assert!(app.world().resource::<Motion>().focus.is_some());
        }
    }

    #[test]
    fn a_long_row_is_made_bit_by_bit_and_then_rests() {
        let mut app = part(page(Ok(20), 0));
        assert!(!words(&mut app).contains(&"Post 19".into()));
        app.world_mut().clear_trackers();
        let mut looks = app.world_mut().query_filtered::<Entity, Or<(Changed<crate::parts::Pose>, Changed<Paint>)>>();
        run(&mut app, 1.0 / 60.0);
        assert_eq!(looks.iter(app.world()).count(), 0);
    }

    #[test]
    fn titles_lose_the_name_of_the_game() {
        assert_eq!(without("Cake - Icing", "Cake"), "Icing");
        assert_eq!(without("Cake: Blood™ and Wine", "Cake"), "Blood™ and Wine");
        assert_eq!(without("Cake 2", "Cake"), "Cake 2");
    }
}
