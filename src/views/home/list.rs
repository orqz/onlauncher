//! The list of games on the home screen.
use super::{Layout, Screen, Target, reason};
use crate::{
    backdrop::{Glass, Stage},
    friends::Friends,
    input::Click,
    motion::{Feel, Spring},
    parts::{Exit, Fade, Flow, Picture, Pose, at, outlined_button},
    state::{Action, App, PICKS, Tab, Zone},
    views::{
        Portal, Slide,
        games::Flight,
        kit::Kit,
        list::{self, CARD, COVER, Card, OUT, PITCH, Travel, scrolled},
        portal::Slot,
    },
};
use bevy::prelude::*;

/// Height of the rows, and including the button below them.
pub const ROWS: f32 = list::height(PICKS);
pub const HEIGHT: f32 = ROWS + 36.0 + BUTTON.y;
const BUTTON: Vec2 = Vec2::new(220.0, 62.0);
/// Beyond the right edge of the screen.
const AWAY: f32 = 960.0;
/// Seconds between one row and the next when they come in.
const STEP: f32 = 0.03;

struct Row {
    id: String,
    title: String,
    tag: Option<String>,
    index: usize,
    card: Card,
    cover: Entity,
    /// The cover with the letter behind it.
    frame: Entity,
    /// Remaining distance to its place after the list was sorted again.
    slip: Spring,
    /// Remaining distance when it comes in, or the distance when it leaves.
    aside: Spring,
    wait: f32,
    leaving: bool,
}

struct Parts {
    root: Entity,
    layers: [Entity; 3],
    plate: Entity,
    button: Entity,
}

#[derive(Default)]
pub struct Memory {
    layout: Option<Layout>,
    parts: Option<Parts>,
    rows: Vec<Row>,
    travel: Travel,
    lit: Spring,
    more: Option<bool>,
    came_in: bool,
}

pub fn update(
    app: Res<App>,
    friends: Res<Friends>,
    layout: Res<Layout>,
    glass: Res<Glass>,
    screens: Query<(Entity, &Screen, &Slide)>,
    (mut flight, mut portal): (ResMut<Flight>, ResMut<Portal>),
    mut stage: ResMut<Stage>,
    mut pictures: Query<&mut Picture>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _, slide)) = screens.iter().find(|(_, s, _)| **s == Screen::Library) else { return };
    if memory.layout != Some(*layout) {
        if let Some(old) = memory.parts.take() {
            kit.commands.entity(old.root).despawn();
        }
        *memory = Memory { came_in: memory.came_in, ..default() };
        memory.layout = Some(*layout);
        memory.parts = Some(spawn(&mut kit.commands, screen, &layout));
        memory.travel = Travel::rest(app.selected, scrolled(app.selected as f32, 0.0, app.shown.len(), PICKS));
    }
    let Some(parts) = &mut memory.parts else { return };
    // Moves aside for the friends panel, which opens on top of it.
    let away = stage.friends;
    kit.put(parts.root, Vec2::new(if kit.still.0 { 0.0 } else { 70.0 * away }, 0.0), Vec2::ONE);
    kit.fade(parts.root, (1.0 - away * 2.0).max(0.0));

    let more = app.has_more();
    if memory.more != Some(more) {
        kit.commands.entity(parts.button).despawn();
        let first = memory.more.is_none() && !memory.came_in;
        let order = if first { PICKS + 6 } else { 0 };
        parts.button = button(&mut kit.commands, parts.root, &layout, more, order, first);
        memory.more = Some(more);
    }
    let focus = (app.zone == Zone::All && !app.menu) as u8 as f32;
    memory.lit.follow(focus, Feel::QUICK, dt);
    kit.light_up(parts.button, memory.lit.at);

    if let Some(way) = memory.travel.select(app.selected) {
        stage.travel = way;
    }
    memory.travel.follow(&kit, if app.zone == Zone::All { 0.0 } else { app.lean.y }, app.shown.len(), PICKS);
    let near = memory.travel.near(app.shown.len(), PICKS);
    for row in &mut memory.rows {
        let place = app.shown.iter().position(|&at| app.games[at].id == row.id);
        match place {
            Some(index) => {
                if index != row.index {
                    row.slip.at += (row.index as f32 - index as f32) * PITCH;
                    row.index = index;
                    kit.commands.entity(row.card.top).insert(Click(Action::Pick(index)));
                }
                row.leaving = false;
            }
            None => row.leaving = true,
        }
    }
    memory.rows.retain(|row| {
        let stays =
            if row.leaving { row.aside.at < AWAY - 40.0 } else { near.contains(&row.index) || row.slip.at.abs() > 1.0 };
        if !stays {
            row.card.despawn(&mut kit.commands);
        }
        stays
    });
    for index in near.clone() {
        let game = &app.games[app.shown[index]];
        let words = reason(&app, &friends, game);
        let old = memory.rows.iter().position(|row| row.id == game.id);
        if old.is_some_and(|at| memory.rows[at].tag == words && memory.rows[at].title == game.title) {
            continue;
        }
        let back = glass.card(list::node(layout.width));
        let card = Card::new(&mut kit.commands, back, parts.layers, parts.plate, layout.width, index);
        list::words(&mut kit.commands, card, layout.width, &game.title, words.as_deref());
        let [cover, frame] = list::cover(&mut kit.commands, card, &game.title);
        let mut new = Row {
            id: game.id.clone(),
            title: game.title.clone(),
            tag: words,
            index,
            card,
            cover,
            frame,
            slip: Spring::rest(0.0),
            aside: Spring::rest(0.0),
            wait: 0.0,
            leaving: false,
        };
        match old {
            // The same row with another text stays in place.
            Some(at) => {
                let old = &memory.rows[at];
                (new.slip, new.aside, new.wait) = (old.slip, old.aside, old.wait);
                old.card.despawn(&mut kit.commands);
                memory.rows[at] = new;
            }
            None => {
                if !memory.came_in && !kit.still.0 {
                    new.aside = Spring::rest(AWAY);
                    new.wait = 0.05 + (index - near.start) as f32 * STEP;
                }
                memory.rows.push(new);
                // Building all rows at once would take longer than a frame during the opening.
                if !memory.came_in {
                    break;
                }
            }
        }
    }
    memory.came_in |= !memory.rows.is_empty() && memory.rows.len() >= near.len();

    flight.spots.clear();
    let corner = Vec2::new(layout.left, layout.top) + slide.place();
    let pushed = |row: f32| portal.push(Screen::Library, IVec2::new(0, row.signum() as i32 * (row != 0.0) as i32));
    kit.put(parts.button, pushed(1.0), Vec2::ONE);
    let mut slot = None;
    let mut plate_aside = AWAY;
    let mut give = 1.0;
    for row in &mut memory.rows {
        row.wait -= dt;
        if row.wait <= 0.0 {
            row.aside.follow(if row.leaving { AWAY } else { 0.0 }, kit.still.feel(Feel::from(12.0)), dt);
            row.slip.follow(0.0, kit.still.feel(Feel::NORMAL), dt);
        }
        let game = (!row.leaving).then(|| app.shown.get(row.index).map(|&at| &app.games[at])).flatten();
        if let Some(game) = game
            && let Ok(mut picture) = pictures.get_mut(row.cover)
        {
            let path = app.tile(game);
            if picture.path() != path.as_ref() {
                picture.set(path);
            }
        }
        let mut place = memory.travel.place(row.index, row.slip.at, layout.unit);
        place.x += row.aside.at;
        // The text of the selected game shrinks together with the plate.
        let mut size = 1.0;
        if row.index == app.selected && !row.leaving {
            plate_aside = row.aside.at;
            give = kit.press(row.card.top);
            size = kit.press(parts.plate);
        }
        let aside = pushed(row.index as f32 - app.selected as f32);
        row.card.put(&mut kit, place + aside, size);
        // The same cover continues in the grid of all games, so it is never drawn twice.
        let cover = Rect::from_corners(corner + place + list::INSET, corner + place + list::INSET + COVER);
        if !row.leaving && row.wait <= 0.0 {
            flight.spots.insert(row.id.clone(), cover);
        }
        if row.index == app.selected && !row.leaving {
            let picture = game.and_then(|game| app.tile(game)).map(|path| (path, 200));
            slot = Some(Slot { place: cover, radius: 16.0, cover: picture });
        }
        kit.fade(row.frame, if flight.carried.contains(&row.id) { 0.0 } else { 1.0 });
        row.card.fade(&mut kit, list::seen(place.y, PICKS));
    }

    if let Some(slot) = slot.filter(|_| app.tab == Tab::Library) {
        portal.starts_at(slot);
    }
    // The glass fades beyond the ends of the list, which move with it.
    stage.list += Vec2::new(portal.push(Screen::Library, IVec2::NEG_Y).y, portal.push(Screen::Library, IVec2::Y).y);

    let (y, shape) = memory.travel.plate(0.0, layout.unit);
    kit.put(parts.plate, Vec2::new(plate_aside - OUT, y), shape * give);
    let card = corner + Vec2::new(plate_aside - OUT, y);
    flight.plate = Rect::from_corners(card, card + Vec2::new(layout.width + OUT, CARD));
    if app.tab == Tab::Library {
        stage.card = Vec3::new((layout.width + OUT) / 2.0, CARD / 2.0, 26.0);
        stage.origin = Vec2::new(layout.left - OUT + (layout.width + OUT) / 2.0, layout.top + y + CARD / 2.0);
    }
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let exit = Exit::towards(2, Vec2::new(layout.screen.x - layout.left + OUT + 40.0, 0.0));
    let root = commands
        .spawn((
            at(layout.left, layout.top, layout.width, HEIGHT),
            exit,
            Fade::default(),
            Pickable::IGNORE,
            ChildOf(screen),
        ))
        .id();
    let (layers, plate) = list::layers(commands, root, layout.width, PICKS);
    commands.entity(plate).insert((Target(Zone::List), Pose::at(AWAY, 0.0)));
    let button = commands.spawn((Node::default(), ChildOf(root))).id();
    Parts { root, layers, plate, button }
}

fn button(commands: &mut Commands, root: Entity, layout: &Layout, more: bool, order: usize, first: bool) -> Entity {
    if !more {
        return commands.spawn((Node::default(), ChildOf(root))).id();
    }
    let node = at(layout.width - BUTTON.x, ROWS + 36.0, BUTTON.x, BUTTON.y);
    let button = outlined_button("All games", node);
    let mut button = commands.spawn((button, Click(Action::AllGames), Target(Zone::All), ChildOf(root)));
    if first {
        button.insert(Flow::arrive(order, Vec2::new(AWAY, 0.0)));
    }
    button.id()
}
