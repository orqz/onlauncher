//! A list of cards and the white plate that moves through it, as on the home screen.
//!
//! A card has layers, from back to front: the glass, the light text, and the top with the dark text. The plate is
//! between the last two, so it hides the light text and shows the dark one exactly where it is.
use super::kit::Kit;
use crate::{
    input::Click,
    motion::{Feel, Spring, smooth, snap, stretch},
    parts::{Covered, Cut, Fit, Paint, Pose, Press, at, centered, filling, label, picture, plate, tag},
    state::Action,
    theme,
};
use bevy::prelude::*;
use std::{f32::consts::PI, ops::Range};

pub const CARD: f32 = 116.0;
pub const GAP: f32 = 14.0;
pub const PITCH: f32 = CARD + GAP;
/// How far the selected card stands out to the left.
pub const OUT: f32 = 36.0;
/// From the edge of a card to its cover.
pub const INSET: f32 = 12.0;
pub const COVER: Vec2 = Vec2::new(76.0, 92.0);
/// Left edge of the text of a card, and the space at its end.
pub const WORDS: f32 = INSET + COVER.x + 20.0;
pub const END: f32 = 20.0;

pub const fn height(rows: usize) -> f32 {
    rows as f32 * PITCH - GAP
}

/// The position of the plate and of the list, counted in rows.
#[derive(Default)]
pub struct Travel {
    pub plate: Spring,
    pub scroll: Spring,
    pub goal: f32,
    pub selected: usize,
}

impl Travel {
    pub fn rest(selected: usize, goal: f32) -> Self {
        Self { plate: Spring::rest(selected as f32), scroll: Spring::rest(goal), goal, selected }
    }

    /// Returns the direction when another card was selected.
    pub fn select(&mut self, selected: usize) -> Option<Vec2> {
        let way = if selected > self.selected { 1.0 } else { -1.0 };
        (std::mem::replace(&mut self.selected, selected) != selected).then_some(Vec2::new(0.0, way))
    }

    /// Moves towards the selected card. `lean` is how far a held stick already moves it to the next one.
    pub fn follow(&mut self, kit: &Kit, lean: f32, count: usize, rows: usize) {
        let target = (self.selected as f32 + lean).clamp(0.0, count.saturating_sub(1) as f32);
        self.goal = scrolled(target, self.goal, count, rows);
        // A far jump starts close to its target instead of passing every card.
        let near = rows as f32 + 2.0;
        self.plate.at = self.plate.at.clamp(target - near, target + near);
        self.plate.follow(target, kit.still.feel(Feel::QUICK), kit.dt());
        self.scroll.at = self.scroll.at.clamp(self.goal - near, self.goal + near);
        self.scroll.follow(self.goal, kit.still.feel(Feel::from(17.0)), kit.dt());
    }

    /// The visible cards, and one more at each end.
    pub fn near(&self, count: usize, rows: usize) -> Range<usize> {
        let first = (self.scroll.at.floor() - 1.0).max(0.0) as usize;
        first..(self.scroll.at.ceil().max(0.0) as usize + rows + 1).min(count)
    }

    /// Cards make room for the plate: the one below it slides out, and the others move up or down a little.
    pub fn place(&self, index: usize, shift: f32, unit: f32) -> Vec2 {
        let from_plate = (index as f32 - self.plate.at).clamp(-1.0, 1.0);
        let under = smooth(1.0 - from_plate.abs());
        let y = shift + (index as f32 - self.scroll.at) * PITCH;
        Vec2::new(-OUT * under, snap(y, unit) + 7.0 * (from_plate * PI).sin())
    }

    /// Height and stretch of the plate.
    pub fn plate(&self, shift: f32, unit: f32) -> (f32, Vec2) {
        let speed = (self.plate.speed() - self.scroll.speed()) * PITCH;
        (snap(shift + (self.plate.at - self.scroll.at) * PITCH, unit), stretch(speed))
    }
}

/// The first visible row. The selected one is never at the very end unless the list ends there.
pub fn scrolled(selected: f32, now: f32, count: usize, rows: usize) -> f32 {
    let most = count.saturating_sub(rows) as f32;
    now.clamp(selected - (rows as f32 - 2.0), selected - 1.0).clamp(0.0, most)
}

/// Text fades out before the card passes the end of the list. The glass fades in the shader.
pub fn seen(y: f32, rows: usize) -> f32 {
    let beyond = (-y).max(y + CARD - height(rows)).max(0.0);
    (1.0 - (beyond - 8.0).max(0.0) / 70.0).clamp(0.0, 1.0)
}

/// The three layers and the plate.
pub fn layers(commands: &mut Commands, root: Entity, width: f32, rows: usize) -> ([Entity; 3], Entity) {
    let mut layer = || commands.spawn((at(0.0, 0.0, width, height(rows)), Pickable::IGNORE, ChildOf(root))).id();
    let (glass, light) = (layer(), layer());
    let plate = commands.spawn((plate(at(0.0, 0.0, width + OUT, CARD), 26.0), ChildOf(root))).id();
    let top = commands.spawn((at(0.0, 0.0, width, height(rows)), Pickable::IGNORE, ChildOf(root))).id();
    ([glass, light, top], plate)
}

pub fn node(width: f32) -> Node {
    Node { border_radius: BorderRadius::all(px(26)), ..at(0.0, 0.0, width, CARD) }
}

#[derive(Clone, Copy)]
pub struct Card {
    pub glass: Entity,
    pub light: Entity,
    pub top: Entity,
    /// Contains the dark text.
    pub dark: Entity,
}

impl Card {
    pub fn new(
        commands: &mut Commands,
        glass: impl Bundle,
        layers: [Entity; 3],
        plate: Entity,
        width: f32,
        index: usize,
    ) -> Self {
        let card = || at(0.0, 0.0, width, CARD);
        let glass = commands.spawn((glass, ChildOf(layers[0]))).id();
        let light = commands.spawn((card(), Pose::default(), Pickable::IGNORE, ChildOf(layers[1]))).id();
        let top = commands.spawn((card(), Press::default(), Click(Action::Pick(index)), ChildOf(layers[2]))).id();
        let clip = Node { overflow: Overflow::clip(), ..filling() };
        let dark = commands.spawn((clip, Covered(plate), Pickable::IGNORE, ChildOf(top))).id();
        Self { glass, light, top, dark }
    }

    /// The text of the selected card shrinks together with the plate, by `size`.
    pub fn put(&self, kit: &mut Kit, place: Vec2, size: f32) {
        kit.put(self.top, place, Vec2::splat(size));
        let press = kit.press(self.top);
        for part in [self.glass, self.light] {
            kit.put(part, place, Vec2::splat(size * press));
        }
    }

    pub fn fade(&self, kit: &mut Kit, seen: f32) {
        kit.fade(self.light, seen);
        kit.fade(self.top, seen);
    }

    pub fn despawn(&self, commands: &mut Commands) {
        for part in [self.glass, self.light, self.top] {
            commands.entity(part).despawn();
        }
    }
}

/// The picture of a game, and a frame around it with the first letter for games without one.
pub fn cover(commands: &mut Commands, card: Card, title: &str) -> [Entity; 2] {
    let round = || BorderRadius::all(px(16));
    let place = Node { border_radius: round(), ..centered(at(INSET, INSET, COVER.x, COVER.y)) };
    let letter: String = title.chars().take(1).flat_map(char::to_uppercase).collect();
    let node = Node { border_radius: round(), ..filling() };
    let cover = commands.spawn(picture(None, 200, Fit::Cover(COVER.x / COVER.y), node)).id();
    let paint = (BackgroundColor(Color::NONE), Paint(theme::tint(title)));
    let frame = commands
        .spawn((place, paint, Pickable::IGNORE, ChildOf(card.top)))
        .with_child(label(letter, 34.0, 700, theme::SOFT))
        .add_child(cover)
        .id();
    [cover, frame]
}

/// The title of a card in both copies, below a tag if there is one. Returns the parents of the tags.
pub fn words(commands: &mut Commands, card: Card, width: f32, title: &str, words: Option<&str>) -> [Entity; 2] {
    let title = crate::words::name(title);
    [(card.light, false), (card.dark, true)].map(|(parent, dark)| {
        let column = Node {
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            row_gap: px(6),
            overflow: Overflow::clip(),
            ..at(WORDS, 0.0, width - WORDS - END, CARD)
        };
        let column = commands.spawn((column, Pickable::IGNORE, ChildOf(parent))).id();
        // Takes no space until there is a tag.
        let display = if words.is_some() { Display::Flex } else { Display::None };
        let head = Node { display, flex_shrink: 0.0, ..default() };
        let head = commands.spawn((head, Pickable::IGNORE, ChildOf(column))).id();
        put_tag(commands, head, words, dark);
        commands.spawn((name(&title, dark), ChildOf(column)));
        head
    })
}

pub fn name(title: &str, dark: bool) -> impl Bundle {
    // Dark letters on white look thinner than white ones on dark.
    let (color, weight) = if dark { (theme::DARK, 700) } else { (theme::WHITE, 600) };
    (label(title, 25.0, weight, color), Cut::new(title))
}

/// Replaces the tag of a card and returns the new one.
pub fn put_tag(commands: &mut Commands, head: Entity, words: Option<&str>, dark: bool) -> Option<Entity> {
    commands.entity(head).despawn_related::<Children>();
    let (color, outline) = if dark { (theme::DARK, theme::OUTLINE_DARK) } else { (theme::SOFT, theme::OUTLINE_SOFT) };
    Some(commands.spawn((tag(words?, 17.0, color, outline), ChildOf(head))).id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_scrolls_only_when_it_has_to() {
        let cases = [
            (5.0, 0.0, 6, 0.0),
            (4.0, 0.0, 20, 0.0),
            (5.0, 0.0, 20, 1.0),
            (4.0, 3.0, 20, 3.0),
            (3.0, 3.0, 20, 2.0),
            (0.0, 3.0, 20, 0.0),
            (19.0, 0.0, 20, 14.0),
            (0.0, 0.0, 0, 0.0),
        ];
        for (selected, now, count, goal) in cases {
            assert_eq!(scrolled(selected, now, count, 6), goal, "{selected} of {count}");
        }
    }
}
