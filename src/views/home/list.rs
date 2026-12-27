//! The list of games, and the white plate that travels through it.
//!
//! A row is in three layers, from back to front: the glass, the light words, and the cover with the dark words. The
//! plate lies between the last two, so it hides the light words and shows the dark ones, exactly as far as it reaches.
use super::{Layout, Screen, Target, put, reason};
use crate::words::name;
use crate::{
    backdrop::{Glass, Stage},
    friends::Friends,
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{
        Covered, Exit, Fade, Fit, Flow, Paint, Picture, Pose, Press, at, filling, label, light_up, outlined_button,
        picture, plate, tag,
    },
    state::{Action, App, PICKS, Tab, Zone},
    theme,
    views::{Portal, Slide, games::Flight, parts::Cut, portal::Slot},
};
use bevy::prelude::*;
use onlauncher_core::Game;

const CARD: f32 = 116.0;
pub const GAP: f32 = 14.0;
const PITCH: f32 = CARD + GAP;
/// How far the selected game stands out to the left.
pub const OUT: f32 = 36.0;
/// Height of the rows, and with the button below them.
pub const ROWS: f32 = PICKS as f32 * PITCH - GAP;
pub const HEIGHT: f32 = ROWS + 36.0 + BUTTON.y;
const BUTTON: Vec2 = Vec2::new(220.0, 62.0);
/// Beyond the right edge of the screen, with room to spare.
const AWAY: f32 = 960.0;
const COVER: Vec2 = Vec2::new(76.0, 92.0);
/// Seconds between one row and the next when they come in.
const STEP: f32 = 0.03;

struct Row {
    id: String,
    title: String,
    tag: Option<String>,
    index: usize,
    glass: Entity,
    light: Entity,
    top: Entity,
    cover: Entity,
    /// The cover with the letter behind it.
    frame: Entity,
    /// Way left to its place after the list was rearranged.
    slip: Spring,
    /// Way left to come in, or gone to leave.
    aside: Spring,
    wait: f32,
    leaving: bool,
}

struct Parts {
    root: Entity,
    glass: Entity,
    light: Entity,
    plate: Entity,
    top: Entity,
    button: Entity,
}

#[derive(Default)]
pub struct Memory {
    layout: Option<Layout>,
    parts: Option<Parts>,
    rows: Vec<Row>,
    /// Where the plate is and how far the list has scrolled, counted in rows.
    plate: Spring,
    scroll: Spring,
    /// The row the list has scrolled to.
    goal: f32,
    selected: usize,
    lit: Spring,
    more: Option<bool>,
    came_in: bool,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    friends: Res<Friends>,
    still: Res<Still>,
    layout: Res<Layout>,
    glass: Res<Glass>,
    screens: Query<(Entity, &Screen, &Slide)>,
    (mut flight, mut portal): (ResMut<Flight>, ResMut<Portal>),
    mut stage: ResMut<Stage>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
    mut paints: Query<&mut Paint>,
    mut pictures: Query<&mut Picture>,
    children: Query<&Children>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some((screen, _, slide)) = screens.iter().find(|(_, s, _)| **s == Screen::Library) else { return };
    if memory.layout != Some(*layout) {
        if let Some(old) = memory.parts.take() {
            commands.entity(old.root).despawn();
        }
        *memory = Memory { came_in: memory.came_in, ..default() };
        memory.layout = Some(*layout);
        memory.parts = Some(spawn(&mut commands, screen, &layout));
        memory.plate = Spring::rest(app.selected as f32);
        memory.selected = app.selected;
        memory.goal = scrolled(app.selected as f32, 0.0, app.shown.len());
        memory.scroll = Spring::rest(memory.goal);
    }
    let Some(parts) = &mut memory.parts else { return };
    // Makes way for the friends panel, which opens on top of it.
    let away = stage.friends;
    put(&mut commands, &mut poses, parts.root, Vec2::new(if still.0 { 0.0 } else { 70.0 * away }, 0.0), Vec2::ONE);
    if let Ok(mut fade) = fades.get_mut(parts.root) {
        fade.set_if_neq(Fade((1.0 - away * 2.0).max(0.0)));
    }

    // The button below the list.
    let more = app.has_more();
    if memory.more != Some(more) {
        commands.entity(parts.button).despawn();
        let first = memory.more.is_none() && !memory.came_in;
        let order = if first { PICKS + 6 } else { 0 };
        parts.button = button(&mut commands, parts.root, &layout, more, order, first);
        memory.more = Some(more);
    }
    let focus = (app.zone == Zone::All && !app.menu) as u8 as f32;
    memory.lit.follow(focus, Feel::QUICK, dt);
    light_up(parts.button, memory.lit.at, &mut paints, &children);

    // Where the plate and the list are going. A far jump starts close by instead of racing past every game.
    let last = app.shown.len().saturating_sub(1) as f32;
    if app.selected != memory.selected {
        stage.travel = Vec2::new(0.0, if app.selected > memory.selected { 1.0 } else { -1.0 });
        memory.selected = app.selected;
    }
    let lean = if app.zone == Zone::All { 0.0 } else { app.lean.y };
    let target = (app.selected as f32 + lean).clamp(0.0, last);
    let near = PICKS as f32 + 2.0;
    memory.plate.at = memory.plate.at.clamp(target - near, target + near);
    memory.plate.follow(target, still.feel(Feel::QUICK), dt);
    memory.goal = scrolled(target, memory.goal, app.shown.len());
    memory.scroll.at = memory.scroll.at.clamp(memory.goal - near, memory.goal + near);
    memory.scroll.follow(memory.goal, still.feel(Feel::from(17.0)), dt);
    let (plate, scroll) = (memory.plate.at, memory.scroll.at);

    // Keeps the rows that can be seen, and a spare one at each end.
    let first = (scroll.floor() - 1.0).max(0.0) as usize;
    let end = (scroll.ceil().max(0.0) as usize + PICKS + 1).min(app.shown.len());
    let wanted = |index: usize| (first..end).contains(&index);
    for row in &mut memory.rows {
        let place = app.shown.iter().position(|&at| app.games[at].id == row.id);
        match place {
            Some(index) => {
                if index != row.index {
                    row.slip.at += (row.index as f32 - index as f32) * PITCH;
                    row.index = index;
                    commands.entity(row.top).insert(Click(Action::Pick(index)));
                }
                row.leaving = false;
            }
            None => row.leaving = true,
        }
    }
    memory.rows.retain(|row| {
        let stays = if row.leaving { row.aside.at < AWAY - 40.0 } else { wanted(row.index) || row.slip.at.abs() > 1.0 };
        if !stays {
            for part in [row.glass, row.light, row.top] {
                commands.entity(part).despawn();
            }
        }
        stays
    });
    for index in first..end {
        let game = &app.games[app.shown[index]];
        let words = reason(&app, &friends, game);
        let old = memory.rows.iter().position(|row| row.id == game.id);
        if old.is_some_and(|at| memory.rows[at].tag == words && memory.rows[at].title == game.title) {
            continue;
        }
        let (glass_card, light, top, [cover, frame]) =
            row(&mut commands, &glass, parts, &layout, game, words.as_deref(), index);
        let mut new = Row {
            id: game.id.clone(),
            title: game.title.clone(),
            tag: words,
            index,
            glass: glass_card,
            light,
            top,
            cover,
            frame,
            slip: Spring::rest(0.0),
            aside: Spring::rest(0.0),
            wait: 0.0,
            leaving: false,
        };
        match old {
            // The same row with other words stays where it is.
            Some(at) => {
                let old = &memory.rows[at];
                (new.slip, new.aside, new.wait) = (old.slip, old.aside, old.wait);
                for part in [old.glass, old.light, old.top] {
                    commands.entity(part).despawn();
                }
                memory.rows[at] = new;
            }
            None => {
                if !memory.came_in && !still.0 {
                    new.aside = Spring::rest(AWAY);
                    new.wait = 0.05 + (index - first) as f32 * STEP;
                }
                memory.rows.push(new);
                // All of them at once would take longer than a frame lasts, in the middle of the opening.
                if !memory.came_in {
                    break;
                }
            }
        }
    }
    memory.came_in |= !memory.rows.is_empty() && memory.rows.len() >= end - first;

    flight.spots.clear();
    let corner = Vec2::new(layout.left, layout.top) + slide.place();
    let pushed = |row: f32| portal.push(Screen::Library, IVec2::new(0, row.signum() as i32 * (row != 0.0) as i32));
    put(&mut commands, &mut poses, parts.button, pushed(1.0), Vec2::ONE);
    let mut slot = None;
    let mut plate_aside = AWAY;
    let mut give = 1.0;
    for row in &mut memory.rows {
        row.wait -= dt;
        if row.wait <= 0.0 {
            row.aside.follow(if row.leaving { AWAY } else { 0.0 }, still.feel(Feel::from(12.0)), dt);
            row.slip.follow(0.0, still.feel(Feel::NORMAL), dt);
        }
        let game = (!row.leaving).then(|| app.shown.get(row.index).map(|&at| &app.games[at])).flatten();
        if let Some(game) = game
            && let Ok(mut picture) = pictures.get_mut(row.cover)
        {
            let path = app.cover(game);
            if picture.path() != path.as_ref() {
                picture.set(path);
            }
        }
        // Rows give way to the plate: the one below it slides out, the others move up and down a little.
        let from_plate = row.index as f32 - plate;
        let under = 1.0 - from_plate.abs().min(1.0);
        let under = under * under * (3.0 - 2.0 * under);
        let room = 7.0 * (from_plate.clamp(-1.0, 1.0) * std::f32::consts::PI).sin();
        let place = Vec2::new(
            row.aside.at - OUT * under,
            snap((row.index as f32 - scroll) * PITCH + row.slip.at, layout.unit) + room,
        );
        // The words of the selected game give way together with the plate.
        let mut size = 1.0;
        if row.index == app.selected && !row.leaving {
            plate_aside = row.aside.at;
            give = poses.get(row.top).map_or(1.0, |pose| pose.press);
            size = poses.get(parts.plate).map_or(1.0, |pose| pose.press);
        }
        let aside = pushed(row.index as f32 - app.selected as f32);
        for part in [row.glass, row.light, row.top] {
            put(&mut commands, &mut poses, part, place + aside, Vec2::splat(size));
        }
        if let Ok(press) = poses.get(row.top).map(|pose| pose.press) {
            for part in [row.glass, row.light] {
                if let Ok(mut pose) = poses.get_mut(part)
                    && pose.press != press
                {
                    pose.press = press;
                }
            }
        }
        // Among all games the same cover carries on from here, so there is only ever one of them.
        if !row.leaving && row.wait <= 0.0 {
            flight
                .spots
                .insert(row.id.clone(), Rect::from_corners(corner + place + 12.0, corner + place + 12.0 + COVER));
        }
        if row.index == app.selected && !row.leaving {
            let cover = game.and_then(|game| app.cover(game)).map(|path| (path, 200));
            let corner = corner + place + 12.0;
            slot = Some(Slot { place: Rect::from_corners(corner, corner + COVER), radius: 16.0, cover });
        }
        let seen = Fade(if flight.carried.contains(&row.id) { 0.0 } else { 1.0 });
        if let Ok(mut fade) = fades.get_mut(row.frame) {
            fade.set_if_neq(seen);
        }
        // Words go before the row is past the end of the list. The glass fades in the shader.
        let beyond = (-place.y).max(place.y + CARD - ROWS).max(0.0);
        let shown = Fade((1.0 - (beyond - 8.0).max(0.0) / 70.0).clamp(0.0, 1.0));
        for part in [row.light, row.top] {
            match fades.get_mut(part) {
                Ok(mut fade) => _ = fade.set_if_neq(shown),
                Err(_) => _ = commands.entity(part).insert(shown),
            }
        }
    }

    if let Some(slot) = slot.filter(|_| app.tab == Tab::Library) {
        portal.starts_at(slot);
    }
    // The glass fades beyond the ends of the list, which are pushed away with it.
    stage.list += Vec2::new(portal.push(Screen::Library, IVec2::NEG_Y).y, portal.push(Screen::Library, IVec2::Y).y);

    let y = snap((plate - scroll) * PITCH, layout.unit);
    let speed = (memory.plate.speed() - memory.scroll.speed()) * PITCH;
    put(&mut commands, &mut poses, parts.plate, Vec2::new(plate_aside - OUT, y), stretch(speed) * give);
    let card = corner + Vec2::new(plate_aside - OUT, y);
    flight.plate = Rect::from_corners(card, card + Vec2::new(layout.width + OUT, CARD));
    if app.tab == Tab::Library {
        stage.card = Vec3::new((layout.width + OUT) / 2.0, CARD / 2.0, 26.0);
        stage.origin = Vec2::new(layout.left - OUT + (layout.width + OUT) / 2.0, layout.top + y + CARD / 2.0);
    }
}

/// The first row to show, so that the selected one is never at the very end unless the list ends there.
fn scrolled(selected: f32, now: f32, count: usize) -> f32 {
    let most = count.saturating_sub(PICKS) as f32;
    now.clamp(selected - (PICKS as f32 - 2.0), selected - 1.0).clamp(0.0, most)
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let layer = || at(0.0, 0.0, layout.width, ROWS);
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
    let glass = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    let light = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    let plate =
        commands.spawn((plate(at(0.0, 0.0, layout.width + OUT, CARD), 26.0), Target(Zone::List), ChildOf(root))).id();
    commands.entity(plate).insert(Pose::at(AWAY, 0.0));
    let top = commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
    let button = commands.spawn((Node::default(), ChildOf(root))).id();
    Parts { root, glass, light, plate, top, button }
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

fn row(
    commands: &mut Commands,
    glass: &Glass,
    parts: &Parts,
    layout: &Layout,
    game: &Game,
    words: Option<&str>,
    index: usize,
) -> (Entity, Entity, Entity, [Entity; 2]) {
    let card = || at(0.0, 0.0, layout.width, CARD);
    let left = 12.0 + COVER.x + 20.0;
    let column = || Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: px(6),
        overflow: Overflow::clip(),
        ..at(left, 0.0, layout.width - left - 20.0, CARD)
    };
    // Dark letters on white look thinner than white ones on dark.
    let title = |color, weight| (label(name(&game.title), 25.0, weight, color), Cut::new(name(&game.title)));

    let node = Node { border_radius: BorderRadius::all(px(26)), ..card() };
    let back = commands.spawn((glass.card(node), ChildOf(parts.glass))).id();
    let light = commands
        .spawn((card(), Pose::default(), Pickable::IGNORE, ChildOf(parts.light)))
        .with_children(|row| {
            row.spawn((column(), Pickable::IGNORE)).with_children(|column| {
                if let Some(words) = words {
                    column.spawn(tag(words, 17.0, theme::SOFT, theme::OUTLINE_SOFT));
                }
                column.spawn(title(theme::WHITE, 600));
            });
        })
        .id();
    let round = || BorderRadius::all(px(16));
    let cover = commands
        .spawn(picture(None, 200, Fit::Cover(COVER.x / COVER.y), Node { border_radius: round(), ..filling() }))
        .id();
    // Shows through until there is a cover, and for games that have none.
    let place = Node {
        border_radius: round(),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(12.0, 12.0, COVER.x, COVER.y)
    };
    let letter: String = game.title.chars().take(1).flat_map(char::to_uppercase).collect();
    let frame = commands
        .spawn((place, BackgroundColor(Color::NONE), Paint(theme::tint(&game.title)), Fade(1.0), Pickable::IGNORE))
        .with_child(label(letter, 34.0, 700, theme::SOFT))
        .add_child(cover)
        .id();
    let top = commands
        .spawn((card(), Press::default(), Click(Action::Pick(index)), ChildOf(parts.top)))
        .with_children(|row| {
            row.spawn((Node { overflow: Overflow::clip(), ..filling() }, Covered(parts.plate), Pickable::IGNORE))
                .with_children(|dark| {
                    dark.spawn((column(), Pickable::IGNORE)).with_children(|column| {
                        if let Some(words) = words {
                            column.spawn(tag(words, 17.0, theme::DARK, theme::OUTLINE_DARK));
                        }
                        column.spawn(title(theme::DARK, 700));
                    });
                });
        })
        .insert_children(0, &[frame])
        .id();
    (back, light, top, [cover, frame])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_scrolls_only_when_it_has_to() {
        assert_eq!(scrolled(5.0, 0.0, 6), 0.0);
        assert_eq!(scrolled(4.0, 0.0, 20), 0.0);
        assert_eq!(scrolled(5.0, 0.0, 20), 1.0);
        assert_eq!(scrolled(4.0, 3.0, 20), 3.0);
        assert_eq!(scrolled(3.0, 3.0, 20), 2.0);
        assert_eq!(scrolled(0.0, 3.0, 20), 0.0);
        assert_eq!(scrolled(19.0, 0.0, 20), 14.0);
        assert_eq!(scrolled(0.0, 0.0, 0), 0.0);
    }
}
