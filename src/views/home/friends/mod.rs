//! Friends: a small panel next to the games that grows into a large one.
//!
//! Everyone keeps their face. When somebody starts a game or the panel opens, the face moves to its new place and the
//! content around it changes: a row, a card with art, a line, or nothing. `places.rs` calculates the positions,
//! `pieces.rs` builds the parts, `person.rs` animates one person, and this file the panel.
mod invite;
mod person;
mod pieces;
mod places;

use super::{EDGE, Layout, Screen, Side, Target};
use crate::{
    backdrop::Stage,
    friends::{Entry, Friends, Group},
    input::Click,
    motion::{Feel, Spring, snap, stretch},
    parts::{Exit, Flow, Line, Picture},
    state::{Action, App, Zone},
    theme,
    views::{Portal, kit::Kit},
};
use bevy::{platform::collections::HashMap, prelude::*};
use person::{Person, Surroundings, dot};
use pieces::Parts;
pub use places::WIDTH;
use places::{Heading, Kind, Plan, Spot};
use std::ops::Range;

/// Top of the open panel, and the space below it.
const TOP: f32 = 158.0;
const BELOW: f32 = 80.0;
/// Seconds between two faces when they appear.
const STEP: f32 = 0.04;
/// How far outside the view people are still built.
const SPARE: f32 = 160.0;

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
    /// Left, top, width, height and corner radius of the white plate.
    plate: [Spring; 5],
    lit: Spring,
    scroll: Spring,
    /// Seconds until the last waiting face appears, so that the next one comes after it.
    late: f32,
    goal: f32,
    words: [Spring; 3],
    trouble: Spring,
    /// The current texts: count, note and problem.
    said: [String; 3],
    clickable: bool,
}

pub fn update(
    app: Res<App>,
    friends: Res<Friends>,
    (layout, portal): (Res<Layout>, Res<Portal>),
    screens: Query<(Entity, &Screen)>,
    mut stage: ResMut<Stage>,
    mut lines: Query<&mut Line>,
    mut texts: Query<&mut Text>,
    mut nodes: Query<&mut Node>,
    mut pictures: Query<&mut Picture>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    if layout.side == Side::Nothing {
        if let Some(parts) = memory.parts.take() {
            kit.commands.entity(parts.panel).despawn();
        }
        *memory = default();
        stage.friends = 0.0;
        return;
    }

    let panel = &app.friends;
    let open = panel.open;
    let connected = layout.side != Side::Invite;
    // Nobody is shown before the list is sorted, which happens at the start of the frame.
    let people = if connected { panel.people.as_slice() } else { &[] };
    let closed_plan = places::closed(people, &friends, layout.side);
    let open_plan = if open { places::open(people, &friends) } else { default() };
    let plan = if open { &open_plan } else { &closed_plan };

    // The panel itself.
    let trouble = open && friends.problem.is_some();
    memory.trouble.follow(trouble as u8 as f32, kit.still.feel(Feel::NORMAL), dt);
    let foot = if trouble { places::TROUBLE } else { 0.0 };
    let most = layout.screen.y - TOP - BELOW;
    let shape = if !connected {
        [invite::SIZE.x, invite::SIZE.y, (layout.screen.y - invite::SIZE.y) / 2.0]
    } else if open {
        let height = plan.height + foot;
        // A panel that is almost full height looks like a mistake.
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
        let parts = pieces::panel(&mut kit.commands, screen, node);
        // Comes in behind the games, which pass through its place.
        let arrive = Flow::arrive(9, Vec2::new(460.0, 0.0));
        kit.commands
            .entity(parts.panel)
            .insert((arrive, Exit::towards(0, Vec2::new(places::WIDTH + EDGE + 40.0, 0.0))));
        kit.commands.entity(parts.plate).insert(Target(Zone::Friends));
        memory.parts = Some(parts);
    }
    let Some(&Parts { panel: frame, body, plate, .. }) = memory.parts.as_ref() else { return };
    let turned = open != memory.was_open;
    memory.was_open = open;
    memory.open.follow(open as u8 as f32, kit.still.feel(Feel::SOFT), dt);
    let opened = memory.open.at.clamp(0.0, 1.0);
    // While the panel grows or shrinks everything in it moves at the same pace.
    let growing = (memory.open.at - open as u8 as f32).abs() > 0.01;
    let pace = kit.still.feel(if growing { Feel::SOFT } else { Feel::NORMAL });
    for (spring, wanted) in memory.shape.iter_mut().zip(shape) {
        spring.follow(wanted, pace, dt);
    }
    let [width, height, top] = memory.shape.map(|spring| spring.at.max(0.0));
    if let Ok(mut node) = nodes.get_mut(frame) {
        let wanted = (px(width), px(height), px(top));
        if (node.width, node.height, node.top) != wanted {
            (node.width, node.height, node.top) = wanted;
        }
    }
    kit.put(frame, portal.push(Screen::Library, IVec2::X), Vec2::ONE);
    if let Ok(mut node) = nodes.get_mut(body) {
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
            true => kit.commands.entity(frame).insert(Click(Action::Friends)),
            false => kit.commands.entity(frame).remove::<Click>(),
        };
    }

    // The invitation to connect.
    if !connected {
        let invite = memory.invite.get_or_insert_with(|| invite::spawn(&mut kit.commands, frame));
        invite::update(invite, &app, &mut kit, &mut lines, &mut pictures);
    } else if let Some(invite) = memory.invite.take() {
        kit.commands.entity(invite.root).entry::<Flow>().and_modify(|mut flow| flow.leave(0, Vec2::ZERO));
    }

    // The scroll position of the open panel. A held direction moves the plate evenly from one to the next.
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
    memory.scroll.follow(memory.goal, if growing { pace } else { kit.still.feel(Feel::from(17.0)) }, dt);
    let scroll = snap(memory.scroll.at, layout.unit);

    // The white plate. It starts at a row of the closed panel and grows with it.
    if turned && open {
        memory.moved = false;
        let start = closed_plan.spots.get(at).copied().flatten().map(|spot| (spot.area, spot.radius)).or(target);
        // One that is still fading out turns around at its current place.
        if let Some((area, radius)) = start.filter(|_| memory.lit.at < 0.05) {
            memory.plate = [area.min.x, area.min.y, area.width(), area.height(), radius].map(Spring::rest);
        }
    }
    memory.moved |= at != memory.was_at || !growing || app.lean != Vec2::ZERO;
    memory.was_at = at;
    if let Some((area, radius)) = target {
        let wanted = [area.min.x, area.min.y, area.width(), area.height(), radius];
        let feel = kit.still.feel(if open && memory.moved { Feel::QUICK } else { Feel::SOFT });
        // A far jump starts close to its target instead of passing everyone.
        memory.plate[1].at = memory.plate[1].at.clamp(wanted[1] - near, wanted[1] + near);
        for (spring, wanted) in memory.plate.iter_mut().zip(wanted) {
            spring.follow(wanted, feel, dt);
        }
    }
    let lit = open && target.is_some();
    memory.lit.follow(lit as u8 as f32, Feel::QUICK, dt);
    let [left, plate_top, wide, tall, round] = memory.plate.map(|spring| spring.at);
    let white = Rect::new(left, plate_top, left + wide, plate_top + tall);
    if let Ok(mut node) = nodes.get_mut(plate) {
        let wanted = (px(wide), px(tall), BorderRadius::all(px(round.min(tall / 2.0).max(0.0))));
        if (node.width, node.height, node.border_radius) != wanted {
            (node.width, node.height, node.border_radius) = wanted;
        }
    }
    kit.fade(plate, memory.lit.at);

    let now = Now {
        friends: &friends,
        people,
        plan,
        at,
        open,
        opened,
        growing,
        pace,
        scroll,
        view: memory.scroll.at.min(memory.goal) - SPARE..memory.scroll.at.max(memory.goal) + view + SPARE,
        white,
        lit: memory.lit.at,
        tapped: kit.press(plate),
    };
    memory.draw_people(&mut kit, &mut texts, &mut pictures, &now);

    // The parts on the plate shrink together with it.
    let mut held = 1.0;
    let places: HashMap<&str, usize> =
        people.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index)).collect();
    memory.people.retain_mut(|person| {
        let index = places.get(person.id.as_str()).copied();
        person.follow(&mut kit, &mut lines, &now, index, &mut held)
    });

    let speed = memory.plate[1].speed() - memory.scroll.speed();
    let stretched = if growing { Vec2::ONE } else { stretch(speed) };
    let y = snap(plate_top, layout.unit) - scroll;
    kit.put(plate, Vec2::new(left, y), stretched * held);
    memory.head(&mut kit, &mut texts, &now);
    memory.say(&mut kit, &mut texts, layout.side, &now);
    memory.breathe(&mut kit, &now, turned);
}

/// The values that everybody in the panel shares during one frame.
struct Now<'a> {
    friends: &'a Friends,
    people: &'a [Entry],
    plan: &'a Plan,
    /// The person in focus.
    at: usize,
    open: bool,
    /// How far the panel is open, and whether that is still changing.
    opened: f32,
    growing: bool,
    pace: Feel,
    scroll: f32,
    /// People within these heights need to exist.
    view: Range<f32>,
    /// The plate, its visibility, and how far it is pressed.
    white: Rect,
    lit: f32,
    tapped: f32,
}

impl Now<'_> {
    fn spot(&self, index: usize) -> Option<Spot> {
        self.plan.spots.get(index).copied().flatten()
    }
}

impl Memory {
    /// Creates and moves everyone near the view, with the content around their faces.
    fn draw_people(
        &mut self,
        kit: &mut Kit,
        texts: &mut Query<&mut Text>,
        pictures: &mut Query<&mut Picture>,
        now: &Now,
    ) {
        let Some(parts) = &self.parts else { return };
        // Drawing letters for the first time takes long, so only a few parts are built in one frame.
        let mut builds = 3;
        self.late = (self.late - kit.dt()).max(0.0);
        for (index, entry) in now.people.iter().enumerate() {
            let (Some(spot), Some(friend)) = (now.spot(index), now.friends.list.get(entry.index)) else { continue };
            let old = self.people.iter().position(|person| person.id == friend.id);
            if old.is_none() && (builds == 0 || !now.view.contains(&spot.face.y)) {
                continue;
            }
            let person = match old {
                Some(old) => &mut self.people[old],
                None => {
                    // New faces wait until the panel has room for them. While scrolling they appear at once.
                    let scrolled = now.open && !now.growing && self.people.len() > 8;
                    let wait = if scrolled {
                        0.0
                    } else {
                        self.late.max(match now.growing {
                            true => 0.16,
                            // The first faces wait for the panel.
                            false if self.people.is_empty() => 0.3,
                            false => 0.1,
                        })
                    };
                    let first = self.people.is_empty();
                    if !scrolled {
                        self.late = wait + STEP;
                    }
                    builds -= 1;
                    self.people.push(Person {
                        id: friend.id.clone(),
                        looks: friend.clone(),
                        face: pieces::face(&mut kit.commands, parts.faces, friend),
                        // A friend who comes online slides in from the edge of the window.
                        place: [spot.face.x + if scrolled || now.growing || first { 0.0 } else { 64.0 }, spot.face.y]
                            .map(Spring::rest),
                        size: Spring::rest(scrolled as u8 as f32),
                        here: Spring::rest((entry.group != Group::Offline) as u8 as f32),
                        dot: dot(friend.status),
                        wait,
                        around: vec![],
                        click: None,
                    });
                    let Some(last) = self.people.last_mut() else { continue };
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
            // New text is built separately and replaces the old one.
            let below = match spot.kind {
                Kind::Row | Kind::Card => {
                    friend.playing.as_ref().map(|playing| playing.title.as_str()).unwrap_or_default()
                }
                Kind::Cell => friend.status.word(),
                Kind::Face => "",
            };
            let fits = person
                .around
                .last()
                .is_some_and(|last| last.spot.kind == spot.kind && last.words == [friend.name.as_str(), below]);
            if !fits
                && builds > 0
                && let Some(built) = pieces::around(&mut kit.commands, parts, friend, &spot)
            {
                builds -= 1;
                // Only the text changed, so it changes in place.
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
    }

    /// Headings move with the people below them.
    fn head(&mut self, kit: &mut Kit, texts: &mut Query<&mut Text>, now: &Now) {
        let Some(parts) = &self.parts else { return };
        for heading in &now.plan.headings {
            if !self.titles.iter().any(|title| title.group == heading.group) {
                let (root, side) = pieces::heading(&mut kit.commands, parts.light, heading);
                let (top, seen) = (Spring::rest(heading.top), Spring::rest(0.0));
                self.titles.push(Title {
                    group: heading.group,
                    root,
                    side,
                    said: heading.count.to_string(),
                    top,
                    seen,
                });
            }
        }
        let focus = now.people.get(now.at).filter(|_| now.open);
        self.titles.retain_mut(|title| {
            let heading: Option<&Heading> = now.plan.headings.iter().find(|heading| heading.group == title.group);
            let seen = heading.is_some() && now.opened > 0.3;
            title.seen.follow(seen as u8 as f32, if seen { Feel::NORMAL } else { Feel::QUICK }, kit.dt());
            if heading.is_none() && title.seen.at < 0.02 {
                kit.commands.entity(title.root).despawn();
                return false;
            }
            if let Some(heading) = heading {
                title.top.follow(heading.top, now.pace, kit.dt());
                // Faces alone don't show who it is, so the heading names the one in focus.
                let named = focus.filter(|entry| entry.group == Group::Offline && title.group == Group::Offline);
                let name = named.and_then(|entry| now.friends.list.get(entry.index)).map(|friend| friend.name.clone());
                kit.paint(title.side, if name.is_some() { theme::WHITE } else { theme::MUTED });
                say(
                    texts,
                    title.side,
                    &mut title.said,
                    name.map(|name| crate::words::name(&name)).unwrap_or_else(|| heading.count.to_string()),
                );
            }
            kit.put(title.root, Vec2::new(0.0, title.top.at - now.scroll), Vec2::ONE);
            kit.fade(title.root, title.seen.at);
            true
        });
    }

    /// The text of the closed panel, and the message when nobody is online.
    fn say(&mut self, kit: &mut Kit, texts: &mut Query<&mut Text>, side: Side, now: &Now) {
        let Some(parts) = &self.parts else { return };
        let here = now.people.iter().take_while(|person| person.group != Group::Offline).count();
        let problem = now.friends.problem.as_deref();
        let count = if here > 0 { format!("{here} online") } else { String::new() };
        let full = side == Side::Full && !now.open && self.open.at < 0.45;
        let alone = here == 0 && !now.friends.loading;
        let shown = [full, full && alone, now.open && now.opened > 0.3 && alone];
        for (spring, shown) in self.words.iter_mut().zip(shown) {
            spring.follow(shown as u8 as f32, if shown { Feel::NORMAL } else { Feel::from(26.0) }, kit.dt());
        }
        let [count_said, note_said, trouble_said] = &mut self.said;
        say(texts, parts.count, count_said, count);
        if alone {
            say(texts, parts.note, note_said, problem.unwrap_or("Nobody is online").into());
        }
        if let Some(problem) = problem {
            say(texts, parts.sentence, trouble_said, problem.into());
        }
        let [title, note, empty] = self.words.map(|spring| spring.at);
        for (part, seen) in [
            (parts.title, title),
            (parts.count, title),
            (parts.note, note),
            (parts.nobody, empty),
            (parts.trouble, self.trouble.at),
        ] {
            kit.fade(part, seen);
        }
    }

    /// Grey circles that pulse one after another while friends load.
    fn breathe(&mut self, kit: &mut Kit, now: &Now, turned: bool) {
        let Some(parts) = &self.parts else { return };
        if self.ghosts.len() != now.plan.ghosts.len() || turned {
            for ghost in self.ghosts.drain(..) {
                kit.commands.entity(ghost).despawn();
            }
            self.ghosts =
                now.plan.ghosts.iter().map(|place| pieces::ghost(&mut kit.commands, parts.faces, *place)).collect();
        }
        for (at, ghost) in self.ghosts.iter().enumerate() {
            let wave = if kit.still.0 { 0.0 } else { (kit.time.elapsed_secs() * 3.4 - at as f32 * 0.7).sin() };
            kit.fade(*ghost, 0.72 + 0.28 * wave);
        }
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
        views::{Slide, testing::stage},
    };
    use std::time::Duration;

    /// The home screen with made-up friends, on a wide screen.
    fn home(friends: Friends) -> bevy::app::App {
        let mut boot = Boot::default();
        boot.skip();
        let mut app = stage(App { config: default(), loading: false, ..default() }, Screen::Library);
        app.insert_resource(friends)
            .insert_resource(boot)
            .insert_resource(UiScale(1.0))
            .init_resource::<Layout>()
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

    /// The rectangles of all visible parts, and the size of the panel.
    fn places(app: &mut bevy::app::App) -> bevy::platform::collections::HashMap<Entity, Vec4> {
        let world = app.world_mut();
        let mut found = world.query_filtered::<(Entity, &crate::parts::Pose, &Node), Without<Slide>>();
        let size = |value: Val| if let Val::Px(size) = value { size } else { 0.0 };
        found
            .iter(world)
            .map(|(part, pose, node)| (part, pose.at.extend(size(node.width)).extend(size(node.height))))
            .collect()
    }

    #[test]
    fn nothing_jumps_while_the_panel_opens_closes_and_turns_around() {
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
                // The plate may start in a new place, since it is invisible while the panel is closed.
                let hidden = app.world().get::<crate::parts::Fade>(*part).is_some_and(|fade| fade.0 < 0.15);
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
