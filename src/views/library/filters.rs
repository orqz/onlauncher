//! The filters at the top right. With many consoles the line slides to keep the current one in view.
use crate::{
    input::Click,
    state::{Action, App},
    theme::{self, approach, text},
    views::changed,
};
use bevy::prelude::*;

const GAP: f32 = 32.0;
/// Keeps clear of the tabs.
const LEFT: f32 = 660.0;

#[derive(Component)]
pub struct Strip;
#[derive(Component)]
pub struct Line;
#[derive(Component)]
pub struct Item(usize);

pub fn spawn(root: &mut ChildSpawnerCommands) {
    root.spawn((
        Strip,
        Node {
            position_type: PositionType::Absolute,
            top: px(50),
            left: px(LEFT),
            right: px(theme::EDGE),
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_child((
        Line,
        Node { column_gap: px(GAP), flex_shrink: 0.0, ..default() },
        UiTransform::default(),
        Pickable::IGNORE,
    ));
}

pub fn list(
    app: Res<App>,
    line: Single<Entity, With<Line>>,
    mut commands: Commands,
    mut seen: Local<u64>,
    mut drawn: Local<Vec<String>>,
    items: Query<(&Item, &Children)>,
    mut words: Query<(&mut TextFont, &mut TextColor)>,
) {
    if !changed(&app, &mut seen) {
        return;
    }
    let names = if app.games.is_empty() { vec![] } else { app.filters() };
    let look = |on: bool| if on { (700, theme::PAPER) } else { (450, theme::MUTED) };
    if *drawn == names {
        for (item, children) in &items {
            let (weight, color) = look(item.0 == app.filter);
            for child in children {
                if let Ok((mut font, mut shown)) = words.get_mut(*child)
                    && font.weight != FontWeight(weight)
                {
                    font.weight = FontWeight(weight);
                    shown.0 = color;
                }
            }
        }
        return;
    }
    commands.entity(*line).despawn_related::<Children>().with_children(|line| {
        for (index, name) in names.iter().enumerate() {
            let (weight, color) = look(index == app.filter);
            line.spawn((
                Item(index),
                Click(Action::Filter(index)),
                Node { padding: UiRect::axes(px(0), px(11)), flex_shrink: 0.0, ..default() },
                Visibility::Hidden,
            ))
            .with_child((text(name, 22.0, weight, color), TextLayout::no_wrap()));
        }
    });
    *drawn = names;
}

pub fn slide(
    time: Res<Time>,
    app: Res<App>,
    strip: Single<&ComputedNode, With<Strip>>,
    line: Single<(&Children, &mut UiTransform), With<Line>>,
    mut items: Query<(&Item, &ComputedNode, &mut Visibility, &Children)>,
    mut colors: Query<&mut TextColor>,
    mut offset: Local<Option<f32>>,
) {
    let (children, mut transform) = line.into_inner();
    let width = |node: &ComputedNode| node.size().x * node.inverse_scale_factor();
    let room = width(&strip);
    let mut end = 0.0;
    let mut middle = 0.0;
    for (item, node, ..) in items.iter_many(children).flatten() {
        // Not laid out yet.
        if node.size().x == 0.0 {
            return;
        }
        if item.0 == app.filter {
            middle = end + width(node) / 2.0;
        }
        end += width(node) + GAP;
    }
    let total = end - GAP;
    let target = if total <= room { room - total } else { (room / 2.0 - middle).clamp(room - total, 0.0) };
    let from = offset.unwrap_or(target);
    let now = approach(from, target, 12.0, time.delta_secs().min(0.05));
    *offset = Some(now);
    transform.set_if_neq(UiTransform::from_translation(Val2::px(now, 0.0)));

    let mut left = now;
    let mut row = items.iter_many_mut(children);
    while let Some(Ok((_, node, mut visibility, words))) = row.fetch_next() {
        let right = left + width(node);
        // Names fade out before the edge instead of being cut in half.
        let outside = (-left).max(right - room).max(0.0);
        let alpha = (1.0 - outside / 40.0).clamp(0.0, 1.0);
        visibility.set_if_neq(if alpha > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
        for word in words {
            if let Ok(mut color) = colors.get_mut(*word) {
                let faded = color.0.with_alpha(alpha);
                color.set_if_neq(TextColor(faded));
            }
        }
        left = right + GAP;
    }
}
