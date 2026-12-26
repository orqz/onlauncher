//! The third part of the page: achievements, the user's rating and note, and when the game was played.
//!
//! `items.rs` says what belongs on it at the moment, `draw.rs` keeps the screen like that, `list.rs` has all
//! achievements and `letters.rs` the keys to write a note with.
//!
//! Everything is on one of three heights: glass and light words below the white plate, pictures above it, and dark
//! copies of the words that show only where the plate is.
mod draw;
mod items;
mod letters;
mod list;
mod place;
mod words;

pub use draw::Icons;

use super::{
    Focus, Motion, Nodes,
    place::{BOTTOM, Room},
};
use crate::{
    motion::{Feel, Still},
    parts::{Covered, Fade, Flow, Picture, Pose, Press},
    state::{App, Strip},
    views::Screen,
};
use bevy::{
    ecs::{
        schedule::ScheduleConfigs,
        system::{ScheduleSystem, SystemParam},
    },
    prelude::*,
};

/// From the second part of the page to the third.
const PAGE: f32 = 820.0;
/// How far the list comes from below.
const RISE: f32 = 70.0;

pub fn systems() -> ScheduleConfigs<ScheduleSystem> {
    (travel, draw::update, list::update, list::filters, letters::update).chain()
}

/// Three layers that move as one.
#[derive(Clone, Copy)]
pub struct Set {
    light: Entity,
    above: Entity,
    dark: Entity,
}

impl Set {
    fn all(self) -> [Entity; 3] {
        [self.light, self.above, self.dark]
    }
}

#[derive(Clone, Copy)]
pub struct Layers {
    /// Achievements and sessions.
    rest: Set,
    /// Rating and note, which stay bright while the note is written.
    own: Set,
    list: Set,
}

/// Makes the layers in the right order around the plate and what is there already, which `between` makes.
pub fn layers<T>(
    commands: &mut Commands,
    layer: impl Fn(&mut Commands) -> Entity,
    between: impl FnOnce(&mut Commands) -> T,
) -> (Layers, T) {
    let light = [layer(commands), layer(commands), layer(commands)];
    let made = between(commands);
    let above = [layer(commands), layer(commands), layer(commands)];
    let dark = [layer(commands), layer(commands), layer(commands)];
    let set = |at: usize| Set { light: light[at], above: above[at], dark: dark[at] };
    (Layers { rest: set(0), own: set(1), list: set(2) }, made)
}

impl Layers {
    /// Shows the dark copies only where the plate is.
    pub fn cover(&self, commands: &mut Commands, plate: Entity) {
        for set in [self.rest, self.own, self.list] {
            commands.entity(set.dark).insert(Covered(plate));
        }
    }
}

/// Cards of the list count from here for the plate, far from the pictures and sessions.
const LISTED: usize = 1000;

/// The part of the window that the plate stays in while it is in the list.
pub fn limits(focus: &Focus, room: Room) -> Option<(f32, f32)> {
    (focus.item.0 == Strip::Yours && focus.item.1 >= LISTED).then_some((place::LIST, room.0.y - BOTTOM + RISE))
}

/// What the systems here change about nodes that are there already.
#[derive(SystemParam)]
struct Parts<'w, 's> {
    commands: Commands<'w, 's>,
    poses: Query<'w, 's, &'static mut Pose>,
    fades: Query<'w, 's, &'static mut Fade>,
    flows: Query<'w, 's, &'static mut Flow>,
    presses: Query<'w, 's, &'static mut Press>,
    pictures: Query<'w, 's, &'static mut Picture>,
    texts: Query<'w, 's, &'static mut Text>,
    views: Query<'w, 's, &'static mut Visibility>,
    abouts: Query<'w, 's, &'static crate::views::parts::Cut>,
}

impl Parts<'_, '_> {
    fn put(&mut self, node: Entity, at: Vec2) {
        if let Ok(mut pose) = self.poses.get_mut(node)
            && pose.at != at
        {
            pose.at = at;
        }
    }

    fn fade(&mut self, node: Entity, seen: f32) {
        if let Ok(mut fade) = self.fades.get_mut(node) {
            fade.set_if_neq(Fade(seen));
        }
    }

    /// For a layer. What can't be seen can't be clicked either.
    fn show(&mut self, layer: Entity, at: Vec2, seen: f32) {
        self.put(layer, at);
        self.fade(layer, seen);
        if let Ok(mut view) = self.views.get_mut(layer) {
            view.set_if_neq(if seen > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
        }
    }

    fn write(&mut self, node: Entity, words: &str) {
        if let Ok(mut text) = self.texts.get_mut(node)
            && text.0 != words
        {
            text.0 = words.into();
        }
    }

    fn leave(&mut self, node: Entity, to: Vec2) {
        match self.flows.get_mut(node) {
            Ok(mut flow) => flow.leave(0, to),
            Err(_) => self.commands.entity(node).despawn(),
        }
    }

    /// The copies on the other heights give way together with the one that was pressed. Returns how much.
    fn give_way(&mut self, copies: &[Entity]) -> f32 {
        let Some(press) = copies.first().and_then(|first| self.poses.get(*first).ok()).map(|pose| pose.press) else {
            return 1.0;
        };
        for copy in &copies[1..] {
            if let Ok(mut pose) = self.poses.get_mut(*copy)
                && pose.press != press
            {
                pose.press = press;
            }
        }
        press
    }
}

/// Moves from the second part to this one, and from here to the list.
fn travel(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    nodes: Res<Nodes>,
    screens: Query<(&Screen, &crate::views::Slide)>,
    mut motion: ResMut<Motion>,
    mut parts: Parts,
) {
    let dt = time.delta_secs().min(0.05);
    let here = motion.open && app.strip == Strip::Yours;
    // Another screen takes the page away as it is, just like the rest of it.
    let page = screens.iter().find(|(screen, _)| **screen == Screen::Page).map_or(0.0, |(_, slide)| slide.seen());
    if motion.open {
        motion.deep.follow(here as u8 as f32, Feel::SOFT, dt);
    } else if page < 0.02 {
        (motion.deep, motion.list) = default();
    }
    let listing = motion.open && app.listing();
    motion.list.follow(listing as u8 as f32, Feel::NORMAL, dt);
    motion.quiet.follow(app.noting() as u8 as f32, Feel::NORMAL, dt);

    let deep = motion.deep();
    let list = motion.list.at.clamp(0.0, 1.0);
    // With reduced motion one fades into the other in its place.
    motion.far = !still.0 as u8 as f32;
    parts.show(nodes.shots, Vec2::new(0.0, motion.lift()), motion.second());
    let at = Vec2::new(0.0, motion.rest());
    let seen = (deep * 1.7 - 0.7).max(0.0) * (1.0 - list * 2.2).max(0.0);
    for layer in nodes.yours.rest.all() {
        parts.show(layer, at, seen * (1.0 - 0.75 * motion.quiet.at.clamp(0.0, 1.0)));
    }
    for layer in nodes.yours.own.all() {
        parts.show(layer, at, seen);
    }
    // `list.rs` scrolls these, and shows them.
    for layer in nodes.yours.list.all() {
        parts.fade(layer, (list * 1.6 - 0.6).max(0.0) * deep);
    }
}

impl Motion {
    fn deep(&self) -> f32 {
        self.deep.at.clamp(0.0, 1.0)
    }

    /// How far the second part of the page is moved up to make room for this one.
    pub fn lift(&self) -> f32 {
        -PAGE * self.deep() * self.far
    }

    /// Where this part is, compared to its place.
    fn rest(&self) -> f32 {
        self.far * ((1.0 - self.deep()) * PAGE - self.list.at.clamp(0.0, 1.0) * RISE)
    }

    /// How much of the second part is still seen.
    pub fn second(&self) -> f32 {
        (1.0 - self.deep() * 1.7).max(0.0)
    }

    /// How much Play is there. The list has filters in its place.
    pub fn play(&self) -> f32 {
        (1.0 - self.list.at * 2.2).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::setup, *};
    use crate::{
        parts::Paint,
        state::{
            Action,
            yours_tests::{go, many, page},
        },
        views::parts::tests::{run, stage},
        worker::Msg,
    };
    use onlauncher_core::achievements::Achievements;

    /// The third part on a wide screen, without a window.
    fn part(state: App) -> bevy::app::App {
        let mut app = stage(state, Screen::Page);
        app.init_resource::<Still>()
            .init_resource::<Icons>()
            .insert_resource(Motion {
                open: true,
                unit: 1.0,
                room: Room(Vec2::new(2544.0, 1044.0)),
                game: "steam:7".into(),
                ..default()
            })
            .add_systems(Startup, setup)
            .add_systems(Update, systems());
        run(&mut app, 2.0);
        app
    }

    fn words(app: &mut bevy::app::App) -> Vec<String> {
        app.world_mut().query::<&Text>().iter(app.world()).map(|text| text.0.clone()).collect()
    }

    fn act(app: &mut bevy::app::App, actions: &[Action]) {
        go(&mut app.world_mut().resource_mut::<App>(), actions);
        run(app, 1.0);
    }

    #[test]
    fn every_state_says_what_to_do() {
        for (answer, said) in [
            (Achievements::NotSetUp, "Connect"),
            (Achievements::Refused("No.".into()), "Open settings"),
            (Achievements::Private, "Try again"),
            (Achievements::Unavailable("Offline.".into()), "Offline."),
            (Achievements::Known(many()), "All 32"),
        ] {
            let mut app = part(page(answer, 3));
            let words = words(&mut app);
            for wanted in [said, "Achievements", "Your rating", "Not rated yet", "Played"] {
                assert!(words.iter().any(|word| word == wanted), "{wanted} in {words:?}");
            }
        }
        let mut app = part(page(Achievements::None, 0));
        assert!(!words(&mut app).iter().any(|word| word == "Achievements"));
    }

    #[test]
    fn the_number_counts_up_and_then_everything_rests() {
        let mut app = part(page(Achievements::Known(many()), 3));
        assert!(words(&mut app).contains(&"12".into()));
        run(&mut app, 2.0);
        app.world_mut().clear_trackers();
        let mut looks = app
            .world_mut()
            .query_filtered::<Entity, Or<(Changed<Pose>, Changed<Node>, Changed<Paint>, Changed<Text>)>>();
        run(&mut app, 1.0 / 30.0);
        app.world_mut().clear_trackers();
        run(&mut app, 1.0 / 60.0);
        assert_eq!(looks.iter(app.world()).count(), 0);
    }

    #[test]
    fn only_cards_near_the_view_exist() {
        let all: Vec<_> = many().into_iter().cycle().take(700).collect();
        let mut app = part(page(Achievements::Known(all), 3));
        act(&mut app, &[Action::Accept]);
        assert!(app.world().resource::<App>().listing());
        let cards = |app: &mut bevy::app::App| {
            let layer = app.world().resource::<Nodes>().yours.list.light;
            app.world().get::<Children>(layer).map_or(0, |cards| cards.len())
        };
        assert!((15..40).contains(&cards(&mut app)));
        act(&mut app, &[Action::Down; 90]);
        assert!((15..40).contains(&cards(&mut app)));
        // Dark words only around the focus, and shown only where the plate is.
        let dark = app.world().resource::<Nodes>().yours.list.dark;
        let dark: Vec<_> = app.world().get::<Children>(dark).unwrap().iter().collect();
        let shown =
            dark.iter().filter(|card| app.world().get::<Visibility>(**card) != Some(&Visibility::Hidden)).count();
        assert!((3..=15).contains(&dark.len()) && (1..=2).contains(&shown), "{} {shown}", dark.len());
        let place = app.world().resource::<Motion>().focus.unwrap().place;
        assert!(place.min.y >= 155.0 && place.max.y <= 983.0, "{place:?}");
        act(&mut app, &[Action::Back]);
        assert_eq!(cards(&mut app), 0);
    }

    #[test]
    fn another_answer_takes_the_place_of_the_old_one() {
        let mut app = part(page(Achievements::NotSetUp, 0));
        app.world_mut().resource_mut::<App>().receive(Msg::Achievements("steam:7".into(), Achievements::Known(many())));
        run(&mut app, 1.0);
        // The old words are still fading out here, which `parts` would do.
        assert!(words(&mut app).contains(&"All 32".into()));
    }
}
