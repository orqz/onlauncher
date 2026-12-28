//! A column of cards and a panel for the chosen one, as in the settings and the options of a game.
//!
//! From back to front: light text, the white plate, and dark copies that are only visible on the plate.
use super::{
    kit::{Kit, resize},
    list::{COVER, INSET, WORDS},
};
use crate::{
    input::Click,
    motion::{Feel, Spring, stretch},
    parts::{Covered, Icon, Line, Paint, Pose, Press, at, centered, filling, icon, label, panel, plate},
    state::Action,
    theme,
};
use bevy::prelude::*;

pub use super::list::CARD;

const FILL: Color = Color::srgba(0.063, 0.063, 0.078, 0.90);
const CHOSEN: Color = Color::srgba(0.27, 0.27, 0.34, 0.72);
const EDGE: Color = Color::srgba(1.0, 1.0, 1.0, 0.01);

pub struct Card {
    pub light: Entity,
    pub dark: Entity,
    tile: Entity,
    sign: Entity,
    edge: Entity,
    here: Spring,
}

pub struct Parts {
    pub cards: Vec<Card>,
    pub panel: Entity,
    pub dark_panel: Entity,
    pub plate: Entity,
}

/// The name and icon of a card, and the action of a click.
pub type Look = (&'static str, Icon, Action);

/// `across` is the left end and the width of the panel.
pub fn spawn(commands: &mut Commands, screen: Entity, looks: &[(Rect, Look)], across: Vec2) -> Parts {
    let place = |place: &Rect| at(place.min.x, place.min.y, place.width(), CARD);
    let round = |radius: f32, node: Node| Node { border_radius: BorderRadius::all(px(radius)), ..node };
    let mut cards = vec![];
    for (area, (name, picture, click)) in looks {
        let back = (round(26.0, place(area)), BackgroundColor(Color::NONE), Paint(FILL));
        let light = commands.spawn((back, Press::default(), Click(*click), ChildOf(screen))).id();
        let [tile, sign] = words(commands, light, area.width(), name, *picture, false);
        let edge = Node { border: px(2).all(), ..round(26.0, filling()) };
        let edge = (edge, BorderColor::all(Color::NONE), Line(EDGE), Pickable::IGNORE, ChildOf(light));
        let edge = commands.spawn(edge).id();
        cards.push(Card { light, dark: light, tile, sign, edge, here: Spring::default() });
    }
    let node = || Node { overflow: Overflow::clip(), ..at(across.x, 0.0, across.y, 0.0) };
    let light_panel = commands.spawn((panel(round(40.0, node())), ChildOf(screen))).id();
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, 0.0), 32.0), ChildOf(screen))).id();
    let dark = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(screen))).id();
    for (card, (area, (name, picture, _))) in cards.iter_mut().zip(looks) {
        card.dark = commands.spawn((place(area), Pose::default(), Pickable::IGNORE, ChildOf(dark))).id();
        words(commands, card.dark, area.width(), name, *picture, true);
    }
    let dark_panel = commands.spawn((node(), Pickable::IGNORE, ChildOf(dark))).id();
    Parts { cards, panel: light_panel, dark_panel, plate }
}

/// Returns the tile and the icon on it.
fn words(commands: &mut Commands, card: Entity, width: f32, name: &str, picture: Icon, dark: bool) -> [Entity; 2] {
    let (ink, faint, weight) = if dark { (theme::DARK, 0.2, 700) } else { (theme::WHITE, 0.02, 600) };
    let tile = Node { border_radius: BorderRadius::all(px(16)), ..centered(at(INSET, INSET, COVER.x, COVER.y)) };
    let paint = (BackgroundColor(Color::NONE), Paint(ink.with_alpha(faint)));
    let tile = commands.spawn((tile, paint, Pickable::IGNORE, ChildOf(card))).id();
    let sign = commands.spawn((icon(picture, 36.0, ink), ChildOf(tile))).id();
    let room = width - WORDS - 17.0;
    let column = Node { justify_content: JustifyContent::FlexStart, ..centered(at(WORDS, 0.0, room, CARD)) };
    // The measured width is rather too wide, so names that just fit get a little more room.
    let name = (label(name, 25.0, weight, ink), theme::Within(room + 1.0));
    commands.spawn((column, Pickable::IGNORE, ChildOf(card))).with_child(name);
    [tile, sign]
}

impl Parts {
    /// The card that is chosen at the start.
    pub fn begin(&mut self, chosen: usize) {
        self.cards[chosen].here = Spring::rest(1.0);
    }

    pub fn choose(&mut self, kit: &mut Kit, lines: &mut Query<&mut Line>, chosen: usize) {
        for (index, card) in self.cards.iter_mut().enumerate() {
            card.here.follow((index == chosen) as u8 as f32, Feel::QUICK, kit.dt());
            let here = card.here.at.clamp(0.0, 1.0);
            kit.paint(card.light, FILL.mix(&CHOSEN, here));
            kit.paint(card.tile, theme::WHITE.with_alpha(0.02 + 0.98 * here));
            kit.paint(card.sign, theme::WHITE.mix(&theme::DARK, here));
            if let Ok(mut line) = lines.get_mut(card.edge) {
                line.set_if_neq(Line(EDGE.mix(&theme::WHITE, here)));
            }
        }
    }

    /// The panel is as high as its content. `springs` are its top and height.
    pub fn stretch(&self, kit: &Kit, nodes: &mut Query<&mut Node>, springs: &mut [Spring; 2], goal: Rect) {
        for (spring, goal) in springs.iter_mut().zip([goal.min.y, goal.height()]) {
            spring.follow(goal, kit.still.feel(Feel::NORMAL), kit.dt());
        }
        let [top, height] = springs.map(|spring| px(spring.at));
        for part in [self.panel, self.dark_panel] {
            if let Ok(mut node) = nodes.get_mut(part)
                && (node.top != top || node.height != height)
            {
                (node.top, node.height) = (top, height);
            }
        }
    }

    /// `give` is how far the plate shrinks for a press.
    pub fn follow(
        &self,
        kit: &mut Kit,
        nodes: &mut Query<&mut Node>,
        springs: &mut [Spring; 4],
        goal: Rect,
        unit: f32,
        give: f32,
    ) {
        let goals = [goal.min.x, goal.min.y, goal.width(), goal.height()];
        if springs[2].at == 0.0 {
            *springs = goals.map(Spring::rest);
        }
        for (spring, goal) in springs.iter_mut().zip(goals) {
            spring.follow(goal, kit.still.feel(Feel::QUICK), kit.dt());
        }
        let [x, y, width, height] = springs.map(|spring| spring.at);
        resize(nodes, self.plate, Vec2::new(width, height));
        let at = Vec2::new(x, y);
        let rest = springs.iter().all(|spring| spring.speed() == 0.0);
        let at = if rest { (at * unit).round() / unit } else { at };
        kit.put(self.plate, at, stretch(springs[1].speed()) * give);
    }
}

/// Shrinks a pressed part in both copies, together with the plate. Returns by how much.
pub fn press(kit: &mut Kit, [light, dark]: [Entity; 2], tapped: bool) -> f32 {
    if tapped {
        kit.tap(light);
    }
    let press = kit.press(light);
    kit.follow_press(dark, press);
    press
}
