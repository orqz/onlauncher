//! The third part of the page: achievements, the user's rating and note, and when the game was played.
//!
//! `items.rs` describes its elements, `draw.rs` draws them, and `list.rs` has all achievements.
//!
//! Everything is in one of three layers: glass and light text below the white plate, pictures above it, and dark copies
//! of the text that are only visible on the plate.
mod draw;
mod filters;
mod items;
mod list;
mod place;
mod words;

pub use draw::{GLASS, Icons};

use super::{
    Focus, Motion, Nodes,
    place::{BOTTOM, Room},
};
use crate::{
    motion::Feel,
    parts::{Covered, Cut, Picture},
    state::{App, Strip},
    views::{Screen, kit::Kit},
    words::say,
};
use bevy::{
    ecs::{
        schedule::ScheduleConfigs,
        system::{ScheduleSystem, SystemParam},
    },
    prelude::*,
};

/// Distance from the second part of the page to the third.
pub const PAGE: f32 = 820.0;
/// The distance that the list rises.
const RISE: f32 = 70.0;

pub fn systems() -> ScheduleConfigs<ScheduleSystem> {
    (travel, draw::update, list::update, filters::update).chain()
}

/// Three layers that move together.
#[derive(Clone, Copy)]
pub struct Set {
    pub light: Entity,
    pub above: Entity,
    pub dark: Entity,
}

impl Set {
    pub fn all(self) -> [Entity; 3] {
        [self.light, self.above, self.dark]
    }
}

#[derive(Clone, Copy)]
pub struct Layers {
    part: Set,
    /// All achievements.
    list: Set,
    /// The fourth part of the page.
    pub more: Set,
    /// The user's own pictures, between the third part and the fourth.
    pub own: Set,
}

/// Creates the layers in the right order around the plate and the existing nodes, which `between` creates.
pub fn layers<T>(
    commands: &mut Commands,
    layer: impl Fn(&mut Commands) -> Entity,
    between: impl FnOnce(&mut Commands) -> T,
) -> (Layers, T) {
    let light = [(); 4].map(|()| layer(commands));
    let made = between(commands);
    let above = [(); 4].map(|()| layer(commands));
    let dark = [(); 4].map(|()| layer(commands));
    let set = |at: usize| Set { light: light[at], above: above[at], dark: dark[at] };
    (Layers { part: set(0), list: set(1), more: set(2), own: set(3) }, made)
}

impl Layers {
    /// Shows the dark copies only on the plate.
    pub fn cover(&self, commands: &mut Commands, plate: Entity) {
        for set in [self.part, self.list, self.more, self.own] {
            commands.entity(set.dark).insert(Covered(plate));
        }
    }
}

/// Cards of the list count from here for the plate, well after the pictures and sessions.
const LISTED: usize = 1000;

/// The part of the window that the plate stays in while it is in the list.
pub fn limits(focus: &Focus, room: Room) -> Option<(f32, f32)> {
    (focus.item.0 == Strip::Yours && focus.item.1 >= LISTED).then_some((place::LIST, room.0.y - BOTTOM + RISE))
}

/// What the systems here change about existing nodes.
#[derive(SystemParam)]
pub struct Parts<'w, 's> {
    pub kit: Kit<'w, 's>,
    pub pictures: Query<'w, 's, &'static mut Picture>,
    texts: Query<'w, 's, &'static mut Text>,
    views: Query<'w, 's, &'static mut Visibility>,
    abouts: Query<'w, 's, &'static Cut>,
}

impl Parts<'_, '_> {
    /// Moves and fades a layer. Invisible ones can't be clicked.
    pub fn show(&mut self, layer: Entity, at: Vec2, seen: f32) {
        self.kit.put(layer, at, Vec2::ONE);
        self.kit.fade(layer, seen);
        if let Ok(mut view) = self.views.get_mut(layer) {
            view.set_if_neq(if seen > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
        }
    }

    fn write(&mut self, node: Entity, words: &str) {
        if let Ok(mut text) = self.texts.get_mut(node) {
            text.set_if_neq(Text(say(words)));
        }
    }

    /// The copies in the other layers shrink together with the one that is pressed. Returns by how much.
    pub fn give_way(&mut self, copies: &[Entity]) -> f32 {
        let press = self.kit.press(copies[0]);
        copies[1..].iter().for_each(|copy| self.kit.follow_press(*copy, press));
        press
    }
}

/// Moves from the second part to this one, and from here to the list.
fn travel(
    app: Res<App>,
    nodes: Res<Nodes>,
    screens: Query<(&Screen, &crate::views::Slide)>,
    mut motion: ResMut<Motion>,
    mut parts: Parts,
) {
    let dt = parts.kit.dt();
    let here = motion.open && matches!(app.strip, Strip::Yours | Strip::Pictures | Strip::More);
    let below = motion.open && app.strip == Strip::More;
    // Another screen hides the page as it is, like the rest of it.
    let page = screens.iter().find(|(screen, _)| **screen == Screen::Page).map_or(0.0, |(_, slide)| slide.seen());
    if motion.open {
        motion.deep.follow(here as u8 as f32, Feel::SOFT, dt);
        motion.last.follow(below as u8 as f32, Feel::SOFT, dt);
        let past = matches!(app.strip, Strip::Pictures | Strip::More);
        motion.past.follow(past as u8 as f32, Feel::SOFT, dt);
    } else if page < 0.02 {
        (motion.deep, motion.list, motion.last, motion.past) = default();
    }
    let listing = motion.open && app.listing();
    motion.list.follow(listing as u8 as f32, Feel::NORMAL, dt);

    let deep = motion.deep();
    let list = motion.list.at.clamp(0.0, 1.0);
    // With reduced motion one fades into the other in its place.
    motion.far = !parts.kit.still.0 as u8 as f32;
    parts.show(nodes.shots, Vec2::new(0.0, motion.lift()), motion.second());
    let at = Vec2::new(0.0, motion.rest());
    let seen = (deep * 1.7 - 0.7).max(0.0) * (1.0 - list * 2.2).max(0.0) * (1.0 - motion.past.at * 1.7).clamp(0.0, 1.0);
    for layer in nodes.yours.part.all() {
        parts.show(layer, at, seen);
    }
    // `list.rs` scrolls and shows these.
    for layer in nodes.yours.list.all() {
        parts.kit.fade(layer, (list * 1.6 - 0.6).max(0.0) * deep);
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

    /// The offset of this part from its place.
    fn rest(&self) -> f32 {
        self.far * ((1.0 - self.deep() - self.past.at.clamp(0.0, 1.0)) * PAGE - self.list.at.clamp(0.0, 1.0) * RISE)
    }

    /// The offset of the user's own pictures, and their opacity.
    pub fn pictures(&self) -> (f32, f32) {
        let (past, last) = (self.past.at.clamp(0.0, 1.0), self.last.at.clamp(0.0, 1.0));
        let seen = (past * 1.7 - 0.7).max(0.0) * (1.0 - last * 1.7).max(0.0) * self.deep();
        (self.far * (1.0 - past - last) * PAGE, seen)
    }

    /// The offset of the fourth part, and its opacity.
    pub fn fourth(&self) -> (f32, f32) {
        let here = self.last.at.clamp(0.0, 1.0);
        (self.far * (1.0 - here) * PAGE, (here * 1.7 - 0.7).max(0.0) * self.deep())
    }

    /// The opacity of the second part.
    pub fn second(&self) -> f32 {
        (1.0 - self.deep() * 1.7).max(0.0)
    }

    /// The opacity of Play. The list has filters in its place.
    pub fn play(&self) -> f32 {
        (1.0 - self.list.at * 2.2).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::staged, *};
    use crate::{
        parts::{Paint, Pose},
        state::{
            Action,
            yours_tests::{go, many, page},
        },
        views::testing::run,
        worker::Msg,
    };
    use onlauncher_core::achievements::Achievements;

    /// The third part on a wide screen, without a window.
    fn part(state: App) -> bevy::app::App {
        let mut app = staged(state);
        app.add_systems(Update, systems());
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
        // Dark text only around the focus, and visible only on the plate.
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
    fn a_new_answer_makes_the_right_cards() {
        let mut app = part(page(Achievements::Known(many()), 0));
        act(&mut app, &[Action::Yours(crate::state::Spot::All)]);
        let mut after = many();
        let mut new = after.pop().unwrap();
        new.unlocked = true;
        new.name = "Fresh".into();
        after.insert(0, new);
        app.world_mut()
            .resource_mut::<App>()
            .receive(Msg::Achievements("steam:7".into(), Achievements::Known(after.clone())));
        run(&mut app, 1.0);
        // Every card matches the list at its index.
        let state = app.world().resource::<App>();
        let list = state.page.yours.list.clone().unwrap();
        let layer = app.world().resource::<Nodes>().yours.list.light;
        let cards: Vec<_> = app.world().get::<Children>(layer).unwrap().iter().collect();
        assert!(cards.len() >= 15);
        for card in cards {
            let Some(crate::input::Click(Action::Yours(crate::state::Spot::Listed(slot)))) = app.world().get(card)
            else {
                panic!("a card without a click")
            };
            let inside =
                app.world().get::<Children>(card).unwrap().iter().flat_map(|part| app.world().get::<Children>(part));
            let words: Vec<_> =
                inside.flatten().filter_map(|part| app.world().get::<Text>(*part)).map(|text| text.0.clone()).collect();
            assert!(words.contains(&after[list.shown[*slot]].name), "{slot}: {words:?}");
        }
    }

    #[test]
    fn another_answer_takes_the_place_of_the_old_one() {
        let mut app = part(page(Achievements::NotSetUp, 0));
        app.world_mut().resource_mut::<App>().receive(Msg::Achievements("steam:7".into(), Achievements::Known(many())));
        run(&mut app, 1.0);
        // The old text is still fading out here, which `parts` would do.
        assert!(words(&mut app).contains(&"All 32".into()));
    }
}
