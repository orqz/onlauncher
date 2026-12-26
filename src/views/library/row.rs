//! The row of covers. It slides under a fixed place near the left edge.
use super::{LARGE, ROW_BOTTOM, SMALL, returned, step, words};
use crate::{
    art::Art,
    backdrop::Boot,
    input::Click,
    state::{Action, App},
    theme::{self, approach, text},
    worker::Worker,
};
use bevy::{platform::collections::HashMap, prelude::*};
use onlauncher_core::Game;

const GAP: f32 = 18.0;
/// Covers kept ready beyond the edges of the screen.
const SPARE: usize = 2;
const COVER_PIXELS: u32 = 400;
/// Unselected covers are drawn a little darker.
const SHADED: f32 = 0.74;
const WAITING: Color = Color::srgb(0.10, 0.145, 0.165);

#[derive(Component)]
pub struct Row;

#[derive(Component)]
pub struct Card {
    index: usize,
    /// Where it was last drawn.
    x: f32,
    /// Distance still to travel after the row was rearranged.
    slip: f32,
    /// 0 is gone, 1 is fully here.
    presence: f32,
    leaving: bool,
    /// 0 for a small cover, 1 for the selected one.
    large: f32,
    picture: Entity,
    picture_alpha: f32,
    label: Option<Entity>,
}

/// Position in the row, as a card index with a fraction.
#[derive(Default)]
pub struct Slide {
    at: f32,
    speed: f32,
}

impl Slide {
    fn step(&mut self, target: f32, dt: f32) {
        const STIFFNESS: f32 = 230.0;
        const DAMPING: f32 = 26.0;
        // A far jump starts close by instead of racing past hundreds of covers.
        self.at = self.at.clamp(target - 9.0, target + 9.0);
        let steps = (dt * 480.0).ceil().max(1.0);
        let dt = dt / steps;
        for _ in 0..steps as u32 {
            self.speed += ((target - self.at) * STIFFNESS - self.speed * DAMPING) * dt;
            self.at += self.speed * dt;
        }
        if (target - self.at).abs() < 0.0004 && self.speed.abs() < 0.004 {
            *self = Self { at: target, speed: 0.0 };
        }
    }
}

#[derive(Default)]
pub struct Memory {
    slide: Slide,
    cards: HashMap<String, Entity>,
    order: Vec<usize>,
    games: usize,
    last_frame: f32,
    /// 1 once the row has risen into place.
    risen: f32,
}

pub fn spawn(root: &mut ChildSpawnerCommands) {
    root.spawn((
        Row,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            bottom: px(ROW_BOTTOM),
            width: percent(100),
            height: px(LARGE.y),
            ..default()
        },
        UiTransform::default(),
        Pickable::IGNORE,
    ));
}

/// Left edge and size (0 small, 1 large) of a card, `d` places from the selected spot.
fn place(d: f32) -> (f32, f32) {
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let x = theme::EDGE + d * (SMALL.x + GAP) + (LARGE.x - SMALL.x) * smooth(d.clamp(0.0, 1.0));
    (x, smooth(1.0 - d.abs().min(1.0)))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update(
    time: Res<Time>,
    boot: Res<Boot>,
    app: Res<App>,
    worker: Res<Worker>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut art: ResMut<Art>,
    row: Single<(Entity, &mut UiTransform), (With<Row>, Without<Card>)>,
    mut cards: Query<(Entity, &mut Card, &mut UiTransform, &mut BackgroundColor, &mut Click)>,
    mut pictures: Query<&mut ImageNode>,
    mut labels: Query<&mut TextColor>,
    children: Query<&Children>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = step(&time, &boot);
    let memory = &mut *memory;
    let (row, mut row_transform) = row.into_inner();
    if returned(&time, &mut memory.last_frame) {
        memory.risen = 0.0;
        memory.slide = Slide { at: app.selected as f32, speed: 0.0 };
    }
    memory.risen = approach(memory.risen, 1.0, 11.0, dt);
    row_transform.set_if_neq(UiTransform::from_translation(Val2::px(0.0, 36.0 * (1.0 - memory.risen))));

    // After a filter or a new scan every card slides from where it was to its new place.
    if memory.order != app.shown || memory.games != app.games.len() {
        memory.order.clone_from(&app.shown);
        memory.games = app.games.len();
        memory.slide = Slide { at: app.selected as f32, speed: 0.0 };
    }
    memory.slide.step(app.selected as f32, dt);
    let at = memory.slide.at;

    let across = (window.width() / scale.0 / (SMALL.x + GAP)).ceil() as usize;
    let first = (at.floor().max(0.0) as usize).saturating_sub(SPARE);
    let last = (at.max(0.0) as usize + across + SPARE).min(app.shown.len());
    let mut wanted: HashMap<&str, usize> = default();
    for index in first..last {
        wanted.insert(&app.games[app.shown[index]].id, index);
    }

    for (&id, &index) in &wanted {
        if !memory.cards.contains_key(id) {
            let game = &app.games[app.shown[index]];
            // The first covers come in one after another; later ones are off screen anyway.
            let delay = if memory.cards.is_empty() { (index - first) as f32 * 0.25 } else { 0.0 };
            memory.cards.insert(id.into(), card(&mut commands, row, game, index, -delay));
        }
    }
    memory.cards.retain(|id, entity| {
        let stays = wanted.contains_key(id.as_str());
        if !stays && let Ok((_, mut card, ..)) = cards.get_mut(*entity) {
            card.leaving = true;
        }
        stays
    });

    for (&id, &index) in &wanted {
        let Some(&entity) = memory.cards.get(id) else { continue };
        let Ok((_, mut card, _, mut background, mut click)) = cards.get_mut(entity) else { continue };
        if card.index != index {
            card.slip = (card.x - place(index as f32 - at).0).clamp(-2600.0, 2600.0);
            card.index = index;
            click.0 = Action::Pick(index);
        }
        let game = &app.games[app.shown[index]];
        let cover = app.cover(game);
        let picture = cover.as_ref().and_then(|path| art.get(path, COVER_PIXELS, &worker));
        if let (Some(picture), Ok(mut image)) = (picture, pictures.get_mut(card.picture))
            && image.image != picture
        {
            image.image = picture;
            card.picture_alpha = 0.0;
        }
        let plain = cover.as_ref().is_none_or(|path| art.failed(path));
        if plain && card.label.is_none() {
            card.label = Some(label(&mut commands, entity, card.picture, game));
            background.0 = theme::tint(&game.title);
        }
    }

    for (entity, mut card, mut transform, mut background, _) in &mut cards {
        let speed = if card.leaving { 16.0 } else { 9.0 };
        card.presence = if card.presence < 0.0 {
            (card.presence + dt * 6.0).min(0.0001)
        } else {
            approach(card.presence, if card.leaving { 0.0 } else { 1.0 }, speed, dt)
        };
        if card.leaving && card.presence < 0.02 {
            commands.entity(entity).despawn();
            continue;
        }
        let presence = card.presence.max(0.0);
        card.slip = approach(card.slip, 0.0, 11.0, dt);
        if !card.leaving {
            let (x, large) = place(card.index as f32 - at);
            card.x = x + card.slip;
            card.large = large;
        }
        let large = card.large;
        let size = SMALL.lerp(LARGE, large);
        let rise = 26.0 * (1.0 - presence);
        // Scaling happens around the middle, and every card stands on the same line.
        transform.set_if_neq(UiTransform {
            translation: Val2::px(card.x + (size.x - LARGE.x) / 2.0, (LARGE.y - size.y) / 2.0 + rise),
            scale: size / LARGE,
            ..default()
        });

        let shade = SHADED + (1.0 - SHADED) * large;
        let faded = background.0.with_alpha(presence);
        background.set_if_neq(BackgroundColor(faded));
        if let Ok(mut image) = pictures.get_mut(card.picture) {
            if image.image != Handle::default() && image.image != bevy::image::TRANSPARENT_IMAGE_HANDLE {
                card.picture_alpha = approach(card.picture_alpha, 1.0, 9.0, dt);
            }
            let color = Color::srgba(shade, shade, shade, card.picture_alpha * presence);
            if image.color != color {
                image.color = color;
            }
        }
        for child in card.label.iter().flat_map(|l| children.iter_descendants(*l)) {
            if let Ok(mut color) = labels.get_mut(child) {
                let faded = theme::PAPER.with_alpha(presence * (0.6 + 0.4 * large));
                color.set_if_neq(TextColor(faded));
            }
        }
    }
}

fn filling() -> Node {
    Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() }
}

fn card(commands: &mut Commands, row: Entity, game: &Game, index: usize, presence: f32) -> Entity {
    let round = BorderRadius::all(px(8));
    let picture = commands
        .spawn((
            ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() },
            Node { border_radius: round, ..filling() },
            Pickable::IGNORE,
        ))
        .id();
    let tint = if game.cover.is_some() { WAITING } else { theme::tint(&game.title) };
    commands
        .spawn((
            Card {
                index,
                x: theme::EDGE,
                slip: 0.0,
                presence,
                leaving: false,
                large: 0.0,
                picture,
                picture_alpha: 0.0,
                label: None,
            },
            Click(Action::Pick(index)),
            Node {
                position_type: PositionType::Absolute,
                width: px(LARGE.x),
                height: px(LARGE.y),
                border_radius: round,
                ..default()
            },
            BackgroundColor(tint.with_alpha(0.0)),
            UiTransform::from_scale(Vec2::ZERO),
            ChildOf(row),
        ))
        .add_child(picture)
        .id()
}

/// Title and console, set on the flat colour of a game without a cover.
fn label(commands: &mut Commands, card: Entity, picture: Entity, game: &Game) -> Entity {
    const SIZES: [(f32, usize); 5] = [(42.0, 4), (36.0, 5), (30.0, 6), (26.0, 7), (22.0, 9)];
    let (title, size) = words::fit(&game.title, LARGE.x - 44.0, &SIZES);
    let label = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::axes(px(22), px(24)),
                ..filling()
            },
            Pickable::IGNORE,
        ))
        .with_children(|column| {
            let wrap = TextLayout { linebreak: LineBreak::WordOrCharacter, ..default() };
            column.spawn((text(title, size, 700, theme::PAPER.with_alpha(0.0)), wrap));
            column.spawn(text(&game.platform, 21.0, 500, theme::PAPER.with_alpha(0.0)));
        })
        .id();
    // The picture stays on top, for a cover that is downloaded later.
    commands.entity(card).add_child(label).add_child(picture);
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_never_overlap_while_sliding() {
        for step in 0..=100 {
            let at = step as f32 / 100.0;
            for index in 0..4 {
                let (left, size) = place(index as f32 - at);
                let (next, _) = place(index as f32 + 1.0 - at);
                let gap = next - left - (SMALL.x + (LARGE.x - SMALL.x) * size);
                assert!((gap - GAP).abs() < 0.01, "gap of {gap} at {at}");
            }
        }
    }

    #[test]
    fn slide_is_the_same_at_any_frame_rate() {
        let run = |rate: u32| {
            let mut slide = Slide::default();
            (0..rate / 10).for_each(|_| slide.step(1.0, 1.0 / rate as f32));
            slide.at
        };
        assert!((run(60) - run(180)).abs() < 0.02);
    }
}
