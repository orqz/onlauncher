//! The selected game: its logo, its facts, and the buttons. Everything but the buttons is replaced when the game
//! changes.
use super::{EDGE as SIDE, Layout, Screen, Slide, Target, reason};
use crate::{
    art::Art,
    aside::Trip,
    backdrop::{INSET, Stage},
    friends::Friends,
    input::Click,
    motion::{Feel, Spring},
    parts::{
        Count, Drawn, Exit, Fade, Fit, Flow, Icon, Paint, Picture, Pose, Word, filling, heading, label, main_button,
        picture, pill, second_button, tag,
    },
    state::{Action, App, Button, Zone, hours},
    theme::{self, text},
    views::{
        GameLogo, PlayButton,
        kit::{Kit, Leaving},
        page::{MoreButtons, PlaySpot, Recedes},
    },
    worker::Worker,
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::{Game, Source};

pub const EDGE: f32 = SIDE + 150.0;
/// Width of Play and the button next to it, with the longest labels.
pub const BUTTONS: f32 = 640.0;
const BOTTOM: f32 = INSET + 62.0;
const BUTTON: f32 = 86.0;
/// The circle in the main button: its size, and its distance from the left.
const CIRCLE: f32 = 44.0;
const CIRCLE_AT: f32 = 21.0;
/// The direction of the text when a game takes over.
const AWAY: Vec2 = Vec2::new(-480.0, 0.0);
/// Largest size of a game's logo.
const LOGO: Vec2 = Vec2::new(640.0, 230.0);
const LOGO_PIXELS: u32 = 1000;
/// How far parts move when the game changes.
const TRAVEL: f32 = 64.0;

#[derive(Default)]
pub struct Buttons {
    parts: Option<[Entity; 3]>,
    /// Whether it is a favourite, and whether the page is open.
    favourite: Option<(bool, bool)>,
    here: Spring,
    play: Spring,
    second: Spring,
    /// Fills the play button from its circle once it is pressed.
    fill: Option<Entity>,
    filled: Spring,
}

pub fn buttons(
    app: Res<App>,
    (trip, stage, layout): (Res<Trip>, Res<Stage>, Res<Layout>),
    screens: Query<(Entity, &Screen, &Slide)>,
    mut drawn: Query<&mut Drawn>,
    mut words: Query<&mut Word>,
    mut views: Query<&mut Visibility>,
    mut plays: Query<(&ComputedNode, &mut PlayButton)>,
    mut kit: Kit,
    mut memory: Local<Buttons>,
) {
    let memory = &mut *memory;
    let Some((screen, _, slide)) = screens.iter().find(|(_, s, _)| **s == Screen::Front) else { return };
    let Some([row, play, second]) = memory.parts else {
        let node = Node {
            position_type: PositionType::Absolute,
            left: px(EDGE),
            bottom: px(BOTTOM),
            height: px(BUTTON),
            column_gap: px(14),
            align_items: AlignItems::Center,
            ..default()
        };
        let row = kit
            .commands
            .spawn((node, Fade(0.0), Exit::towards(6, Vec2::new(0.0, 240.0)), Pickable::IGNORE, ChildOf(screen)))
            .id();
        let below = Vec2::new(0.0, 170.0);
        // The page of the game moves Play and hides the rest.
        let spot = kit.commands.spawn((Node::default(), PlaySpot, Pickable::IGNORE, ChildOf(row))).id();
        let rest = Node { column_gap: px(14), align_items: AlignItems::Center, ..default() };
        let rest = kit.commands.spawn((rest, Recedes, MoreButtons, Pickable::IGNORE, ChildOf(row))).id();
        let play = (main_button("Play", Icon::Play), Click(Action::Play), Target(Zone::Play));
        let play = kit.commands.spawn((play, PlayButton::default(), Flow::arrive(1, below), ChildOf(spot))).id();
        let second = second_button("Add to favourites", Icon::Star);
        let second = kit
            .commands
            .spawn((second, Click(Action::Favourite), Target(Zone::Favourite), Flow::arrive(3, below), ChildOf(rest)))
            .id();
        let fill = kit
            .commands
            .spawn((pill(Node { left: px(0), top: px(0), ..filling() }, theme::DARK), Pickable::IGNORE))
            .id();
        kit.commands.entity(play).insert_children(0, &[fill]);
        memory.fill = Some(fill);
        memory.parts = Some([row, play, second]);
        return;
    };

    let dt = kit.dt();
    memory.here.follow(app.front_game().is_some() as u8 as f32, Feel::NORMAL, dt);
    let beside = layout.beside(stage.friends);
    kit.fade(row, memory.here.at * beside);
    if let Ok(mut visibility) = views.get_mut(row) {
        // Invisible buttons can't be clicked.
        visibility.set_if_neq(if beside > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    }
    let focus = |zone, button| {
        let here = match app.page_open {
            _ if app.options.is_some() => false,
            true => app.button() == Some(button),
            false => app.zone == zone && !app.menu,
        };
        here as u8 as f32
    };
    memory.play.follow(focus(Zone::Play, Button::Play), Feel::POP, dt);
    memory.second.follow(focus(Zone::Favourite, Button::Favourite), Feel::QUICK, dt);
    if let Ok((node, mut button)) = plays.get_mut(play) {
        let empty = 1.0 - memory.filled.at.clamp(0.0, 1.0);
        kit.ring(play, memory.play.at, memory.here.at * empty * slide.seen());
        memory.filled.follow(trip.is_away() as u8 as f32, Feel::from(17.0), dt);
        let filled = memory.filled.at.clamp(0.0, 1.0);
        let size = (node.size * node.inverse_scale_factor).max(Vec2::ONE);
        if let Some(fill) = memory.fill {
            // It starts hidden behind the circle, including its corners.
            let scale = (CIRCLE * 0.7 / size).lerp(Vec2::ONE, filled);
            let from = CIRCLE_AT + CIRCLE / 2.0 - size.x / 2.0;
            kit.put(fill, Vec2::new(from * (1.0 - filled), 0.0), scale);
            kit.paint(fill, theme::DARK.with_alpha((filled * 20.0).min(1.0)));
        }
        if button.filled != filled {
            button.filled = filled;
        }
    }
    kit.light_up(second, memory.second.at.clamp(0.0, 1.0));

    let favourite = app.front_game().is_some_and(|game| app.favourite(game));
    if memory.favourite != Some((favourite, app.page_open)) {
        memory.favourite = Some((favourite, app.page_open));
        for part in kit.children.iter_descendants(second) {
            if let Ok(mut icon) = drawn.get_mut(part) {
                icon.set(if favourite { Icon::StarFilled } else { Icon::Star });
            }
            if let Ok(mut word) = words.get_mut(part) {
                word.now = match (app.page_open, favourite) {
                    (true, _) => "Favourite",
                    (false, true) => "In your favourites",
                    (false, false) => "Add to favourites",
                }
                .into();
            }
        }
    }
}

/// The text about one game.
struct Group {
    root: Entity,
    /// The parts that animate separately, from top to bottom.
    parts: Vec<Entity>,
    /// Contains the tag. Always there, so that nothing moves without one.
    head: Entity,
    /// The block with the logo or the title in it, and the logo.
    name: Entity,
    logo: Option<Entity>,
    title: String,
    /// Game id, or a message in place of a game.
    about: String,
    /// The game on Steam it is about, which the user can change.
    appid: Option<u32>,
    tag: Option<String>,
    /// The empty space for the description until it is known.
    waiting: Option<Entity>,
    facts: Facts,
}

#[derive(Default)]
pub struct Words {
    group: Option<Group>,
    width: f32,
}

pub fn words(
    app: Res<App>,
    friends: Res<Friends>,
    stage: Res<Stage>,
    layout: Res<Layout>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen, &Slide)>,
    mut art: ResMut<Art>,
    mut pictures: Query<&mut Picture>,
    mut kit: Kit,
    mut memory: Local<Words>,
) {
    let Some((screen, _, slide)) = screens.iter().find(|(_, s, _)| **s == Screen::Front) else { return };
    let memory = &mut *memory;

    // While the screen leaves, the text stays as it is.
    if !Screen::Front.shown_on(Screen::of(&app)) {
        return;
    }
    let game = app.front_game();
    let about = match game {
        Some(game) => game.id.as_str(),
        None if app.loading => "Looking for your games",
        None => "Your games will show up here",
    };
    // Parts leave in the direction of the selection, and the new ones follow them.
    let travel = stage.travel * TRAVEL;
    let width = layout.words();
    let appid = game.and_then(|game| game.steam_appid);
    let other = |group: &Group| (&*group.about, group.appid) != (about, appid);
    if memory.group.as_ref().is_some_and(|group| other(group) || memory.width != width)
        && let Some(group) = memory.group.take()
    {
        // They were never visible, so the new ones start from the beginning.
        let seen = slide.seen() > 0.2;
        for (order, part) in group.parts.iter().enumerate() {
            kit.leave(*part, order, travel);
        }
        kit.commands.entity(group.root).insert(Leaving(if seen { 1.0 } else { 0.0 }));
    }

    if let Some(group) = &memory.group {
        kit.fade(group.root, layout.beside(stage.friends));
    }

    // Loads the logos of the games next to this one in advance.
    if app.settle > 0.2 {
        for near in [app.selected.wrapping_sub(1), app.selected + 1, app.selected + 2] {
            if let Some(path) = app.shown.get(near).and_then(|&at| app.logo(&app.games[at])) {
                art.get(&path, LOGO_PIXELS, &worker);
            }
        }
    }

    let Some(group) = &mut memory.group else {
        // While the list is scrolled fast, text would only flicker.
        if app.settled() {
            memory.width = width;
            let logo = game.and_then(|game| app.logo(game)).filter(|path| !art.failed(path));
            let logo = logo.map(|path| measured(path, width, &mut art, &images, &worker));
            memory.group = Some(spawn(&mut kit.commands, screen, &app, &friends, about, logo, travel, width));
        }
        return;
    };
    let Some(game) = game else { return };

    // Details that arrive later appear separately; nothing else moves.
    let details = app.detail(game);
    if let Some(slot) = group.waiting
        && let Some(details) = details
    {
        group.waiting = None;
        if !details.description.is_empty() {
            let text = kit
                .commands
                .spawn((description(&details.description, true, 105, width), Flow::arrive(0, travel * -0.4)))
                .id();
            kit.commands.entity(slot).add_child(text);
            group.parts.push(text);
        }
    }
    let tag_now = tag_of(&app, &friends, game);
    if group.tag != tag_now {
        kit.commands.entity(group.head).despawn_related::<Children>();
        if let Some(words) = &tag_now {
            let new = kit.commands.spawn((big_tag(words), Flow::arrive(0, Vec2::ZERO), ChildOf(group.head))).id();
            group.parts.insert(0, new);
        }
        group.tag = tag_now;
    }
    let logo = app.logo(game).filter(|path| !art.failed(path));
    if let Some(mut picture) = group.logo.filter(|_| logo.is_some()).and_then(|logo| pictures.get_mut(logo).ok()) {
        if picture.path() != logo.as_ref() {
            picture.set(logo);
        }
    } else {
        // A new logo replaces the title once it is loaded.
        let logo = logo.filter(|path| art.get(path, LOGO_PIXELS, &worker).is_some());
        if group.logo.is_some() != logo.is_some() || logo.is_none() && group.title != game.title {
            let logo = logo.map(|path| measured(path, width, &mut art, &images, &worker));
            kit.commands.entity(group.name).despawn();
            (group.name, group.logo) =
                name(&mut kit.commands, &crate::words::name(&game.title), logo, width, Flow::arrive(0, Vec2::ZERO));
            group.title.clone_from(&game.title);
            kit.commands.entity(group.root).insert_children(1, &[group.name]);
            group.parts.push(group.name);
        }
    }
    let new = group.facts.show(&mut kit.commands, stats(&app, game), |_| Flow::arrive(1, travel * -0.4));
    group.parts.extend(new);
}

type Logo = (std::path::PathBuf, Vec2, f32);

/// The space that a logo may take, and its height in there.
fn measured(path: std::path::PathBuf, width: f32, art: &mut Art, images: &Assets<Image>, worker: &Worker) -> Logo {
    let size = art.get(&path, LOGO_PIXELS, worker).and_then(|image| images.get(&image)).map(|image| image.size_f32());
    let room = Vec2::new(LOGO.x.min(width), LOGO.y);
    let height =
        size.filter(|size| size.min_element() > 0.0).map_or(room.y, |size| size.y * (room / size).min_element());
    (path, room, height)
}

/// The logo of a game, or its title without one.
fn name(commands: &mut Commands, title: &str, logo: Option<Logo>, width: f32, flow: Flow) -> (Entity, Option<Entity>) {
    let block = |height: Val| Node { margin: px(26).vertical(), height, align_items: AlignItems::FlexEnd, ..default() };
    match logo {
        Some((path, room, height)) => {
            // Letters in logos have some space around them. This aligns them.
            let node = Node { margin: px(-4).left(), ..default() };
            let part = commands.spawn((block(px(height)), flow, Pickable::IGNORE)).id();
            let shown = picture(Some(path), LOGO_PIXELS, Fit::Within(room), node);
            (part, Some(commands.spawn((shown, GameLogo, Pose::default(), ChildOf(part))).id()))
        }
        None => {
            let words = heading(title, width, &[(84.0, 2), (66.0, 2), (52.0, 3)], 1.04);
            let room = Node { max_width: px(width), ..default() };
            (
                commands
                    .spawn((block(Val::Auto), flow, Pickable::IGNORE))
                    .with_child((words, room, GameLogo, Recedes))
                    .id(),
                None,
            )
        }
    }
}

fn spawn(
    commands: &mut Commands,
    screen: Entity,
    app: &App,
    friends: &Friends,
    about: &str,
    logo: Option<Logo>,
    travel: Vec2,
    width: f32,
) -> Group {
    let game = app.front_game();
    let column = Node {
        position_type: PositionType::Absolute,
        left: px(EDGE),
        bottom: px(BOTTOM + BUTTON + 36.0),
        width: px(width),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        ..default()
    };
    let root = commands.spawn((column, Fade::default(), Pickable::IGNORE, ChildOf(screen))).id();
    let mut parts = vec![];
    // The old text needs a moment to leave.
    let arrive = |order: usize| Flow::arrive(order + 2, -travel);

    let words = game.and_then(|game| tag_of(app, friends, game));
    let head = commands
        .spawn((Node { height: px(41), ..default() }, Recedes, Exit::towards(0, AWAY), Pickable::IGNORE, ChildOf(root)))
        .id();
    if let Some(words) = &words {
        parts.push(commands.spawn((big_tag(words), arrive(0), ChildOf(head))).id());
    }
    let title = game.map_or(about.to_owned(), |game| crate::words::name(&game.title));
    let (name, picture_at) = name(commands, &title, logo, width, arrive(1));
    commands.entity(root).add_child(name);
    parts.push(name);

    let details = game.and_then(|game| app.detail(game));
    let failed = game.is_some_and(|game| matches!(app.details.get(&game.id), Some(Some(Err(_)))));
    let about_it = match game {
        Some(_) => details.map(|details| details.description.as_str()).unwrap_or_default(),
        None if app.loading => "",
        None => "Install a game, or add one from the menu on the left.",
    };
    let mut waiting = None;
    if !about_it.is_empty() {
        let slot =
            commands.spawn((Node::default(), Recedes, Exit::towards(2, AWAY), Pickable::IGNORE, ChildOf(root))).id();
        let part = (description(about_it, game.is_some(), 160, width), arrive(2), ChildOf(slot));
        parts.push(commands.spawn(part).id());
    } else if game.is_some() && details.is_none() && !failed {
        // Reserves two lines, so that nothing moves when they are known.
        let slot = Node { min_height: px(78 + 26), align_items: AlignItems::FlexEnd, ..default() };
        waiting = Some(commands.spawn((slot, Recedes, Exit::towards(2, AWAY), Pickable::IGNORE, ChildOf(root))).id());
    }

    let row = Node { height: px(40), column_gap: px(36), align_items: AlignItems::Center, ..default() };
    let row = commands.spawn((row, Recedes, Exit::towards(3, AWAY), Pickable::IGNORE, ChildOf(root))).id();
    let mut facts = Facts::new(row);
    parts
        .extend(facts.show(commands, game.map(|game| stats(app, game)).unwrap_or_default(), |order| arrive(3 + order)));
    let title = game.map(|game| game.title.clone()).unwrap_or_default();
    Group {
        root,
        parts,
        head,
        name,
        logo: picture_at,
        title,
        about: about.into(),
        appid: game.and_then(|game| game.steam_appid),
        tag: words,
        waiting,
        facts,
    }
}

/// The time played is below in large numbers, so the tag shows something else.
fn tag_of(app: &App, friends: &Friends, game: &Game) -> Option<String> {
    reason(app, friends, game).filter(|words| Some(words) != hours(game).as_ref())
}

fn big_tag(words: &str) -> impl Bundle {
    tag(words, 21.0, theme::WHITE, theme::OUTLINE)
}

/// `theirs` marks a text from a store, which is not translated.
fn description(words: &str, theirs: bool, most: usize, width: f32) -> impl Bundle {
    // `most` letters fit at full width.
    let most = (most as f32 * (width / 700.0).min(1.0)) as usize;
    let words = crate::views::page::shorten(words, most);
    let words = if theirs { crate::words::name(&words) } else { words };
    (
        text(words, 27.0, 500, Color::NONE),
        LineHeight::RelativeToFont(1.45),
        Paint(theme::WHITE),
        Node { width: px(width.min(700.0)), margin: px(26).bottom(), flex_shrink: 0.0, ..default() },
    )
}

/// A number or a word, and its label.
#[derive(Clone, PartialEq, Debug)]
pub struct Stat {
    pub number: Option<(u32, &'static str)>,
    pub word: String,
    pub about: String,
}

/// A row of facts that is updated in place.
pub struct Facts {
    row: Entity,
    shown: Vec<(Stat, Entity)>,
}

impl Facts {
    pub fn new(row: Entity) -> Self {
        Self { row, shown: vec![] }
    }

    /// Removes outdated facts and adds new ones, which it returns. The others stay.
    pub fn show(&mut self, commands: &mut Commands, now: Vec<Stat>, flow: impl Fn(usize) -> Flow) -> Vec<Entity> {
        self.shown.retain(|(stat, part)| {
            let stays = now.contains(stat);
            if !stays {
                commands.entity(*part).despawn();
            }
            stays
        });
        let mut new = vec![];
        for (at, stat) in now.into_iter().enumerate() {
            if self.shown.iter().any(|(shown, _)| *shown == stat) {
                continue;
            }
            let part = commands.spawn((Node::default(), flow(at), Pickable::IGNORE)).id();
            number(commands, part, stat.clone());
            commands.entity(self.row).insert_children(at, &[part]);
            self.shown.insert(at.min(self.shown.len()), (stat, part));
            new.push(part);
        }
        new
    }
}

pub fn stats(app: &App, game: &Game) -> Vec<Stat> {
    let stat = |number: u32, unit, about: &str| Stat {
        number: Some((number, unit)),
        word: String::new(),
        about: about.into(),
    };
    let details = app.detail(game);
    let score = details.and_then(|details| match (details.metacritic, details.steam_positive) {
        (Some(score), _) => Some(stat(score, "", "Metacritic")),
        (None, Some(share)) => Some(stat(share, "%", "on Steam")),
        _ => None,
    });
    let beat = app.beat(game).and_then(|beat| beat.times.as_ref());
    // The source of the time has to be named next to it.
    let beat =
        beat.and_then(|times| Some(stat(times.main?.round() as u32, " h", &format!("main story, {}", times.source))));
    let played = match game.playtime {
        Some(0) | None if game.source != Source::Steam || game.last_played.unwrap_or(0) > 0 => None,
        Some(0) | None => Some(Stat { number: None, word: "Not played".into(), about: "yet".into() }),
        Some(minutes @ 1..60) => Some(stat(minutes, " min", "played")),
        Some(minutes) => Some(stat(minutes / 60, " h", "played")),
    };
    let update = app.update_of(game).map(|update| {
        let about = match (update.bytes, update.begun) {
            (Some(_), false) => "update waiting",
            (Some(_), true) => "left to update",
            (None, false) => "waiting",
            (None, true) => "started",
        };
        let word = update.bytes.map_or("Update".into(), onlauncher_core::library::suggest::size);
        Stat { number: None, word, about: about.into() }
    });
    // The row has room for three, and an update matters more when Play is pressed.
    let beat = beat.filter(|_| update.is_none());
    [played, update, score, beat].into_iter().flatten().collect()
}

fn number(commands: &mut Commands, part: Entity, stat: Stat) {
    commands
        .entity(part)
        .insert(Node { column_gap: px(9), align_items: AlignItems::Baseline, ..default() })
        .with_children(|row| {
            match stat.number {
                Some((to, unit)) => {
                    // The invisible final number reserves the space, so its neighbours do not move while it counts.
                    let last = label(format!("{to}{unit}"), 32.0, 700, Color::NONE);
                    let count = (label("", 32.0, 700, theme::WHITE), Count::new(to, unit));
                    let place = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), ..default() };
                    row.spawn((Node::default(), Pickable::IGNORE)).with_children(|space| {
                        space.spawn(last);
                        space.spawn((count, place));
                    });
                }
                None => _ = row.spawn(label(stat.word, 32.0, 700, theme::WHITE)),
            }
            row.spawn(label(stat.about, 23.0, 500, theme::SOFT));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::library::Update;

    #[test]
    fn an_update_replaces_the_story() {
        let mut app = crate::state::yours_tests::page(onlauncher_core::achievements::Achievements::None, 0);
        let game = app.game().unwrap().clone();
        let said = |app: &App| {
            stats(app, &game).into_iter().map(|stat| format!("{} {}", stat.about, stat.word)).collect::<Vec<_>>()
        };
        let before = said(&app);
        let mut world = World::new();
        let row = world.spawn(Node::default()).id();
        let mut facts = Facts::new(row);
        let mut on_screen = |app: &App| {
            facts.show(&mut world.commands(), stats(app, &game), |_| Flow::arrive(0, Vec2::ZERO));
            world.flush();
            world.get::<Children>(row).map_or(0, |children| children.len())
        };
        let usual = on_screen(&app);
        for (bytes, begun, words) in [
            (Some(1_200_000_000), false, "update waiting 1.2 GB"),
            (Some(400_000_000), true, "left to update 400 MB"),
            (None, false, "waiting Update"),
        ] {
            app.updates.waiting.insert(game.id.clone(), Update { bytes, begun });
            assert!(said(&app).iter().any(|stat| stat == words), "{:?}", said(&app));
            assert_eq!(on_screen(&app), said(&app).len());
        }
        app.updates.waiting.clear();
        assert_eq!(said(&app), before);
        assert_eq!(on_screen(&app), usual, "an update that is done leaves nothing behind");
    }

    #[test]
    fn facts_are_replaced_when_they_change() {
        let word = |word: &str, about: &str| Stat { number: None, word: word.into(), about: about.into() };
        let hours = |hours| Stat { number: Some((hours, " h")), word: String::new(), about: "played".into() };
        let mut world = World::new();
        let row = world.spawn(Node::default()).id();
        let mut facts = Facts::new(row);
        let mut show = |now: &[Stat]| {
            let new = facts.show(&mut world.commands(), now.to_vec(), |_| Flow::arrive(0, Vec2::ZERO)).len();
            world.flush();
            let parts: Vec<Entity> = world.get::<Children>(row).map(|children| children.to_vec()).unwrap_or_default();
            assert_eq!(parts, facts.shown.iter().map(|(_, part)| *part).collect::<Vec<_>>());
            assert_eq!(facts.shown.iter().map(|(stat, _)| stat.clone()).collect::<Vec<_>>(), now);
            (new, parts)
        };
        let (score, friend) = (word("90", "Metacritic"), word("Anna", "is playing"));
        let (new, before) = show(&[word("Not played", "yet"), score.clone()]);
        assert_eq!(new, 2);
        // The number replaces the text, and the score does not move.
        let (new, after) = show(&[hours(1), score.clone(), friend]);
        assert_eq!((new, after[1]), (2, before[1]));
        assert_eq!(show(&[hours(2), score.clone()]).0, 1);
        assert_eq!(show(&[hours(2), score]).0, 0);
        assert_eq!(show(&[]).0, 0);
    }
}
