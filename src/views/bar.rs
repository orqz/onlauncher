//! A dark pill with several words and the white plate on one of them, as above the games, the deals and the
//! achievements.
use super::kit::Kit;
use crate::{
    input::Click,
    motion::{Feel, Spring, snap, stretch},
    parts::{Covered, Flow, Icon, Inside, Paint, Pose, Press, at, centered, dark_pill, icon, label, pill, plate},
    state::Action,
    theme,
};
use bevy::prelude::*;

pub const HEIGHT: f32 = 76.0;
/// Between the pill and the buttons next to it.
pub const GAP: f32 = 16.0;
/// Width of the profile at the right end of the screen.
pub const PROFILE: f32 = 356.0;
const PADDING: f32 = 6.0;
pub const INNER: f32 = HEIGHT - 2.0 * PADDING;
/// The thin line between two groups, with the space around it.
const LINE: f32 = 26.0;
const ABOVE: Vec2 = Vec2::new(0.0, -150.0);

#[derive(Clone, PartialEq)]
pub struct Word {
    pub name: String,
    pub count: Option<usize>,
    /// The first of a group, so it has a line before it.
    pub apart: bool,
    pub click: Option<Action>,
}

struct Parts {
    pill: Entity,
    /// The content of the pill, which scrolls when there is not enough room.
    inner: Entity,
    plate: Entity,
    words: Vec<(Entity, bool)>,
}

#[derive(Default)]
pub struct Bar {
    root: Option<Entity>,
    parts: Option<Parts>,
    x: Spring,
    width: Spring,
    scroll: Spring,
    /// The plate has a place that it can move from.
    placed: bool,
}

impl Bar {
    /// An empty row for the pill and the buttons next to it.
    pub fn row(&mut self, kit: &mut Kit, parent: Entity, node: Node) -> Entity {
        self.parts = None;
        if let Some(root) = self.root {
            kit.commands.entity(root).despawn_related::<Children>();
            return root;
        }
        let root = kit.commands.spawn((node, Flow::arrive(0, ABOVE), Pickable::IGNORE, ChildOf(parent))).id();
        *self.root.insert(root)
    }

    pub fn leave(&mut self, kit: &mut Kit) {
        if let Some(root) = std::mem::take(self).root {
            kit.leave(root, 0, ABOVE);
        }
    }

    /// Returns the node that clips the words at the ends of the pill.
    pub fn build(&mut self, commands: &mut Commands, root: Entity, words: &[Word]) -> Entity {
        let node = Node {
            height: px(HEIGHT),
            padding: px(PADDING).all(),
            overflow: Overflow::clip(),
            flex_shrink: 0.0,
            ..default()
        };
        let pill = commands.spawn((dark_pill(node), ChildOf(root))).id();
        let node = Node {
            width: percent(100),
            height: px(INNER),
            overflow: Overflow::clip(),
            border_radius: BorderRadius::MAX,
            ..default()
        };
        let clip = commands.spawn((node, Pickable::IGNORE, ChildOf(pill))).id();
        let inner = commands.spawn((Node::default(), Pickable::IGNORE, ChildOf(clip))).id();
        commands.entity(inner).insert(Pose::at(-self.scroll.at, 0.0));
        let light = layer(commands, inner, words, false);
        // The plate keeps its shape until the new words are measured.
        let plate = commands.spawn((plate(at(0.0, 0.0, self.width.at, INNER), f32::MAX), ChildOf(inner))).id();
        commands.entity(plate).insert(Pose::at(self.x.at, 0.0));
        let dark = Node { width: auto(), ..at(0.0, 0.0, 0.0, INNER) };
        let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(inner))).id();
        layer(commands, dark, words, true);
        let words = light.into_iter().zip(words.iter().map(|word| word.apart)).collect();
        self.parts = Some(Parts { pill, inner, plate, words });
        clip
    }

    /// How wide the pill is.
    pub fn wide(&self, sizes: &Query<&ComputedNode>, unit: f32) -> f32 {
        self.parts.as_ref().map_or(0.0, |parts| measured(sizes, parts.pill, unit))
    }

    /// Moves the plate to the chosen word. `most` is the room for the pill and `size` that of the plate. Returns how
    /// much is hidden beyond both ends, once the words are measured, one frame after they were created.
    pub fn draw(
        &mut self,
        kit: &mut Kit,
        sizes: &Query<&ComputedNode>,
        nodes: &mut Query<&mut Node>,
        unit: f32,
        chosen: usize,
        most: f32,
        size: f32,
    ) -> Option<[f32; 2]> {
        let parts = self.parts.as_ref()?;
        let mut end = 0.0;
        let mut place = None;
        for (index, (word, apart)) in parts.words.iter().enumerate() {
            let width = measured(sizes, *word, unit);
            if width <= 0.0 {
                return None;
            }
            end += if *apart { LINE } else { 0.0 };
            if index == chosen {
                place = Some((end, width));
            }
            end += width;
        }
        let (x, width) = place?;
        let room = end.min(most - 2.0 * PADDING);
        let scroll = snap((x + width / 2.0 - room / 2.0).clamp(0.0, end - room), unit);
        let feel = kit.still.feel(if self.placed { Feel::QUICK } else { Feel::from(f32::INFINITY) });
        self.placed = true;
        let dt = kit.dt();
        self.x.follow(x, feel, dt);
        self.width.follow(width, feel, dt);
        self.scroll.follow(scroll, feel, dt);
        for (part, width) in [(parts.pill, room + 2.0 * PADDING), (parts.plate, self.width.at)] {
            if let Ok(mut node) = nodes.get_mut(part)
                && node.width != px(width)
            {
                node.width = px(width);
            }
        }
        kit.put(parts.plate, Vec2::new(self.x.at, 0.0), stretch(self.x.speed()).yx() * size);
        kit.put(parts.inner, Vec2::new(-self.scroll.at, 0.0), Vec2::ONE);
        Some([self.scroll.at, end - room - self.scroll.at])
    }
}

/// How wide a part is in layout units.
pub fn measured(sizes: &Query<&ComputedNode>, part: Entity, unit: f32) -> f32 {
    sizes.get(part).map_or(0.0, |node| node.size.x) / unit
}

fn layer(commands: &mut Commands, parent: Entity, words: &[Word], dark: bool) -> Vec<Entity> {
    let ink = if dark { theme::DARK } else { theme::MUTED };
    let one = |word: &Word| {
        if word.apart {
            let line = Node { margin: UiRect::axes(px(12), px(18)), width: px(2), height: px(28), ..default() };
            let color = theme::WHITE.with_alpha(if dark { 0.0 } else { 0.15 });
            commands.spawn((pill(Node { flex_shrink: 0.0, ..line }, color), Pickable::IGNORE, ChildOf(parent)));
        }
        let node = Node {
            height: px(INNER),
            padding: px(26).horizontal(),
            column_gap: px(12),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        };
        // Both copies are equally bold, or the letters would not match.
        let mut part = commands.spawn((node, ChildOf(parent)));
        part.with_child(label(word.name.as_str(), 23.0, 600, ink));
        if let Some(count) = word.count {
            part.with_child(label(count.to_string(), 19.0, 600, ink.with_alpha(0.62)));
        }
        if dark {
            part.insert(Pickable::IGNORE);
        } else {
            part.insert(Press::default());
            if let Some(click) = word.click {
                part.insert(Click(click));
            }
        }
        part.id()
    };
    words.iter().map(one).collect()
}

/// A dark button next to the pill: an icon, and a label if there is room for it. See `light`.
pub fn button(
    commands: &mut Commands,
    root: Entity,
    picture: Icon,
    words: &str,
    padding: UiRect,
    click: Action,
) -> Entity {
    let node = Node {
        height: px(HEIGHT),
        min_width: px(HEIGHT),
        padding,
        column_gap: px(14),
        flex_shrink: 0.0,
        ..centered(default())
    };
    let mut button = commands.spawn((dark_pill(node), Press::default(), Click(click), ChildOf(root)));
    button.with_child((icon(picture, 28.0, theme::MUTED), Inside));
    if !words.is_empty() {
        button.with_child((label(words, 23.0, 600, theme::MUTED), Inside));
    }
    button.id()
}

/// Fills such a button from 0 to 1. `rest` is the colour of its content when it is not in focus.
pub fn light(kit: &mut Kit, inside: &Query<(), With<Inside>>, button: Entity, light: f32, rest: Color) {
    let light = light.clamp(0.0, 1.0);
    kit.paint(button, theme::PILL.mix(&theme::WHITE, light));
    for part in kit.children.iter_descendants(button).filter(|part| inside.contains(*part)) {
        if let Ok(mut paint) = kit.paints.get_mut(part) {
            paint.set_if_neq(Paint(rest.mix(&theme::DARK, light)));
        }
    }
}
