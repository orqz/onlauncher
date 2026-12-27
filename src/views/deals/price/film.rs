//! The trailer of a game on this page, as large as the window.
use super::{Layout, Screen};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring},
    parts::{Fade, Flow, Icon, Paint, Press, at, dark_pill, filling, icon, label, main_button},
    state::{Action, App, Stage},
    theme,
    trailer::Player,
};
use bevy::prelude::*;

struct Parts {
    root: Entity,
    screen: Entity,
    center: Entity,
    failed: bool,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    here: Spring,
    picture: Spring,
    waited: f32,
    said: bool,
}

pub fn update(
    time: Res<Time>,
    layout: Res<Layout>,
    app: Res<App>,
    player: Res<Player>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    mut fades: Query<&mut Fade>,
    mut pictures: Query<(&mut ImageNode, &mut Node)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let trailer = app.trailer.as_ref().filter(|_| app.shop.sheet.is_some());
    memory.here.follow(trailer.is_some() as u8 as f32, Feel::NORMAL, dt);
    if trailer.is_none() && memory.here.at < 0.01 {
        if let Some(parts) = memory.parts.take() {
            commands.entity(parts.root).despawn();
        }
        return;
    }
    let window = layout.screen - 2.0 * INSET;
    if memory.parts.is_none() {
        let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Price) else { return };
        let area = || Node {
            border_radius: BorderRadius::all(px(44)),
            overflow: Overflow::clip(),
            ..at(INSET, INSET, window.x, window.y)
        };
        let shade = (
            area(),
            BackgroundColor(Color::NONE),
            Paint(theme::GROUND),
            Click(Action::Accept),
            Fade(0.0),
            ChildOf(screen),
        );
        // Over everything else on the page, whatever comes later.
        let root = commands.spawn((shade, GlobalZIndex(30))).id();
        let picture = ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() };
        let shown = commands
            .spawn((picture, at(0.0, 0.0, 0.0, 0.0), Paint(Color::WHITE), Fade(0.0), Pickable::IGNORE, ChildOf(root)))
            .id();
        let middle = Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_direction: FlexDirection::Column,
            row_gap: px(34),
            ..filling()
        };
        let center = commands.spawn((middle, Pickable::IGNORE, ChildOf(root))).id();
        let round = Node {
            position_type: PositionType::Absolute,
            right: px(28),
            top: px(28),
            width: px(72),
            height: px(72),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        };
        commands.spawn((dark_pill(round), Press::default(), Click(Action::Back), ChildOf(root))).with_child(icon(
            Icon::Close,
            34.0,
            theme::WHITE,
        ));
        *memory = Memory {
            here: memory.here,
            parts: Some(Parts { root, screen: shown, center, failed: false }),
            ..default()
        };
        return;
    }
    let Some(parts) = &mut memory.parts else { return };
    if let Ok(mut fade) = fades.get_mut(parts.root) {
        fade.set_if_neq(Fade(memory.here.at.clamp(0.0, 1.0)));
    }
    let Some(trailer) = trailer else { return };
    let failed = trailer.stage == Stage::Failed;
    if failed != parts.failed {
        parts.failed = failed;
        commands.entity(parts.center).despawn_related::<Children>();
        let up = Vec2::new(0.0, 40.0);
        let words = label("This trailer can't be played here", 34.0, 700, theme::WHITE);
        commands.spawn((words, Flow::arrive(0, up), ChildOf(parts.center)));
        commands.spawn((
            main_button("Open in browser", Icon::Out),
            Click(Action::Accept),
            Flow::arrive(2, up),
            ChildOf(parts.center),
        ));
    }
    memory.waited = if trailer.stage == Stage::Loading { memory.waited + dt } else { 0.0 };
    let says = memory.waited > 0.5 && !failed;
    if !failed && std::mem::replace(&mut memory.said, says) != says {
        commands.entity(parts.center).despawn_related::<Children>();
        if says {
            commands.spawn((
                label("Loading the trailer…", 28.0, 600, theme::WHITE),
                Flow::arrive(0, Vec2::ZERO),
                ChildOf(parts.center),
            ));
        }
    }
    let shown = player.picture.as_ref().filter(|_| !failed);
    memory.picture.follow(shown.is_some() as u8 as f32, Feel::NORMAL, dt);
    if let Ok(mut fade) = fades.get_mut(parts.screen) {
        let light = if trailer.paused { 0.45 } else { 1.0 };
        fade.set_if_neq(Fade(memory.picture.at.clamp(0.0, 1.0) * light));
    }
    if let (Some(shown), Ok((mut picture, mut node))) = (shown, pictures.get_mut(parts.screen)) {
        if picture.image != *shown {
            picture.image = shown.clone();
        }
        let size = images.get(shown).map(|image| image.size_f32()).filter(|size| size.min_element() > 1.0);
        if let Some(size) = size {
            let size = size * (window / size).min_element();
            let place = (window - size) / 2.0;
            let wanted = (px(place.x), px(place.y), px(size.x), px(size.y));
            if (node.left, node.top, node.width, node.height) != wanted {
                (node.left, node.top, node.width, node.height) = wanted;
            }
        }
    }
}
