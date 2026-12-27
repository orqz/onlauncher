//! One dot for each page, and the white pill that travels along them.
use super::Screen;
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still, stretch},
    parts::{self, Flow, Icon, Pose, Press, at, dark_pill, icon},
    review::Page,
    state::{Action, App},
    theme,
    views::home,
};
use bevy::prelude::*;

/// From one dot to the next.
const PITCH: f32 = 34.0;
const DOT: f32 = 12.0;
const PILL: f32 = 40.0;
/// What a finger or a mouse can hit.
const HIT: f32 = 44.0;

struct Parts {
    /// The page that a click turns, below everything else.
    sheet: Entity,
    row: Entity,
    close: Entity,
    pill: Entity,
    count: usize,
}

#[derive(Default)]
pub struct Memory {
    parts: Option<Parts>,
    x: Spring,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let count = app.review.as_ref().map_or(0, |review| review.pages.len());
    if let Some(old) = memory.parts.take_if(|parts| parts.count != count) {
        commands.entity(old.sheet).despawn();
        for (part, way) in [(old.row, 60.0), (old.close, -150.0)] {
            if let Ok(mut flow) = flows.get_mut(part) {
                flow.leave(0, Vec2::new(0.0, way));
            }
        }
    }
    let Some(review) = &app.review else { return };
    if memory.parts.is_none() {
        let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Review) else { return };
        memory.x = Spring::rest(review.at as f32 * PITCH);
        memory.parts = Some(spawn(&mut commands, screen, count));
    }
    let Some(parts) = &memory.parts else { return };
    memory.x.follow(review.at as f32 * PITCH, still.feel(Feel::QUICK), time.delta_secs().min(0.05));
    home::put(&mut commands, &mut poses, parts.pill, Vec2::new(memory.x.at, 0.0), stretch(memory.x.speed()).yx());
    // Nothing is turned by a click next to the button of the last page.
    let turns = review.page() != Page::Picture;
    let mut sheet = commands.entity(parts.sheet);
    if turns {
        sheet.insert(Pickable::default())
    } else {
        sheet.insert(Pickable::IGNORE)
    };
}

fn spawn(commands: &mut Commands, screen: Entity, count: usize) -> Parts {
    let sheet = commands.spawn((parts::filling(), Click(Action::Right), ZIndex(-1), ChildOf(screen))).id();
    let width = count.saturating_sub(1) as f32 * PITCH + HIT;
    let place = Node {
        position_type: PositionType::Absolute,
        left: percent(50),
        bottom: px(INSET),
        margin: px(-width / 2.0).left(),
        width: px(width),
        height: px(HIT),
        ..default()
    };
    let row = commands.spawn((place, Flow::arrive(3, Vec2::new(0.0, 60.0)), Pickable::IGNORE, ChildOf(screen))).id();
    let top = (HIT - DOT) / 2.0;
    for page in 0..count {
        let hit =
            commands.spawn((at(page as f32 * PITCH, 0.0, PITCH, HIT), Click(Action::Turn(page)), ChildOf(row))).id();
        let dot = parts::pill(at((PITCH - DOT) / 2.0, top, DOT, DOT), theme::WHITE.with_alpha(0.35));
        commands.spawn((dot, Pickable::IGNORE, ChildOf(hit)));
    }
    let pill = parts::pill(at((PITCH - PILL) / 2.0, top, PILL, DOT), theme::WHITE);
    let pill = commands.spawn((pill, Pickable::IGNORE, ChildOf(row))).id();
    let round = Node {
        right: px(INSET + 40.0),
        left: auto(),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(0.0, INSET + 40.0, 66.0, 66.0)
    };
    // The menu is away, and a mouse has no other way out.
    let close = (
        dark_pill(round),
        Press::default(),
        Click(Action::Back),
        Flow::arrive(3, Vec2::new(0.0, -150.0)),
        ChildOf(screen),
    );
    let close = commands.spawn(close).with_child(icon(Icon::Close, 30.0, theme::WHITE)).id();
    Parts { sheet, row, close, pill, count }
}
