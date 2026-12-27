//! One screenshot as large as the window, of the store or the user's own. It grows out of its place on the page and goes back there.
use super::{
    Motion, Nodes, own,
    place::mix,
    shots::{self, RADIUS, SHAPE, pixels},
    size,
};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{Fade, Fit, Icon, Paint, Picture, Pose, Press, at, dark_pill, filling, icon, picture},
    state::{Action, App, Strip},
    theme,
};
use bevy::{prelude::*, ui::LayoutConfig};
use std::path::PathBuf;

/// Space between one picture and the next.
const GAP: f32 = 48.0;
pub const WINDOW: f32 = 44.0;
pub const ARROW: f32 = 76.0;

struct Parts {
    /// Where the pictures come from.
    strip: Strip,
    root: Entity,
    shade: Entity,
    pictures: Vec<(Entity, PathBuf)>,
    arrows: [Entity; 2],
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    /// 0 is the place on the page, 1 the whole window.
    open: Spring,
    /// Which picture is in the middle.
    at: Spring,
    /// The picture that grows and shrinks.
    chosen: usize,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    images: Res<Assets<Image>>,
    mut app: ResMut<App>,
    mut places: Query<(&mut Node, &mut Pose, &mut Fade), With<Picture>>,
    mut pictures: Query<(&mut Picture, &ImageNode)>,
    mut fades: Query<&mut Fade, Without<Picture>>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    // The last of the systems that show a press.
    app.bypass_change_detection().page.tap = false;
    let memory = &mut *memory;
    let dt = time.delta_secs().min(0.05);
    let viewing = app.viewing && motion.open && matches!(app.strip, Strip::Screenshots | Strip::Pictures);
    if viewing && memory.parts.is_none() {
        let shots: Vec<PathBuf> = match app.strip {
            Strip::Pictures => app.own_shots().iter().map(|shot| shot.path.clone()).collect(),
            _ => app
                .game()
                .and_then(|game| app.detail(game))
                .map(|details| details.screenshots.clone())
                .unwrap_or_default(),
        };
        memory.open = Spring::rest(0.0);
        memory.at = Spring::rest(app.focus as f32);
        memory.chosen = app.focus;
        memory.parts = Some(spawn(&mut commands, nodes.viewer, &motion, app.strip, &shots, app.focus));
        return;
    }
    let Some(parts) = &memory.parts else { return };
    memory.open.follow(viewing as u8 as f32, Feel::from(if viewing { 13.0 } else { 16.0 }), dt);
    let open = memory.open.at.clamp(0.0, 1.0);
    if !viewing && open < 0.004 {
        commands.entity(parts.root).despawn();
        memory.parts = None;
        return;
    }
    if viewing {
        memory.chosen = app.focus;
    }
    memory.at.follow(memory.chosen as f32, still.feel(Feel::from(15.0)), dt);

    let window = motion.room.0;
    for (index, (entity, path)) in parts.pictures.iter().enumerate() {
        let (Ok((mut node, mut pose, mut fade)), Ok((mut picture, image))) =
            (places.get_mut(*entity), pictures.get_mut(*entity))
        else {
            continue;
        };
        let natural = images.get(&image.image).map(|image| image.size_f32()).filter(|size| size.min_element() > 1.0);
        let shape = natural.map_or(SHAPE, |size| size.x / size.y);
        let full = whole(window, shape);
        let aside = Vec2::new((index as f32 - memory.at.at) * (full.width().max(window.y) + GAP), 0.0);
        let full = Rect { min: full.min + aside, max: full.max + aside };
        let (place, seen, radius) = match index == memory.chosen {
            _ if still.0 => (full, open, WINDOW),
            true => (mix(live(&motion, parts.strip, index), full, open), 1.0, RADIUS + (WINDOW - RADIUS) * open),
            // The others show up once there is room for them.
            false => (full, (open * 2.0 - 1.0).max(0.0), WINDOW),
        };
        size(&mut node, place.size(), radius);
        let corner = place.min + INSET;
        if pose.at != corner {
            pose.at = corner;
        }
        fade.set_if_neq(Fade(seen));
        let picture = picture.bypass_change_detection();
        // Its neighbours are loaded too, so that they are there in time.
        if viewing && index.abs_diff(memory.chosen) <= 1 {
            picture.set(Some(path.clone()));
        }
        picture.resize(pixels(full, motion.unit), place.width() / place.height().max(1.0));
    }
    let last = parts.pictures.len().saturating_sub(1) as f32;
    let shown = [memory.at.at, last - memory.at.at].map(|left| open * left.clamp(0.0, 1.0));
    for (part, seen) in [(parts.shade, open), (parts.arrows[0], shown[0]), (parts.arrows[1], shown[1])] {
        if let Ok(mut fade) = fades.get_mut(part) {
            fade.set_if_neq(Fade(seen));
        }
    }
}

/// Where a picture is on the page right now.
fn live(motion: &Motion, strip: Strip, index: usize) -> Rect {
    if strip == Strip::Pictures { own::live(motion, index) } else { shots::live(motion, index) }
}

/// The largest place in the window for something of this shape.
pub fn whole(window: Vec2, shape: f32) -> Rect {
    let size = Vec2::new(window.x.min(window.y * shape), window.y.min(window.x / shape));
    Rect::from_center_size(window / 2.0, size)
}

fn spawn(
    commands: &mut Commands,
    viewer: Entity,
    motion: &Motion,
    strip: Strip,
    shots: &[PathBuf],
    chosen: usize,
) -> Parts {
    let root = commands.spawn((filling(), Click(Action::Back), ChildOf(viewer))).id();
    let shade = (filling(), BackgroundColor(Color::NONE), Paint(theme::GROUND), Fade(0.0), Pickable::IGNORE);
    let shade = commands.spawn((shade, ChildOf(root))).id();
    let pictures = shots.iter().enumerate().map(|(index, path)| {
        let place = live(motion, strip, index);
        let node = Node { border_radius: BorderRadius::all(px(RADIUS)), ..at(0.0, 0.0, place.width(), place.height()) };
        // It starts with the picture that is on the page already.
        let known = (index == chosen).then(|| path.clone());
        let picture = picture(known, pixels(super::place::Room::large(index), motion.unit), Fit::Cover(SHAPE), node);
        let pose = Pose::at(place.min.x + INSET, place.min.y + INSET);
        let seen = Fade((index == chosen) as u8 as f32);
        let entity = commands.spawn((picture, pose, seen, LayoutConfig { use_rounding: false }, ChildOf(root))).id();
        (entity, path.clone())
    });
    let pictures = pictures.collect();
    let arrow = |commands: &mut Commands, picture, action, left: bool| {
        let edge = px(INSET + 28.0);
        let node = Node {
            position_type: PositionType::Absolute,
            left: if left { edge } else { Val::Auto },
            right: if left { Val::Auto } else { edge },
            top: percent(50),
            margin: px(-ARROW / 2.0).top(),
            width: px(ARROW),
            height: px(ARROW),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        };
        commands
            .spawn((dark_pill(node), Press::default(), Click(action), Fade(0.0), ChildOf(root)))
            .with_child(icon(picture, 38.0, theme::WHITE))
            .id()
    };
    let arrows =
        [arrow(commands, Icon::Previous, Action::Left, true), arrow(commands, Icon::Next, Action::Right, false)];
    Parts { strip, root, shade, pictures, arrows }
}
