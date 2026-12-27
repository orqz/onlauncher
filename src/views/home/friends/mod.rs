//! Friends: a small panel next to the games that grows into a large one.
//!
//! Everyone keeps their face. When somebody starts a game or the panel opens, the face travels to its new place and
//! what stands around it changes: a row, a card with art, a line, or nothing. `places.rs` says where everyone belongs,
//! `pieces.rs` builds what they are made of, and this file moves it.
mod invite;
mod pieces;
mod places;

use super::{EDGE, Layout, Screen, Side, Target, put};
use crate::{
    backdrop::Stage,
    friends::{Friend, Friends, Group, Status},
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{Exit, Fade, Flow, Line, Paint, Picture, Pose},
    state::{Action, App, Zone},
    theme,
    views::Portal,
};
use bevy::prelude::*;
use pieces::{Around, Face, Parts};
pub use places::WIDTH;
use places::{ART, FACE, Heading, Kind, Spot};

/// Where the open panel starts and how much it leaves free below, from the edges of the screen.
const TOP: f32 = 158.0;
const BELOW: f32 = 80.0;
/// Seconds between one face and the next when they pop in.
const STEP: f32 = 0.04;
/// How far beyond the view people are still built.
const SPARE: f32 = 160.0;

struct Person {
    id: String,
    looks: Friend,
    face: Face,
    place: [Spring; 2],
    size: Spring,
    /// How much the person is here, for the colours of the face.
    here: Spring,
    dot: Color,
    wait: f32,
    around: Vec<Surroundings>,
    click: Option<usize>,
}

/// What stands around a face now, or stood there until a moment ago.
struct Surroundings {
    spot: Spot,
    /// The words it was built with.
    words: [String; 2],
    parts: Around,
    seen: Spring,
    art: Spring,
    /// The face has been close, so there is no more waiting for it.
    met: bool,
    click: Option<usize>,
}

struct Title {
    group: Group,
    root: Entity,
    side: Entity,
    said: String,
    top: Spring,
    seen: Spring,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    invite: Option<invite::Invite>,
    /// Width, height and top of the panel.
    shape: [Spring; 3],
    open: Spring,
    was_open: bool,
    was_at: usize,
    /// The selection moved since the panel opened, so the plate is no longer part of the opening.
    moved: bool,
    people: Vec<Person>,
    titles: Vec<Title>,
    ghosts: Vec<Entity>,
    /// Left, top, width, height and corners of the white plate.
    plate: [Spring; 5],
    lit: Spring,
    scroll: Spring,
    /// Seconds until the last face that is on its way pops in, so that the next one comes after it.
    late: f32,
    goal: f32,
    words: [Spring; 3],
    trouble: Spring,
    /// What the texts say now: count, note and trouble.
    said: [String; 3],
    clickable: bool,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    friends: Res<Friends>,
    still: Res<Still>,
    (layout, portal): (Res<Layout>, Res<Portal>),
    screens: Query<(Entity, &Screen)>,
    mut stage: ResMut<Stage>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut paints: Query<&mut Paint>,
    mut lines: Query<&mut Line>,
    mut texts: Query<&mut Text>,
    mut nodes: Query<&mut Node>,
    mut pictures: Query<&mut Picture>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let still = *still;
    let memory = &mut *memory;
    if layout.side == Side::Nothing {
        if let Some(parts) = memory.parts.take() {
            commands.entity(parts.panel).despawn();
        }
        *memory = default();
        stage.friends = 0.0;
        return;
    }

    let panel = &app.friends;
    let open = panel.open;
    let connected = layout.side != Side::Invite;
    // Nobody is shown before they are sorted, which happens at the start of the frame.
    let people = if connected { panel.people.as_slice() } else { &[] };
    let closed_plan = places::closed(people, &friends, layout.side);
    let open_plan = if open { places::open(people, &friends) } else { default() };
    let plan = if open { &open_plan } else { &closed_plan };

    // The panel itself.
    let trouble = open && friends.problem.is_some();
    memory.trouble.follow(trouble as u8 as f32, still.feel(Feel::NORMAL), dt);
    let foot = if trouble { places::TROUBLE } else { 0.0 };
    let most = layout.screen.y - TOP - BELOW;
    let shape = if !connected {
        [invite::SIZE.x, invite::SIZE.y, (layout.screen.y - invite::SIZE.y) / 2.0]
    } else if open {
        let height = plan.height + foot;
        // Almost full looks like a mistake.
        let height = if height > most - 40.0 { most } else { height };
        [places::WIDTH, height, TOP + (most - height) / 2.0]
    } else {
        [layout.side.width(), plan.height, (layout.screen.y - plan.height) / 2.0]
    };
    if memory.parts.is_none() {
        let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Library) else { return };
        memory.shape = shape.map(Spring::rest);
        let node = Node {
            position_type: PositionType::Absolute,
            right: px(EDGE),
            width: px(shape[0]),
            height: px(shape[1]),
            top: px(shape[2]),
            border_radius: BorderRadius::all(px(40)),
            overflow: Overflow::clip(),
            ..default()
        };
        let parts = pieces::panel(&mut commands, screen, node);
        // Comes in behind the games, which pass through its place.
        let arrive = Flow::arrive(9, Vec2::new(460.0, 0.0));
        commands.entity(parts.panel).insert((arrive, Exit::towards(0, Vec2::new(places::WIDTH + EDGE + 40.0, 0.0))));
        commands.entity(parts.plate).insert(Target(Zone::Friends));
        memory.parts = Some(parts);
    }
    let Some(parts) = &memory.parts else { return };
    let turned = open != memory.was_open;
    memory.was_open = open;
    memory.open.follow(open as u8 as f32, still.feel(Feel::SOFT), dt);
    let opened = memory.open.at.clamp(0.0, 1.0);
    // While the panel grows or shrinks everything in it goes along at the same pace.
    let growing = (memory.open.at - open as u8 as f32).abs() > 0.01;
    let pace = still.feel(if growing { Feel::SOFT } else { Feel::NORMAL });
    for (spring, wanted) in memory.shape.iter_mut().zip(shape) {
        spring.follow(wanted, pace, dt);
    }
    let [width, height, top] = memory.shape.map(|spring| spring.at.max(0.0));
    if let Ok(mut node) = nodes.get_mut(parts.panel) {
        let wanted = (px(width), px(height), px(top));
        if (node.width, node.height, node.top) != wanted {
            (node.width, node.height, node.top) = wanted;
        }
    }
    put(&mut commands, &mut poses, parts.panel, portal.push(Screen::Library, IVec2::X), Vec2::ONE);
    if let Ok(mut node) = nodes.get_mut(parts.body) {
        let wanted = px(places::TROUBLE * memory.trouble.at);
        if node.bottom != wanted {
            node.bottom = wanted;
        }
    }
    let there = stage.friends;
    if there != opened {
        stage.friends = opened;
    }
    let clickable = connected && !open;
    if clickable != memory.clickable {
        memory.clickable = clickable;
        match clickable {
            true => commands.entity(parts.panel).insert(Click(Action::Friends)),
            false => commands.entity(parts.panel).remove::<Click>(),
        };
    }

    // The invitation to connect.
    if !connected {
        let panel = parts.panel;
        let invite = memory.invite.get_or_insert_with(|| invite::spawn(&mut commands, panel));
        invite::update(invite, &app, still, dt, &mut poses, &mut lines, &mut pictures);
    } else if let Some(invite) = memory.invite.take() {
        commands.entity(invite.root).entry::<Flow>().and_modify(|mut flow| flow.leave(0, Vec2::ZERO));
    }

    // How far the open panel is scrolled. A held direction moves the plate evenly from one to the next.
    let view = shape[1] - foot;
    let at = panel.at;
    let area = |at: usize| plan.spots.get(at).copied().flatten().map(|spot| (spot.area, spot.radius));
    let mut target = area(at);
    if open && let Some((from, radius)) = target {
        let way = [(app.lean.y, Action::Down, Action::Up), (app.lean.x, Action::Right, Action::Left)];
        let (lean, on, back) = if app.lean.y != 0.0 { way[0] } else { way[1] };
        let next = panel.next(at, if lean > 0.0 { on } else { back }).and_then(area);
        if let Some((to, other)) = next.filter(|_| lean != 0.0) {
            let part = lean.abs();
            let mix = |a: Vec2, b: Vec2| a.lerp(b, part);
            target = Some((Rect { min: mix(from.min, to.min), max: mix(from.max, to.max) }, radius.lerp(other, part)));
        }
    }
    memory.goal = match target {
        Some((area, _)) if open => places::scrolled(area, memory.goal, view, plan.height),
        _ => 0.0,
    };
    let near = view.max(200.0);
    if !growing {
        memory.scroll.at = memory.scroll.at.clamp(memory.goal - near, memory.goal + near);
    }
    memory.scroll.follow(memory.goal, if growing { pace } else { still.feel(Feel::from(17.0)) }, dt);
    let scroll = snap(memory.scroll.at, layout.unit);

    // The white plate. It starts as the row in the closed panel and grows with it.
    if turned && open {
        memory.moved = false;
        let start = closed_plan.spots.get(at).copied().flatten().map(|spot| (spot.area, spot.radius)).or(target);
        // One that is still fading out turns around from where it is.
        if let Some((area, radius)) = start.filter(|_| memory.lit.at < 0.05) {
            memory.plate = [area.min.x, area.min.y, area.width(), area.height(), radius].map(Spring::rest);
        }
    }
    memory.moved |= at != memory.was_at || !growing || app.lean != Vec2::ZERO;
    memory.was_at = at;
    if let Some((area, radius)) = target {
        let wanted = [area.min.x, area.min.y, area.width(), area.height(), radius];
        let feel = still.feel(if open && memory.moved { Feel::QUICK } else { Feel::SOFT });
        // A far jump starts close by instead of racing past everyone.
        memory.plate[1].at = memory.plate[1].at.clamp(wanted[1] - near, wanted[1] + near);
        for (spring, wanted) in memory.plate.iter_mut().zip(wanted) {
            spring.follow(wanted, feel, dt);
        }
    }
    let lit = open && target.is_some();
    memory.lit.follow(lit as u8 as f32, Feel::QUICK, dt);
    let [left, plate_top, wide, tall, round] = memory.plate.map(|spring| spring.at);
    let white = Rect::new(left, plate_top, left + wide, plate_top + tall);
    if let Ok(mut node) = nodes.get_mut(parts.plate) {
        let wanted = (px(wide), px(tall), BorderRadius::all(px(round.min(tall / 2.0).max(0.0))));
        if (node.width, node.height, node.border_radius) != wanted {
            (node.width, node.height, node.border_radius) = wanted;
        }
    }
    show(&mut commands, &mut fades, parts.plate, memory.lit.at);

    // Everyone who belongs somewhere near the view.
    let visible = |top: f32| {
        top > memory.scroll.at.min(memory.goal) - SPARE && top < memory.scroll.at.max(memory.goal) + view + SPARE
    };
    // Drawing letters for the first time takes long, so only a few parts are built in one frame.
    let mut builds = 3;
    memory.late = (memory.late - dt).max(0.0);
    for (index, entry) in people.iter().enumerate() {
        let (Some(spot), Some(friend)) = (plan.spots.get(index).copied().flatten(), friends.list.get(entry.index))
        else {
            continue;
        };
        let old = memory.people.iter().position(|person| person.id == friend.id);
        if old.is_none() && (builds == 0 || !visible(spot.face.y)) {
            continue;
        }
        let person = match old {
            Some(old) => &mut memory.people[old],
            None => {
                // New faces wait until the panel has room for them. Those met while scrolling are simply there.
                let scrolled = open && !growing && memory.people.len() > 8;
                let wait = if scrolled {
                    0.0
                } else {
                    memory.late.max(match growing {
                        true => 0.16,
                        // The first faces wait for the panel.
                        false if memory.people.is_empty() => 0.3,
                        false => 0.1,
                    })
                };
                let first = memory.people.is_empty();
                if !scrolled {
                    memory.late = wait + STEP;
                }
                builds -= 1;
                memory.people.push(Person {
                    id: friend.id.clone(),
                    looks: friend.clone(),
                    face: pieces::face(&mut commands, parts.faces, friend),
                    // Who comes online slides in from the edge of the window.
                    place: [spot.face.x + if scrolled || growing || first { 0.0 } else { 64.0 }, spot.face.y]
                        .map(Spring::rest),
                    size: Spring::rest(scrolled as u8 as f32),
                    here: Spring::rest((entry.group != Group::Offline) as u8 as f32),
                    dot: dot(friend.status),
                    wait,
                    around: vec![],
                    click: None,
                });
                let Some(last) = memory.people.last_mut() else { continue };
                last
            }
        };
        if person.looks != *friend {
            if person.looks.name != friend.name
                && let Ok(mut letter) = texts.get_mut(person.face.letter)
            {
                letter.0 = friend.name.chars().take(1).flat_map(char::to_uppercase).collect();
            }
            if let Ok(mut picture) = pictures.get_mut(person.face.picture) {
                picture.set(friend.avatar.clone());
            }
            person.looks = friend.clone();
        }
        // Other words get built anew and take the place of the old ones.
        let below = match spot.kind {
            Kind::Row | Kind::Card => friend.playing.as_ref().map(|playing| playing.title.as_str()).unwrap_or_default(),
            Kind::Cell => friend.status.word(),
            Kind::Face => "",
        };
        let fits = person
            .around
            .last()
            .is_some_and(|last| last.spot.kind == spot.kind && last.words == [friend.name.as_str(), below]);
        if !fits
            && builds > 0
            && let Some(built) = pieces::around(&mut commands, parts, friend, &spot)
        {
            builds -= 1;
            // Only the words changed, so they change where they are.
            let same = person.around.last().is_some_and(|last| last.spot.kind == spot.kind && last.met);
            person.around.push(Surroundings {
                spot,
                words: [friend.name.clone(), below.into()],
                parts: built,
                seen: Spring::rest(0.0),
                art: Spring::rest(0.0),
                met: same,
                click: None,
            });
        }
        if let Some(last) = person.around.last_mut().filter(|last| last.spot.kind == spot.kind) {
            last.spot = spot;
            if let Some(art) = last.parts.art
                && let Some(playing) = &friend.playing
                && let Ok(mut picture) = pictures.get_mut(art)
            {
                let wide = playing.hero.as_ref().or(playing.cover.as_ref());
                if picture.path() != wide {
                    picture.set(wide.cloned());
                }
            }
        }
    }

    // Moves them. What the plate gives way by, those on it give way by too.
    let tapped = poses.get(parts.plate).map_or(1.0, |pose| pose.press);
    let mut held = 1.0;
    let places: bevy::platform::collections::HashMap<&str, usize> =
        people.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index)).collect();
    memory.people.retain_mut(|person| {
        let index = places.get(person.id.as_str()).copied();
        let spot = index.and_then(|index| plan.spots.get(index).copied().flatten());
        let leaving = spot.is_none();
        person.wait -= dt;
        if person.wait <= 0.0 || leaving {
            let feel = if leaving { Feel::QUICK } else { Feel::POP };
            person.size.follow(!leaving as u8 as f32, still.feel(feel), dt);
        }
        if let Some(spot) = spot.filter(|_| person.wait <= 0.0 || person.size.at > 0.0) {
            person.place[0].follow(spot.face.x, pace, dt);
            person.place[1].follow(spot.face.y, pace, dt);
        }
        let place = Vec2::new(person.place[0].at, person.place[1].at);
        let gone = leaving && person.size.at < 0.02
            || !leaving && !visible(place.y) && spot.is_some_and(|spot| !visible(spot.face.y));
        if gone {
            commands.entity(person.face.root).despawn();
            for around in person.around.drain(..) {
                remove(&mut commands, &around.parts);
            }
            return false;
        }

        let click = index.filter(|_| open);
        let selected = open && index == Some(at);
        let size = person.size.at.max(0.0);
        // How much of the person the plate covers.
        let own = spot.map(|spot| spot.area).unwrap_or_default();
        let covered = own.intersect(white);
        let covered = memory.lit.at * covered.width().max(0.0) * covered.height().max(0.0)
            / (own.width() * own.height()).max(1.0);

        let count = person.around.len();
        let mut press = 1.0;
        let mut index_in = 0;
        person.around.retain_mut(|around| {
            index_in += 1;
            let current = index_in == count && spot.is_some_and(|spot| spot.kind == around.spot.kind);
            let from = place - around.spot.face;
            around.met |= current && person.wait <= 0.0 && from.length() < 70.0;
            let shown = current && around.met;
            around.seen.follow(shown as u8 as f32, if shown { Feel::from(13.0) } else { Feel::from(26.0) }, dt);
            if !current && around.seen.at < 0.02 {
                remove(&mut commands, &around.parts);
                return false;
            }
            if around.seen.at > 0.04 {
                around.art.follow(current as u8 as f32, still.feel(Feel::from(9.0)), dt);
            }
            if around.spot.kind != Kind::Row {
                let click = click.filter(|_| current);
                if around.click != click {
                    around.click = click;
                    match click {
                        Some(index) => commands
                            .entity(around.parts.top)
                            .insert((Click(Action::Friend(index)), Pickable::default())),
                        None => commands.entity(around.parts.top).insert(Pickable::IGNORE).remove::<Click>(),
                    };
                }
            }
            let own_press = poses.get(around.parts.top).map_or(1.0, |pose| pose.press);
            // Cards are as wide as the panel, so they only go up and down.
            let aside = if around.spot.kind == Kind::Card { 0.0 } else { from.x };
            let spot_at = around.spot.area.min + Vec2::new(aside, from.y) - Vec2::Y * scroll;
            let on_plate = if selected && current { tapped } else { 1.0 };
            if current {
                press = own_press * on_plate;
                held = if selected { own_press } else { held };
            }
            for part in [around.parts.back, around.parts.light].into_iter().flatten() {
                put(&mut commands, &mut poses, part, spot_at, Vec2::splat(own_press * on_plate));
            }
            put(&mut commands, &mut poses, around.parts.top, spot_at, Vec2::splat(on_plate));
            for part in [around.parts.back, around.parts.light, Some(around.parts.top)].into_iter().flatten() {
                show(&mut commands, &mut fades, part, around.seen.at);
            }
            if let Some(art) = around.parts.art {
                put(&mut commands, &mut poses, art, Vec2::new(-ART.x * (1.0 - around.art.at), 0.0), Vec2::ONE);
            }
            true
        });

        // The face gives way together with what is around it, towards the same middle.
        let own_face = spot.is_some_and(|spot| spot.kind == Kind::Face);
        if own_face {
            press = if selected { tapped } else { 1.0 };
            held = if selected { poses.get(person.face.root).map_or(1.0, |pose| pose.press) } else { held };
        }
        let click = click.filter(|_| own_face);
        if person.click != click {
            person.click = click;
            match click {
                Some(index) => {
                    commands.entity(person.face.root).insert((Click(Action::Friend(index)), Pickable::default()))
                }
                None => commands.entity(person.face.root).insert(Pickable::IGNORE).remove::<Click>(),
            };
        }
        let half = Vec2::splat(FACE / 2.0);
        let middle = own.center();
        let settled = middle + (place + half - middle) * press - half;
        put(&mut commands, &mut poses, person.face.root, settled - Vec2::Y * scroll, Vec2::splat(size * press));

        // Colours: grey and faint while offline.
        let status = person.looks.status;
        let is_here = status != Status::Offline;
        person.here.follow(is_here as u8 as f32, Feel::NORMAL, dt);
        let here = person.here.at.clamp(0.0, 1.0);
        tone(&mut paints, person.face.root, pieces::AWAY_FACE.mix(&theme::face(&person.looks.name), here));
        tone(&mut paints, person.face.letter, theme::FAINT.mix(&theme::WHITE, here));
        show(&mut commands, &mut fades, person.face.shade, 0.45 + 0.55 * here);
        if is_here {
            let part = 1.0 - (-14.0 * dt).exp();
            let goal = dot(status);
            let near = (person.dot.to_srgba().to_vec4() - goal.to_srgba().to_vec4()).length() < 0.004;
            // Mixing alone never quite gets there, and would keep the screen busy.
            person.dot = if near { goal } else { person.dot.mix(&goal, part) };
        }
        tone(&mut paints, person.face.dot, person.dot);
        put(&mut commands, &mut poses, person.face.dot, Vec2::ZERO, Vec2::splat(here));
        if let Ok(mut line) = lines.get_mut(person.face.dot) {
            line.set_if_neq(Line(theme::DARK.mix(&theme::WHITE, covered.clamp(0.0, 1.0))));
        }
        true
    });

    let speed = memory.plate[1].speed() - memory.scroll.speed();
    let stretched = if growing { Vec2::ONE } else { stretch(speed) };
    let y = snap(plate_top, layout.unit) - scroll;
    put(&mut commands, &mut poses, parts.plate, Vec2::new(left, y), stretched * held);

    // Headings travel with the people below them.
    for heading in &plan.headings {
        if !memory.titles.iter().any(|title| title.group == heading.group) {
            let (root, side) = pieces::heading(&mut commands, parts.light, heading);
            let (top, seen) = (Spring::rest(heading.top), Spring::rest(0.0));
            memory.titles.push(Title { group: heading.group, root, side, said: heading.count.to_string(), top, seen });
        }
    }
    let focus = people.get(at).filter(|_| open);
    memory.titles.retain_mut(|title| {
        let heading: Option<&Heading> = plan.headings.iter().find(|heading| heading.group == title.group);
        let seen = heading.is_some() && opened > 0.3;
        title.seen.follow(seen as u8 as f32, if seen { Feel::NORMAL } else { Feel::QUICK }, dt);
        if heading.is_none() && title.seen.at < 0.02 {
            commands.entity(title.root).despawn();
            return false;
        }
        if let Some(heading) = heading {
            title.top.follow(heading.top, pace, dt);
            // Faces alone don't say who it is, so the heading does.
            let named = focus.filter(|entry| entry.group == Group::Offline && title.group == Group::Offline);
            let name = named.and_then(|entry| friends.list.get(entry.index)).map(|friend| friend.name.clone());
            tone(&mut paints, title.side, if name.is_some() { theme::WHITE } else { theme::MUTED });
            say(
                &mut texts,
                title.side,
                &mut title.said,
                name.map(|name| crate::words::name(&name)).unwrap_or_else(|| heading.count.to_string()),
            );
        }
        put(&mut commands, &mut poses, title.root, Vec2::new(0.0, title.top.at - scroll), Vec2::ONE);
        show(&mut commands, &mut fades, title.root, title.seen.at);
        true
    });

    // The words of the closed panel, and those for when nobody is here.
    let here = people.iter().take_while(|person| person.group != Group::Offline).count();
    let problem = friends.problem.as_deref();
    let count = if here > 0 { format!("{here} online") } else { String::new() };
    let full = layout.side == Side::Full && !open && memory.open.at < 0.45;
    let alone = here == 0 && !friends.loading;
    let shown = [full, full && alone, open && opened > 0.3 && alone];
    for (spring, shown) in memory.words.iter_mut().zip(shown) {
        spring.follow(shown as u8 as f32, if shown { Feel::NORMAL } else { Feel::from(26.0) }, dt);
    }
    let [count_said, note_said, trouble_said] = &mut memory.said;
    say(&mut texts, parts.count, count_said, count);
    if alone {
        say(&mut texts, parts.note, note_said, problem.unwrap_or("Nobody is online").into());
    }
    if let Some(problem) = problem {
        say(&mut texts, parts.sentence, trouble_said, problem.into());
    }
    let [title, note, empty] = memory.words.map(|spring| spring.at);
    for (part, seen) in [
        (parts.title, title),
        (parts.count, title),
        (parts.note, note),
        (parts.nobody, empty),
        (parts.trouble, memory.trouble.at),
    ] {
        show(&mut commands, &mut fades, part, seen);
    }

    // Grey circles that breathe one after another while friends load.
    if memory.ghosts.len() != plan.ghosts.len() || turned {
        for ghost in memory.ghosts.drain(..) {
            commands.entity(ghost).despawn();
        }
        memory.ghosts = plan.ghosts.iter().map(|place| pieces::ghost(&mut commands, parts.faces, *place)).collect();
    }
    for (at, ghost) in memory.ghosts.iter().enumerate() {
        let wave = if still.0 { 0.0 } else { (time.elapsed_secs() * 3.4 - at as f32 * 0.7).sin() };
        show(&mut commands, &mut fades, *ghost, 0.72 + 0.28 * wave);
    }
}

fn dot(status: Status) -> Color {
    match status {
        Status::Online | Status::Offline => theme::ONLINE,
        Status::Away => theme::AWAY,
        Status::Busy => theme::BUSY,
    }
}

fn remove(commands: &mut Commands, around: &Around) {
    for part in [around.back, around.light, Some(around.top)].into_iter().flatten() {
        commands.entity(part).despawn();
    }
}

/// Fades a part, also one that was spawned in this frame and can't be found yet.
fn show(commands: &mut Commands, fades: &mut Query<&mut Fade>, part: Entity, seen: f32) {
    let seen = Fade(seen.clamp(0.0, 1.0));
    match fades.get_mut(part) {
        Ok(mut fade) => _ = fade.set_if_neq(seen),
        Err(_) => _ = commands.entity(part).insert(seen),
    }
}

fn tone(paints: &mut Query<&mut Paint>, part: Entity, color: Color) {
    if let Ok(mut paint) = paints.get_mut(part) {
        paint.set_if_neq(Paint(color));
    }
}

fn say(texts: &mut Query<&mut Text>, part: Entity, said: &mut String, words: String) {
    if *said != words
        && let Ok(mut text) = texts.get_mut(part)
    {
        text.0 = crate::words::say(&words);
        *said = words;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backdrop::Boot,
        friends::tests::people,
        views::{Slide, parts::tests::stage},
    };
    use std::time::Duration;

    /// The home screen with invented friends, on a screen as wide as the first target.
    fn home(friends: Friends) -> bevy::app::App {
        let mut boot = Boot::default();
        boot.skip();
        let mut app = stage(App { config: default(), loading: false, ..default() }, Screen::Library);
        app.insert_resource(friends)
            .insert_resource(boot)
            .insert_resource(UiScale(1.0))
            .init_resource::<Layout>()
            .init_resource::<Still>()
            .init_resource::<Stage>()
            .init_resource::<Portal>()
            .add_systems(Update, (super::super::measure, update).chain());
        let world = app.world_mut();
        for mut window in world.query::<&mut Window>().iter_mut(world) {
            window.resolution.set(2580.0, 1080.0);
        }
        app
    }

    fn step(app: &mut bevy::app::App, frames: usize) {
        for _ in 0..frames {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f64(1.0 / 180.0));
            app.update();
        }
    }

    fn act(app: &mut bevy::app::App, action: Action) {
        app.world_mut().resource_scope(|world, worker: Mut<crate::worker::Worker>| {
            world.resource_mut::<App>().act(action, &worker);
        });
    }

    /// Where everything with a place is, and the size of the panel.
    fn places(app: &mut bevy::app::App) -> bevy::platform::collections::HashMap<Entity, Vec4> {
        let world = app.world_mut();
        let mut found = world.query_filtered::<(Entity, &Pose, &Node), Without<Slide>>();
        let size = |value: Val| if let Val::Px(size) = value { size } else { 0.0 };
        found
            .iter(world)
            .map(|(part, pose, node)| (part, pose.at.extend(size(node.width)).extend(size(node.height))))
            .collect()
    }

    #[test]
    fn nothing_jumps_while_the_panel_opens_closes_and_changes_its_mind() {
        let mut app = home(people(3, 4, 14));
        step(&mut app, 200);
        let mut last = places(&mut app);
        for frame in 0..700 {
            match frame {
                0 | 60 => act(&mut app, Action::Friends),
                30 | 200 => act(&mut app, Action::Back),
                90 => act(&mut app, Action::Down),
                // Somebody starts a game in the open panel.
                400 => act(&mut app, Action::Friends),
                520 => app.world_mut().resource_mut::<Friends>().list[4].playing = Some(default()),
                _ => {}
            }
            step(&mut app, 1);
            let now = places(&mut app);
            for (part, place) in &now {
                let Some(before) = last.get(part) else { continue };
                // The plate may start in a new place, since nobody sees it while the panel is closed.
                let hidden = app.world().get::<Fade>(*part).is_some_and(|fade| fade.0 < 0.15);
                let moved = (*place - *before).abs().max_element();
                assert!(hidden || moved < 24.0, "frame {frame}: {before} to {place}");
            }
            last = now;
        }
        let state = app.world().resource::<App>();
        assert!(state.friends.open && state.friends.people[3].id == "steam:4");
    }

    #[test]
    fn only_people_near_the_view_are_built_and_nothing_is_left_behind() {
        let mut app = home(people(2, 3, 400));
        step(&mut app, 200);
        let closed = places(&mut app).len();
        act(&mut app, Action::Friends);
        step(&mut app, 300);
        let open = places(&mut app).len();
        assert!(open < 420, "{open} parts");
        for _ in 0..12 {
            act(&mut app, Action::PageStep(1));
            step(&mut app, 40);
        }
        step(&mut app, 200);
        assert!(places(&mut app).len() < 420);
        act(&mut app, Action::Back);
        step(&mut app, 400);
        assert_eq!(places(&mut app).len(), closed);
    }
}
