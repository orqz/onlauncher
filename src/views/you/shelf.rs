//! A shelf: large covers next to each other, each with the user's rating and note below it, and the selected game above
//! them.
use super::{Layout, fact, root};
use crate::{
    art::Art,
    backdrop::{INSET, Stage},
    input::Click,
    motion::{Feel, Spring, snap, stretch},
    parts::{
        Covered, Cut, Fade, Fit, Flow, Icon, Paint, Picture, Press, at, centered, filling, fit, heading, label,
        main_button, picture, plate, stars, stars_width,
    },
    state::{Action, App, Tab},
    theme::{self, text},
    views::{
        Screen, Slide, differs,
        kit::{Kit, Leaving},
    },
    worker::Worker,
    you::{self, Item, Part, View},
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::history::Date;

const COVER: Vec2 = Vec2::new(320.0, 480.0);
const PITCH: f32 = COVER.x + 46.0;
const TOP: f32 = INSET + 402.0;
/// How far the plate extends beyond the cover, and the space for text below it.
const EDGE: f32 = 12.0;
const WORDS: f32 = 100.0;
const RADIUS: f32 = 26.0;
/// More space before the games of an older year.
const YEAR: f32 = 74.0;
/// Scale of covers that are not selected, and the colour behind games without one.
const SMALL: f32 = 0.9;
/// New covers per frame.
const AT_ONCE: usize = 2;
const STARS: f32 = 30.0;

const LOGO: Vec2 = Vec2::new(460.0, 112.0);
const LOGO_PIXELS: u32 = 1000;

/// The text below a cover.
#[derive(Clone, PartialEq, Debug, Default)]
struct About {
    halves: u8,
    lines: Vec<String>,
}

fn about_item(app: &App, item: &Item, today: Date) -> About {
    let game = item.game.and_then(|at| app.games.get(at));
    let mut about = About::default();
    match app.you.view {
        View::Finished => {
            about.halves = app.config.rating(&item.id).map_or(0, |rating| rating.halves());
            if about.halves == 0 {
                about.lines.push(crate::words::name(&item.title));
            }
            about.lines.extend(item.finished.map(|date| date.text(today)));
        }
        View::Playing => {
            let minutes = game.and_then(|game| game.playtime).filter(|minutes| *minutes > 0);
            about.lines.push(minutes.map_or("Not played yet".into(), |minutes| you::time(u64::from(minutes) * 60)));
            let last = game.and_then(|game| game.last_played).filter(|last| *last > 0).map(Date::of);
            about.lines.extend(last.map(|date| match date == today {
                true => "Played today".into(),
                false => format!("Last played {}", date.text(today)),
            }));
        }
        _ => about.lines.push(crate::words::name(&item.title)),
    }
    about
}

/// The position of each cover, relative to the first one, and the year above the first one of an older year.
fn places(items: &[Item], this_year: i32) -> Vec<(f32, Option<String>)> {
    // Only finished games are in groups.
    let dated = items.iter().any(|item| item.finished.is_some());
    let mut gaps = 0.0;
    let mut before = Some(this_year);
    let place = |(index, item): (usize, &Item)| {
        let now = if dated { item.finished.map(|date| date.year) } else { before };
        let starts = now != before;
        before = now;
        if starts && index > 0 {
            gaps += YEAR;
        }
        let words = starts.then(|| now.map_or("Earlier".into(), |year| year.to_string()));
        (index as f32 * PITCH + gaps, words)
    };
    items.iter().enumerate().map(place).collect()
}

/// The scroll position at which the selected cover and the next one are visible.
fn scrolled(places: &[f32], selected: usize, now: f32, room: f32) -> f32 {
    let Some(&at) = places.get(selected) else { return 0.0 };
    let next = places.get(selected + 1).unwrap_or(&at) + COVER.x - room;
    let before = selected.checked_sub(1).map_or(0.0, |before| places[before]);
    let end = (places.last().unwrap_or(&0.0) + COVER.x - room).max(0.0);
    // On a narrow screen the selected one matters more than its neighbours.
    now.max(next).min(before.max(next)).clamp(0.0, end).max(at + COVER.x - room).min(at)
}

struct Card {
    id: String,
    index: usize,
    root: Entity,
    cover: Entity,
    words: Option<(About, [Entity; 2])>,
    year: Option<(String, Entity)>,
    /// Remaining distance to its place after the row was sorted again.
    slip: Spring,
    size: Spring,
    seen: Spring,
    wait: f32,
    /// Where it was drawn last.
    x: f32,
    leaving: bool,
}

#[derive(Default)]
pub struct Memory {
    made_for: Option<(Layout, u32, View)>,
    /// The root, the plate, and the covers above it.
    parts: Option<[Entity; 3]>,
    today: Option<Date>,
    cards: Vec<Card>,
    plate: Spring,
    scroll: Spring,
    goal: f32,
    selected: usize,
    here: Spring,
    placed: bool,
}

pub fn covers(
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut app: ResMut<App>,
    mut stage: ResMut<Stage>,
    mut pictures: Query<&mut Picture>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some(screen) = root(&screens) else { return };
    let made_for = app.you.is_shelf().then_some((*layout, app.you.visits, app.you.view));
    if memory.made_for != made_for {
        if let Some([old, ..]) = memory.parts.take() {
            kit.leave(old, 0, Vec2::new(0.0, 40.0));
        }
        *memory = Memory { made_for, ..default() };
        if made_for.is_some() {
            memory.parts = Some(spawn(&mut kit.commands, screen));
            memory.today = Some(Date::today());
        }
    }
    let (Some([_, plate, top]), Some(today)) = (memory.parts, memory.today) else { return };
    let items = &app.you.items;
    let count = items.len();
    let selected = app.you.selected.min(count.saturating_sub(1));
    let (places, years): (Vec<f32>, Vec<Option<String>>) = places(items, today.year).into_iter().unzip();

    if selected != memory.selected && count > 0 {
        stage.travel = Vec2::new(if selected > memory.selected { 1.0 } else { -1.0 }, 0.0);
        memory.selected = selected;
    }
    // A held direction already leans towards the next cover.
    let at_selected = places.get(selected).copied().unwrap_or(0.0);
    let lean = if app.you.part == Part::Games { app.lean.x } else { 0.0 };
    let beside = if lean < 0.0 { selected.checked_sub(1) } else { Some(selected + 1) };
    let beside = beside.and_then(|beside| places.get(beside)).copied().unwrap_or(at_selected);
    let target = at_selected + (beside - at_selected) * lean.abs().min(1.0);
    memory.goal = scrolled(&places, selected, memory.goal, layout.room());
    let feel = |feel: Feel| if memory.placed { kit.still.feel(feel) } else { Feel::from(f32::INFINITY) };
    let (quick, scrolling) = (feel(Feel::QUICK), feel(Feel::from(17.0)));
    memory.plate.follow(target, quick, dt);
    memory.scroll.follow(memory.goal, scrolling, dt);
    memory.placed |= count > 0;
    memory.here.follow((count > 0) as u8 as f32, Feel::QUICK, dt);
    let scroll = memory.scroll.at;

    for card in &mut memory.cards {
        match items.iter().position(|item| item.id == card.id) {
            Some(index) => {
                card.leaving = false;
                if index != card.index {
                    card.index = index;
                    card.slip.at = card.x - places[index];
                    kit.commands.entity(card.root).insert(Click(Action::Pick(index)));
                }
            }
            None => card.leaving = true,
        }
    }
    // The visible ones, and one more at each end so that pictures are loaded in time.
    let near = |x: f32| (-1.5 * PITCH - theme::EDGE..layout.screen.x).contains(&(x - scroll));
    memory.cards.retain(|card| {
        let stays =
            if card.leaving { card.seen.at > 0.02 } else { near(places[card.index]) || card.slip.at.abs() > 1.0 };
        if !stays {
            kit.commands.entity(card.root).despawn();
        }
        stays
    });
    let mut made = 0;
    for (index, item) in items.iter().enumerate() {
        if made == AT_ONCE {
            break;
        }
        if !near(places[index]) || memory.cards.iter().any(|card| card.id == item.id) {
            continue;
        }
        let mut new = card(&mut kit.commands, top, item, index);
        new.wait = made as f32 * 0.02;
        memory.cards.push(new);
        made += 1;
    }

    for card in &mut memory.cards {
        card.wait -= dt;
        if card.wait <= 0.0 {
            card.slip.follow(0.0, kit.still.feel(Feel::NORMAL), dt);
            card.size.follow(if card.leaving { SMALL } else { 1.0 }, kit.still.feel(Feel::NORMAL), dt);
            card.seen.follow(!card.leaving as u8 as f32, if card.leaving { Feel::QUICK } else { Feel::NORMAL }, dt);
        }
        if !card.leaving {
            card.x = places[card.index] + card.slip.at;
        }
        let x = snap(card.x - scroll, layout.unit);
        kit.put(card.root, Vec2::new(x, 0.0), Vec2::splat(card.size.at));
        // Covers fade out before they get below the menu.
        let seen = card.seen.at.clamp(0.0, 1.0) * (1.0 + x.min(0.0) / 150.0).clamp(0.0, 1.0);
        kit.fade(card.root, seen);
        let Some(item) = items.get(card.index).filter(|_| !card.leaving) else { continue };
        if let Some(game) = item.game.and_then(|at| app.games.get(at))
            && let Ok(mut picture) = pictures.get_mut(card.cover)
        {
            let path = app.cover(game);
            if picture.path() != path.as_ref() {
                picture.set(path);
            }
        }
        let about = about_item(&app, item, today);
        if card.words.as_ref().is_none_or(|(old, _)| *old != about) {
            if let Some((_, old)) = card.words.take() {
                old.into_iter().for_each(|part| kit.commands.entity(part).despawn());
            }
            let copies = [None, Some(plate)].map(|plate| words(&mut kit.commands, card.root, &about, plate));
            card.words = Some((about, copies));
        }
        let year = years[card.index].as_ref();
        if card.year.as_ref().map(|(year, _)| year) != year {
            if let Some((_, old)) = card.year.take() {
                kit.commands.entity(old).despawn();
            }
            card.year = year.map(|year| {
                let node = Node { position_type: PositionType::Absolute, left: px(6), top: px(-44), ..default() };
                let words = (label(year.as_str(), 21.0, 600, theme::SOFT), node, ChildOf(card.root));
                (year.clone(), kit.commands.spawn(words).id())
            });
        }
    }

    if app.bypass_change_detection().you.tap {
        app.bypass_change_detection().you.tap = false;
        kit.tap(plate);
    }
    // The cover shrinks together with the plate, whichever of them is pressed.
    let root = memory.cards.iter().find(|card| card.index == selected && !card.leaving).map(|card| card.root);
    let give = root.map_or(1.0, |root| kit.press(root));
    let tapped = kit.press(plate);
    if let Some(root) = root.filter(|_| tapped != 1.0)
        && let Ok(mut pose) = kit.poses.get_mut(root)
    {
        pose.scale *= tapped;
    }
    let x = snap(memory.plate.at - scroll, layout.unit) - EDGE;
    let speed = memory.plate.speed() - memory.scroll.speed();
    kit.put(plate, Vec2::new(x, 0.0), stretch(speed * 0.7).yx() * give);
    kit.fade(plate, memory.here.at);
    if Screen::of(&app) == Screen::You && root.is_some() {
        stage.origin = Vec2::new(theme::EDGE + x + EDGE + COVER.x / 2.0, TOP + COVER.y / 2.0);
    }
}

fn spawn(commands: &mut Commands, screen: Entity) -> [Entity; 3] {
    let node = at(theme::EDGE, TOP, 0.0, 0.0);
    let root = commands.spawn((node, Flow::arrive(0, Vec2::new(0.0, 40.0)), Pickable::IGNORE, ChildOf(screen))).id();
    let size = Vec2::new(COVER.x + 2.0 * EDGE, COVER.y + EDGE + WORDS);
    let plate = commands.spawn((plate(at(0.0, -EDGE, size.x, size.y), 36.0), Fade(0.0), ChildOf(root))).id();
    let top = commands.spawn((at(0.0, 0.0, 0.0, 0.0), Pickable::IGNORE, ChildOf(root))).id();
    [root, plate, top]
}

fn card(commands: &mut Commands, top: Entity, item: &Item, index: usize) -> Card {
    let round = || BorderRadius::all(px(RADIUS));
    let node = Node { border_radius: round(), ..at(0.0, 0.0, COVER.x, COVER.y) };
    let shape = (node, BackgroundColor(Color::NONE), Paint(theme::CARD), Press::default(), Click(Action::Pick(index)));
    let root = commands.spawn((shape, Fade(0.0), ChildOf(top))).id();
    // Below the cover, for games without one.
    let (title, size) = fit(&crate::words::name(&item.title), COVER.x - 48.0, &[(30.0, 3), (25.0, 4), (22.0, 5)]);
    let node = Node { align_items: AlignItems::Center, padding: px(24).all(), ..filling() };
    commands.spawn((node, Pickable::IGNORE, ChildOf(root))).with_child((
        text(title, size, 700, Color::NONE),
        TextLayout::justify(Justify::Center),
        Node { width: percent(100), ..default() },
        LineHeight::RelativeToFont(1.15),
        Paint(theme::SOFT),
    ));
    let cover = picture(None, 480, Fit::Cover(COVER.x / COVER.y), Node { border_radius: round(), ..filling() });
    let cover = commands.spawn((cover, ChildOf(root))).id();
    Card {
        id: item.id.clone(),
        index,
        root,
        cover,
        words: None,
        year: None,
        slip: Spring::rest(0.0),
        size: Spring::rest(SMALL),
        seen: Spring::rest(0.0),
        wait: 0.0,
        x: 0.0,
        leaving: false,
    }
}

/// One copy of the text below a cover. With a plate it is the dark one, which is only visible there.
fn words(commands: &mut Commands, card: Entity, about: &About, plate: Option<Entity>) -> Entity {
    let color = if plate.is_some() { theme::DARK } else { theme::WHITE };
    let node = Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(7),
        overflow: Overflow::clip(),
        ..at(6.0, COVER.y + 18.0, COVER.x - 12.0, WORDS - 24.0)
    };
    let root = commands.spawn((node, Pickable::IGNORE, ChildOf(card))).id();
    if let Some(plate) = plate {
        commands.entity(root).insert(Covered(plate));
    }
    if about.halves > 0 {
        commands.spawn((stars(about.halves, STARS, color), ChildOf(root)));
    }
    for line in &about.lines {
        // Both copies are equally bold, or the letters would not match.
        commands.spawn((label(line.as_str(), 21.0, 700, color), Cut::new(line.as_str()), ChildOf(root)));
    }
    root
}

/// The row below the logo.
#[derive(Clone, PartialEq, Debug)]
struct Facts {
    halves: u8,
    played: Option<String>,
    note: String,
}

struct Group {
    id: String,
    facts: Facts,
    room: f32,
    root: Entity,
    parts: [Entity; 2],
}

#[derive(Default)]
pub struct Above {
    group: Option<Group>,
}

pub fn about(
    app: Res<App>,
    stage: Res<Stage>,
    layout: Res<Layout>,
    worker: Res<Worker>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut art: ResMut<Art>,
    mut kit: Kit,
    mut memory: Local<Above>,
) {
    let memory = &mut *memory;
    // While the screen leaves, the text stays as it is.
    if Screen::of(&app) != Screen::You {
        return;
    }
    let item = app.you.item().filter(|_| app.you.is_shelf());
    let game = item.and_then(|item| app.games.get(item.game?));
    let facts = game.map(|game| Facts {
        halves: app.config.rating(&game.id).map_or(0, |rating| rating.halves()),
        played: game.playtime.filter(|minutes| *minutes > 0).map(|minutes| match minutes {
            1..60 => format!("{minutes} min"),
            _ => format!("{} h", minutes / 60),
        }),
        // One line, whatever was typed.
        note: app.config.note(&game.id).split_whitespace().collect::<Vec<_>>().join(" "),
    });
    let same = |group: &Group| {
        game.is_some_and(|game| game.id == group.id)
            && facts.as_ref() == Some(&group.facts)
            && group.room == layout.room()
    };
    let travel = Vec2::new(stage.travel.x, 0.0) * 64.0;
    if let Some(group) = memory.group.take_if(|group| !same(group)) {
        for (order, part) in group.parts.into_iter().enumerate() {
            kit.leave(part, order, travel);
        }
        kit.commands.entity(group.root).insert(Leaving(1.0));
    }
    // While the row is scrolled fast, text would only flicker.
    let (Some(game), Some(facts), None) = (game, facts, &memory.group) else { return };
    if !app.settled() {
        return;
    }
    let Some(screen) = root(&screens) else { return };
    let room = layout.room();
    let root =
        kit.commands.spawn((at(theme::EDGE, INSET + 160.0, room, 190.0), Pickable::IGNORE, ChildOf(screen))).id();
    let node = Node { align_items: AlignItems::FlexEnd, ..at(0.0, 0.0, room, LOGO.y) };
    let title = kit.commands.spawn((node, Flow::arrive(1, -travel), Pickable::IGNORE, ChildOf(root))).id();
    match app.logo(game).filter(|path| !art.failed(path)) {
        Some(path) => {
            art.get(&path, LOGO_PIXELS, &worker);
            kit.commands.spawn((picture(Some(path), LOGO_PIXELS, Fit::Within(LOGO), Node::default()), ChildOf(title)));
        }
        None => {
            let sizes = [(66.0, 1), (52.0, 2)];
            let words = heading(&crate::words::name(&game.title), room.min(1100.0), &sizes, 1.04);
            kit.commands.spawn((words, ChildOf(title)));
        }
    }
    let node = Node { column_gap: px(36), align_items: AlignItems::Center, ..at(0.0, 142.0, room, 40.0) };
    let row = kit.commands.spawn((node, Flow::arrive(3, -travel), Pickable::IGNORE, ChildOf(root))).id();
    let mut used = 0.0;
    if facts.halves > 0 {
        kit.commands.spawn((stars(facts.halves, 40.0, theme::WHITE), ChildOf(row)));
        used += stars_width(40.0) + 36.0;
    }
    if let Some(played) = &facts.played {
        fact(&mut kit.commands, row, played, "played");
        used += 220.0;
    }
    if !facts.note.is_empty() {
        let note = format!("“{}”", facts.note);
        let node = Node { width: px((room - used).clamp(200.0, 900.0)), overflow: Overflow::clip(), ..default() };
        kit.commands
            .spawn((node, Pickable::IGNORE, ChildOf(row)))
            .with_child((label(note.as_str(), 25.0, 600, theme::WHITE), Cut::new(note)));
    }
    memory.group = Some(Group { id: game.id.clone(), facts, room, root, parts: [title, row] });
}

#[derive(Default)]
pub struct Nothing {
    shown: Option<Option<(&'static str, u32)>>,
    part: Option<Entity>,
}

pub fn empty(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut kit: Kit,
    mut memory: Local<Nothing>,
) {
    let words = match app.you.view {
        _ if !app.you.items.is_empty() => None,
        View::Playing => Some("You are not playing anything yet"),
        View::Backlog => Some("Your backlog is empty"),
        View::Finished => Some("Nothing finished yet"),
        _ => None,
    };
    let now = words.map(|words| (words, app.you.visits));
    if !differs(&mut memory.shown, now) {
        return;
    }
    if let Some(old) = memory.part.take() {
        kit.leave(old, 0, Vec2::new(0.0, -30.0));
    }
    let (Some((words, _)), Some(screen)) = (now, root(&screens)) else { return };
    let node = Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(38),
        ..centered(at(theme::EDGE, layout.screen.y * 0.36, layout.room(), 300.0))
    };
    let part =
        kit.commands.spawn((node, Flow::arrive(1, Vec2::new(0.0, 40.0)), Pickable::IGNORE, ChildOf(screen))).id();
    kit.commands.entity(part).with_child(label(words, 52.0, 700, theme::WHITE));
    kit.commands.entity(part).with_child((main_button("All games", Icon::Home), Click(Action::Open(Tab::Search))));
    memory.part = Some(part);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(year: Option<i32>) -> Item {
        let finished = year.map(|year| Date { year, month: 3, day: 1 });
        Item { id: String::new(), title: String::new(), game: None, seconds: 0, finished }
    }

    #[test]
    fn older_years_stand_apart() {
        let items = [Some(2026), Some(2026), Some(2025), Some(2025), None].map(item);
        let found = places(&items, 2026);
        let years: Vec<_> = found.iter().map(|(_, year)| year.as_deref()).collect();
        assert_eq!(years, [None, None, Some("2025"), None, Some("Earlier")]);
        assert_eq!(found[1].0, PITCH);
        assert_eq!(found[2].0, 2.0 * PITCH + YEAR);
        assert_eq!(found[4].0, 4.0 * PITCH + 2.0 * YEAR);
        // Other shelves have no years, and neither do games from before the date was saved.
        assert!(places(&[item(None), item(None)], 2026).iter().all(|(_, year)| year.is_none()));
        assert_eq!(places(&[item(Some(2024))], 2026), [(0.0, Some("2024".into()))]);
    }

    #[test]
    fn the_selected_cover_can_always_be_seen() {
        for count in [1, 4, 6, 30] {
            let places: Vec<f32> = places(&vec![item(None); count], 2026).into_iter().map(|(x, _)| x).collect();
            for room in [900.0, 1492.0, 2152.0] {
                let mut scroll = 0.0;
                for selected in (0..count).chain((0..count).rev()) {
                    scroll = scrolled(&places, selected, scroll, room);
                    let x = places[selected] - scroll;
                    assert!(x >= 0.0 && x + COVER.x <= room + 0.01, "{selected} of {count} at {x} in {room}");
                }
                assert_eq!(scroll, 0.0);
            }
        }
    }
}
