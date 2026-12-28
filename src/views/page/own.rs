//! The user's own pictures, between their stars and the news: the newest one large, and the rest in pairs next to it.
//! Below them are the number of pictures, the day of the one in focus, and the button for their folder.
use super::{
    FROM, Focus, Motion, Nodes, RING, fact,
    place::{BOTTOM, CARD, EDGE, HEADING, Room},
    shots::{RADIUS, SHAPE, pixels},
    yours::{GLASS, Parts},
};
use crate::{
    input::Click,
    motion::{Feel, Spring},
    parts::{Fit, Flow, Icon, Paint, Press, at, centered, filling, icon, label, picture},
    state::{Action, App, Strip},
    theme,
    views::kit::moved,
};
use bevy::prelude::*;
use onlauncher_core::history::Date;
use std::path::PathBuf;

/// Pictures are built within this distance beyond the edge, and removed much further away.
const NEAR: f32 = 600.0;
const FAR: f32 = 2400.0;
const FOLDER: Vec2 = Vec2::new(360.0, 64.0);
/// For the facts below the pictures.
const INKS: [Color; 2] = [theme::WHITE, Color::srgba(1.0, 1.0, 1.0, 0.78)];

struct Shot {
    index: usize,
    path: PathBuf,
    root: Entity,
}

/// The line below the pictures.
struct Foot {
    room: Room,
    /// How many there are, and how many are shown.
    count: (usize, usize),
    all: Vec<Entity>,
    /// Contains the day, and its text.
    day: Entity,
    said: Option<String>,
    /// The button, below the plate and on it.
    folder: [Entity; 2],
}

#[derive(Default)]
pub struct Memory {
    game: String,
    shots: Vec<Shot>,
    foot: Option<Foot>,
    reel: Spring,
    goal: f32,
}

pub fn update(
    app: Res<App>,
    nodes: Res<Nodes>,
    mut motion: ResMut<Motion>,
    mut parts: Parts,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let set = nodes.yours.own;
    let (away, seen) = motion.pictures();
    let here = motion.open && app.strip == Strip::Pictures;
    for layer in set.all() {
        parts.show(layer, Vec2::new(0.0, away), seen);
    }
    if !motion.open || memory.game != motion.game {
        if seen == 0.0 || memory.game != motion.game {
            let shots = memory.shots.drain(..).map(|shot| shot.root);
            let foot = memory.foot.take().into_iter().flat_map(|foot| foot.all);
            shots.chain(foot).for_each(|entity| parts.kit.commands.entity(entity).despawn());
            (memory.reel, memory.goal) = default();
            memory.game.clone_from(&motion.game);
        }
        return;
    }
    // Nothing is built until the user comes near.
    if !here && motion.deep.at < 0.5 && memory.shots.is_empty() {
        return;
    }

    let own = app.own_shots();
    let room = motion.room;
    let dt = parts.kit.dt();
    let folder = app.at_own_folder();
    // Going back from the folder leads to this one.
    let at = if here && !folder { app.focus } else { app.page.own.at }.min(own.len().saturating_sub(1));
    memory.goal = room.reel(at, own.len(), memory.goal);
    memory.reel.follow(memory.goal, parts.kit.still.feel(Feel::NORMAL), dt);
    let place_now = Vec2::new(-memory.reel.at, away);
    if motion.own != place_now {
        motion.own = place_now;
    }

    let edges = |index: usize| {
        let place = Room::large(index);
        (place.min.x - memory.goal - room.0.x).max(-(place.max.x - memory.goal))
    };
    memory.shots.retain(|shot| {
        let fits = own.get(shot.index).is_some_and(|own| own.path == shot.path);
        if fits && edges(shot.index) < FAR {
            return true;
        }
        match fits {
            true => parts.kit.commands.entity(shot.root).despawn(),
            false => parts.kit.send_away(shot.root, Vec2::ZERO),
        }
        false
    });
    let missing =
        (0..own.len()).find(|index| edges(*index) < NEAR && memory.shots.iter().all(|shot| shot.index != *index));
    // One per frame, so that no frame takes long.
    if let Some(index) = missing {
        let (place, path) = (Room::large(index), own[index].path.clone());
        let round = |node: Node| Node { border_radius: BorderRadius::all(px(RADIUS)), ..node };
        let node = round(at_place(place));
        let root = parts.kit.commands.spawn((
            (node, BackgroundColor(Color::NONE), Paint(theme::CARD), Press::default()),
            Flow::arrive(0, FROM),
            Click(Action::PickOn(Strip::Pictures, index)),
            ChildOf(set.above),
        ));
        let root = root.id();
        let shown = picture(Some(path.clone()), pixels(place, motion.unit), Fit::Cover(SHAPE), round(filling()));
        parts.kit.commands.spawn((shown, ChildOf(root)));
        memory.shots.push(Shot { index, path, root });
    }
    for shot in &memory.shots {
        parts.kit.put(shot.root, Vec2::new(place_now.x, 0.0), Vec2::ONE);
    }

    let count = (app.page.own.count, own.len());
    if own.is_empty() || memory.foot.as_ref().is_some_and(|foot| foot.room != room || foot.count != count) {
        for entity in memory.foot.take().into_iter().flat_map(|foot| foot.all) {
            parts.kit.commands.entity(entity).despawn();
        }
    }
    if !own.is_empty() {
        let foot = memory.foot.get_or_insert_with(|| foot(&mut parts.kit.commands, set.light, set.dark, room, count));
        let said = own[at].day.map(|date| date.text(Date::today()));
        if foot.said != said {
            parts.kit.commands.entity(foot.day).despawn_related::<Children>();
            if let Some(said) = &said {
                parts
                    .kit
                    .commands
                    .entity(foot.day)
                    .with_children(|column| fact(column, said, "this one", columns(room).1 - 15.0, INKS));
            }
            foot.said = said;
        }
    }

    if !here {
        return;
    }
    let (item, place, radius, copies) = if folder {
        let Some(foot) = &memory.foot else { return };
        // The number stays the same when a new picture comes.
        let place = folder_at(room);
        (usize::MAX, place, FOLDER.y / 2.0, &foot.folder[..])
    } else {
        let Some(shot) = memory.shots.iter().find(|shot| shot.index == app.focus) else { return };
        let place = moved(Room::large(app.focus), Vec2::X * place_now.x);
        (app.focus, place.inflate(RING), RADIUS + RING, std::slice::from_ref(&shot.root))
    };
    if app.page.tap {
        parts.kit.tap(copies[0]);
    }
    let press = parts.give_way(copies);
    motion.focus = Some(Focus { item: (Strip::Pictures, item), place: moved(place, Vec2::Y * away), radius, press });
}

/// The current place of a picture.
pub fn live(motion: &Motion, index: usize) -> Rect {
    moved(Room::large(index), motion.own)
}

fn at_place(place: Rect) -> Node {
    at(place.min.x, place.min.y, place.width(), place.height())
}

/// Width of the number, and of the day next to it.
fn columns(room: Room) -> (f32, f32) {
    if room.0.x > 2200.0 { (330.0, 600.0) } else { (270.0, 520.0) }
}

fn folder_at(room: Room) -> Rect {
    let (count, day) = columns(room);
    let corner = Vec2::new(EDGE + count + day, room.0.y - BOTTOM - (CARD + FOLDER.y) / 2.0);
    Rect::from_corners(corner, corner + FOLDER)
}

fn foot(commands: &mut Commands, light: Entity, dark: Entity, room: Room, count: (usize, usize)) -> Foot {
    let top = room.0.y - BOTTOM - CARD;
    let (first, second) = columns(room);
    let column = |left: f32, width: f32| Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: px(12),
        ..at(left, top, width, CARD)
    };
    let mut spawn = |node: Node| commands.spawn((node, Flow::arrive(0, FROM), Pickable::IGNORE, ChildOf(light))).id();
    let heading = spawn(at(EDGE, top - HEADING, 900.0, 30.0));
    let number = spawn(column(EDGE, first));
    let day = spawn(column(EDGE + first, second));
    commands.entity(heading).with_child(label("Your pictures", 25.0, 700, theme::WHITE));
    commands
        .entity(number)
        .with_children(|column| fact(column, &count.0.to_string(), "taken by you", first - 15.0, INKS));
    let pill = || Node {
        border_radius: BorderRadius::all(px(FOLDER.y / 2.0)),
        column_gap: px(14),
        ..centered(at_place(folder_at(room)))
    };
    let below =
        (BackgroundColor(Color::NONE), Paint(GLASS), Press::default(), Click(Action::PickOn(Strip::Pictures, count.1)));
    let below = commands.spawn((pill(), below, Flow::arrive(0, FROM), ChildOf(light))).id();
    let on = commands.spawn((pill(), Flow::arrive(0, FROM), Pickable::IGNORE, ChildOf(dark))).id();
    for (root, color) in [(below, theme::WHITE), (on, theme::DARK)] {
        commands.entity(root).with_children(|row| {
            row.spawn(icon(Icon::Folder, 28.0, color));
            row.spawn(label("Open the folder", 23.0, 650, color));
        });
    }
    Foot { room, count, all: vec![heading, number, day, below, on], day, said: None, folder: [below, on] }
}

#[cfg(test)]
mod tests {
    use super::{super::staged, *};
    use crate::{
        state::{more_tests::go, own_tests::page},
        views::testing::run,
    };

    #[test]
    fn only_pictures_near_the_view_exist() {
        let mut app = staged(page(200));
        app.add_systems(Update, (super::super::yours::systems(), update).chain());
        run(&mut app, 2.0);
        let shown = |app: &mut bevy::app::App| {
            let layer = app.world().resource::<Nodes>().yours.own.above;
            app.world().get::<Children>(layer).map_or(0, |shots| shots.len())
        };
        assert!((7..14).contains(&shown(&mut app)), "{}", shown(&mut app));
        let words: Vec<_> = app.world_mut().query::<&Text>().iter(app.world()).map(|text| text.0.clone()).collect();
        assert!(words.contains(&"200".into()) && words.contains(&"Open the folder".into()), "{words:?}");
        let focus = |app: &bevy::app::App| app.world().resource::<Motion>().focus.unwrap();
        assert_eq!(focus(&app).place.min, Room::large(0).min - RING);

        for _ in 0..60 {
            go(&mut app.world_mut().resource_mut::<App>(), &[Action::Right]);
            run(&mut app, 0.1);
        }
        run(&mut app, 1.0);
        assert!((7..45).contains(&shown(&mut app)), "{}", shown(&mut app));
        let place = focus(&app).place;
        assert!(place.min.x > EDGE - 10.0 && place.max.x < 2544.0, "{place:?}");
        go(&mut app.world_mut().resource_mut::<App>(), &[Action::Down, Action::Down]);
        run(&mut app, 1.0);
        assert_eq!(focus(&app).item.1, usize::MAX);
        // Then nothing changes any more.
        app.world_mut().clear_trackers();
        let mut looks = app.world_mut().query_filtered::<Entity, Or<(Changed<crate::parts::Pose>, Changed<Paint>)>>();
        run(&mut app, 1.0 / 60.0);
        assert_eq!(looks.iter(app.world()).count(), 0);
    }
}
