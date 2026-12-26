//! Current offers from many stores, as a grid of pictures.
use super::{
    BOTTOM, Draw, Screen, TOP,
    parts::{Cut, Spring},
};
use crate::{
    art::Art,
    input::Click,
    state::{Action, App, DEAL_COLUMNS},
    theme::{self, text},
    worker::Worker,
};
use bevy::{platform::collections::HashMap, prelude::*, text::Strikethrough};
use onlauncher_core::Deal;

const GAP: f32 = 40.0;
/// Title, prices and store below a picture.
const CAPTION: f32 = 114.0;
/// Room for the selected picture to grow into.
const MARGIN: f32 = 16.0;
/// Width to height of store header art.
const SHAPE: f32 = 460.0 / 215.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, (draw, animate).chain().in_set(Draw));
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Status {
    #[default]
    Hidden,
    Loading,
    Failed,
    Empty,
    Ready,
}

/// Measurements in layout units.
#[derive(Clone, Copy, PartialEq, Default)]
struct Grid {
    card: f32,
    picture: f32,
    row: f32,
    view: f32,
}

impl Grid {
    fn new(width: f32, height: f32) -> Self {
        let columns = DEAL_COLUMNS as f32;
        let card = ((width - 2.0 * theme::EDGE - (columns - 1.0) * GAP) / columns).floor();
        let picture = (card / SHAPE).round();
        Self { card, picture, row: picture + CAPTION + GAP, view: height - TOP - BOTTOM }
    }

    /// Whole rows only, so the top one is never cut in half at rest.
    fn scroll(&self, selected: usize, count: usize) -> f32 {
        let fit = ((self.view + GAP) / self.row).floor().max(1.0) as usize;
        let last = count.div_ceil(DEAL_COLUMNS).saturating_sub(fit);
        (selected / DEAL_COLUMNS).min(last) as f32 * self.row
    }

    /// How much of a row is in view, from 0 to 1.
    fn visible(&self, row: usize, scroll: f32) -> f32 {
        let top = row as f32 * self.row - scroll;
        let height = self.row - GAP;
        (((top + height).min(self.view) - top.max(0.0)) / height).clamp(0.0, 1.0)
    }
}

#[derive(Component)]
struct Card {
    index: usize,
    picture: Entity,
    tint: Entity,
    texts: Vec<(Entity, Color)>,
    lit: f32,
    loaded: f32,
    age: f32,
    /// What was last drawn, to leave resting cards alone.
    drawn: [f32; 3],
}

#[derive(Default)]
struct Shown {
    status: Status,
    grid: Grid,
    content: Option<Entity>,
    cards: HashMap<usize, Entity>,
    scroll: Spring,
}

// Bevy hands a system everything it needs as arguments.
#[allow(clippy::too_many_arguments)]
fn draw(
    app: Res<App>,
    time: Res<Time>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(Entity, &Screen)>,
    mut transforms: Query<&mut UiTransform>,
    mut commands: Commands,
    mut shown: Local<Shown>,
) {
    let status = match &app.deals {
        _ if Screen::of(&app) != Screen::Deals => Status::Hidden,
        None => Status::Loading,
        Some(Err(_)) => Status::Failed,
        Some(Ok(deals)) if deals.is_empty() => Status::Empty,
        Some(Ok(_)) => Status::Ready,
    };
    let grid = Grid::new(window.width() / scale.0, window.height() / scale.0);
    let entering = status != shown.status;
    if entering || (status != Status::Hidden && grid != shown.grid) {
        let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
        commands.entity(root).despawn_related::<Children>();
        *shown = Shown { status, grid, ..default() };
        match status {
            Status::Hidden => {}
            Status::Loading => {
                message(&mut commands, root, "Looking for deals", "This takes a few seconds the first time.")
            }
            Status::Failed => {
                let reason = app.deals.as_ref().and_then(|d| d.as_ref().err()).map_or("", String::as_str);
                message(&mut commands, root, "Couldn't load deals", reason);
            }
            Status::Empty => message(&mut commands, root, "No deals right now", "Check back later."),
            Status::Ready => {
                let view = Node {
                    position_type: PositionType::Absolute,
                    top: px(TOP - MARGIN),
                    width: percent(100),
                    height: px(grid.view + MARGIN),
                    overflow: Overflow::clip(),
                    ..default()
                };
                let content = (
                    Node { position_type: PositionType::Absolute, left: px(theme::EDGE), top: px(MARGIN), ..default() },
                    UiTransform::default(),
                    Pickable::IGNORE,
                );
                let content = commands.spawn(content).id();
                commands.spawn((view, Pickable::IGNORE, ChildOf(root))).add_child(content);
                shown.content = Some(content);
                shown.scroll = Spring::rest(grid.scroll(app.deal, app.deals.iter().flatten().flatten().count()));
            }
        }
    }
    let (Some(content), Some(Ok(deals))) = (shown.content, &app.deals) else { return };

    shown.scroll.follow(grid.scroll(app.deal, deals.len()), 15.0, time.delta_secs().min(0.05));
    let scroll = shown.scroll.at;
    if let Ok(mut transform) = transforms.get_mut(content) {
        transform.set_if_neq(UiTransform::from_translation(Val2::px(0.0, -scroll)));
    }

    // One row more than can be seen, so pictures are ready before they scroll in.
    let first = (scroll / grid.row).floor() as usize;
    let rows = first.saturating_sub(1)..=first + (grid.view / grid.row).ceil() as usize + 1;
    shown.cards.retain(|index, card| {
        let keep = rows.contains(&(index / DEAL_COLUMNS));
        if !keep {
            commands.entity(*card).despawn();
        }
        keep
    });
    for (index, deal) in deals.iter().enumerate().filter(|(i, _)| rows.contains(&(i / DEAL_COLUMNS))) {
        if !shown.cards.contains_key(&index) {
            let order = index - (first * DEAL_COLUMNS).min(index);
            let age = if entering { order as f32 * -0.03 } else { 1.0 };
            let card = card(&mut commands, content, deal, index, &grid, age);
            shown.cards.insert(index, card);
        }
    }
}

fn message(commands: &mut Commands, root: Entity, title: &str, detail: &str) {
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(theme::EDGE),
        top: px(TOP + 20.0),
        width: px(900),
        flex_direction: FlexDirection::Column,
        row_gap: px(12),
        ..default()
    };
    commands.spawn((node, Pickable::IGNORE, ChildOf(root))).with_children(|column| {
        for (order, line) in
            [text(title, 60.0, 700, theme::PAPER), text(detail, 28.0, 450, theme::MUTED)].into_iter().enumerate()
        {
            column.spawn((line, UiTransform::default(), theme::Reveal::new(order, Vec2::new(0.0, 18.0))));
        }
    });
}

fn price(value: f32) -> String {
    if value <= 0.0 { "Free".into() } else { format!("${value:.2}") }
}

fn card(commands: &mut Commands, content: Entity, deal: &Deal, index: usize, grid: &Grid, age: f32) -> Entity {
    let (row, column) = (index / DEAL_COLUMNS, index % DEAL_COLUMNS);
    let filled = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    let rounded = |node: Node| Node { border_radius: BorderRadius::all(px(6)), ..node };
    let tint = commands
        .spawn((
            rounded(Node { width: percent(100), height: px(grid.picture), flex_shrink: 0.0, ..default() }),
            BackgroundColor(Color::NONE),
            UiTransform::default(),
            Pickable::IGNORE,
        ))
        .id();
    let picture = commands
        .spawn((
            rounded(filled),
            ImageNode::default().with_mode(NodeImageMode::Stretch),
            Pickable::IGNORE,
            ChildOf(tint),
        ))
        .id();

    let mut texts = vec![];
    let mut write = |commands: &mut Commands, parent: Entity, value: String, size: f32, weight: u16, color: Color| {
        let id = commands.spawn((text(value, size, weight, color.with_alpha(0.0)), ChildOf(parent))).id();
        texts.push((id, color));
        id
    };
    let line = |commands: &mut Commands, height: f32| {
        let node = Node {
            width: percent(100),
            height: px(height),
            column_gap: px(12),
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..default()
        };
        commands.spawn((node, Pickable::IGNORE)).id()
    };

    let title = line(commands, 40.0);
    let name = write(commands, title, deal.title.clone(), 26.0, 600, theme::PAPER);
    commands.entity(name).insert(Cut::new(&deal.title));

    let prices = line(commands, 34.0);
    write(commands, prices, price(deal.price), 26.0, 700, theme::PAPER);
    if deal.savings_percent > 0 {
        let old = write(commands, prices, price(deal.normal_price), 21.0, 450, theme::MUTED);
        commands.entity(old).insert(Strikethrough);
        write(commands, prices, format!("{}% off", deal.savings_percent), 21.0, 600, theme::GOOD);
    }

    let origin = line(commands, 30.0);
    let store = commands
        .spawn((
            Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), overflow: Overflow::clip(), ..default() },
            Pickable::IGNORE,
            ChildOf(origin),
        ))
        .id();
    let name = write(commands, store, deal.store.clone(), 21.0, 450, theme::MUTED);
    commands.entity(name).insert(Cut::new(&deal.store));
    if let Some(score) = deal.metacritic {
        write(commands, origin, "Metacritic".into(), 21.0, 450, theme::MUTED);
        write(commands, origin, score.to_string(), 21.0, 700, theme::score_color(score));
    }

    let space = commands.spawn((Node { height: px(10), flex_shrink: 0.0, ..default() }, Pickable::IGNORE)).id();
    commands
        .spawn((
            Card { index, picture, tint, texts, lit: 0.0, loaded: 0.0, age, drawn: [-1.0; 3] },
            Click(Action::Pick(index)),
            Node {
                position_type: PositionType::Absolute,
                left: px(column as f32 * (grid.card + GAP)),
                top: px(row as f32 * grid.row),
                width: px(grid.card),
                height: px(grid.picture + CAPTION),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            UiTransform::default(),
            ChildOf(content),
        ))
        .add_children(&[tint, space, title, prices, origin])
        .id()
}

#[allow(clippy::too_many_arguments)]
fn animate(
    app: Res<App>,
    time: Res<Time>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    mut art: ResMut<Art>,
    mut cards: Query<(&mut Card, &ChildOf)>,
    mut transforms: Query<&mut UiTransform>,
    mut pictures: Query<&mut ImageNode>,
    mut tints: Query<&mut BackgroundColor>,
    mut colors: Query<&mut TextColor>,
) {
    let Some(Ok(deals)) = &app.deals else { return };
    let grid = Grid::new(window.width() / scale.0, window.height() / scale.0);
    let dt = time.delta_secs().min(0.05);
    for (mut card, parent) in &mut cards {
        let Some(deal) = deals.get(card.index) else { continue };
        let scroll = match transforms.get(parent.parent()).map(|t| t.translation.y) {
            Ok(Val::Px(y)) => -y,
            _ => 0.0,
        };
        let selected = card.index == app.deal;
        card.lit = theme::approach(card.lit, selected as u8 as f32, 14.0, dt);
        card.age += dt;

        let Ok(mut picture) = pictures.get_mut(card.picture) else { continue };
        // Asked for on every frame, which also keeps it from being dropped while on screen.
        if let Some(image) = deal.image.as_ref().and_then(|path| art.get(path, 920, &worker)) {
            if picture.image != image
                && let Some(size) = images.get(&image).map(|i| i.size_f32())
            {
                picture.image = image;
                picture.rect = Some(crop(size, grid.card / grid.picture));
            }
            if picture.rect.is_some() {
                card.loaded = theme::approach(card.loaded, 1.0, 9.0, dt);
            }
        }

        let entered = 1.0 - (1.0 - (card.age / 0.4).clamp(0.0, 1.0)).powi(4);
        let alpha = entered * grid.visible(card.index / DEAL_COLUMNS, scroll);
        let now = [card.lit, card.loaded, alpha];
        if card.drawn == now {
            continue;
        }
        card.drawn = now;
        let light = 0.5 + 0.5 * card.lit;
        picture.color = Color::linear_rgba(light, light, light, alpha * card.loaded);
        if let Ok(mut tint) = tints.get_mut(card.tint) {
            let shade = theme::INK.mix(&theme::tint(&deal.title), 0.35 + 0.5 * card.lit);
            // Gone once covered, or it would show as a rim around the rounded corners.
            tint.0 = shade.with_alpha(if card.loaded >= 1.0 { 0.0 } else { alpha });
        }
        if let Ok(mut transform) = transforms.get_mut(card.tint) {
            transform.translation = Val2::px(0.0, 26.0 * (1.0 - entered));
            transform.scale = Vec2::splat(1.0 + 0.05 * card.lit);
        }
        for (id, full) in &card.texts {
            if let Ok(mut color) = colors.get_mut(*id) {
                color.0 = full.with_alpha(alpha * (0.72 + 0.28 * card.lit));
            }
        }
    }
}

/// The largest centred part of a picture that has the wanted shape.
fn crop(size: Vec2, shape: f32) -> Rect {
    let part = Vec2::new(size.x.min(size.y * shape), size.y.min(size.x / shape));
    Rect::from_center_size(size / 2.0, part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_without_stretching() {
        assert_eq!(crop(Vec2::new(400.0, 100.0), 2.0), Rect::new(100.0, 0.0, 300.0, 100.0));
        assert_eq!(crop(Vec2::new(200.0, 200.0), 2.0), Rect::new(0.0, 50.0, 200.0, 150.0));
    }

    #[test]
    fn the_selected_row_is_always_in_full_view() {
        for (width, height) in [(1920.0, 1080.0), (2580.0, 1080.0), (1500.0, 1125.0)] {
            let grid = Grid::new(width, height);
            for selected in 0..58 {
                assert_eq!(grid.visible(selected / DEAL_COLUMNS, grid.scroll(selected, 58)), 1.0);
            }
        }
    }

    #[test]
    fn draws_only_what_is_near() {
        use crate::{
            state::Tab,
            views::parts::tests::{run, stage},
        };
        let deal = Deal { title: "Cake".into(), normal_price: 9.99, savings_percent: 50, ..default() };
        let state = App { tab: Tab::Deals, deals: Some(Ok(vec![deal; 58])), ..default() };
        let mut app = stage(state, Screen::Deals);
        plugin(&mut app);
        let cards = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            let mut cards: Vec<_> = world.query::<&Card>().iter(world).map(|c| (c.index, c.lit, c.drawn[2])).collect();
            cards.sort_by_key(|c| c.0);
            cards
        };
        run(&mut app, 2.0);
        let top = cards(&mut app);
        assert!(top.len() < 24 && top[0] == (0, 1.0, 1.0) && top[1] == (1, 0.0, 1.0));

        let mut state = app.world_mut().resource_mut::<App>();
        state.deal = 57;
        state.touch();
        run(&mut app, 2.0);
        let end = cards(&mut app);
        assert!(end.len() < 24 && end.last() == Some(&(57, 1.0, 1.0)));

        app.world_mut().resource_mut::<App>().tab = Tab::Library;
        run(&mut app, 0.1);
        assert!(cards(&mut app).is_empty());
    }
}
