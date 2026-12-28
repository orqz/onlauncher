//! Messages, such as "Added to favourites". They appear where they cover no button of the screen below them.
use super::{
    Draw,
    shell::{EDGE, LOGO, TOP},
    unit,
};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still, passed, snap},
    parts::{Fade, Flow, Paint, Pop, Pose, at, dark_pill, filling, wrapped},
    state::App,
    theme::{self, TextSize},
    words,
};
use bevy::{prelude::*, text::LineHeight, ui::CalculatedClip};

const LETTERS: f32 = 23.0;
const PADDING: Vec2 = Vec2::new(32.0, 17.0);
/// Distance to the buttons around it.
const GAP: f32 = 10.0;
const MOST_LINES: usize = 3;
/// How far it moves when it comes and goes.
const TRAVEL: f32 = 90.0;
/// Seconds that something has to be in the way before the message moves. Changing the screen is quicker than that.
const PATIENCE: f32 = 0.25;

#[derive(Component)]
struct Toasts;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Startup, setup).add_systems(Update, toast.in_set(Draw));
}

fn setup(mut commands: Commands) {
    commands.spawn((Toasts, filling(), Pickable::IGNORE, GlobalZIndex(45)));
}

struct Shown {
    message: String,
    entity: Entity,
    /// Its place, and the animation to get there.
    place: Rect,
    x: Spring,
    y: Spring,
    covered: f32,
}

type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Option<&'static CalculatedClip>,
        Option<&'static Fade>,
        &'static InheritedVisibility,
    ),
    With<Click>,
>;

fn toast(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    letters: Res<TextSize>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    root: Single<Entity, With<Toasts>>,
    buttons: Buttons,
    mut toasts: Query<(&mut Flow, &mut Pose, &mut Node)>,
    mut commands: Commands,
    mut shown: Local<Option<Shown>>,
) {
    let screen = window.size() / scale.0;
    let message = app.toast.as_ref().map(|(message, _)| message);
    if message != shown.as_ref().map(|shown| &shown.message)
        && let Some(old) = shown.take()
        && let Ok((mut flow, ..)) = toasts.get_mut(old.entity)
    {
        flow.leave(0, way(old.place, screen));
    }
    let Some(message) = message else { return };
    let unit = unit(&window, &scale);
    let around = areas(&buttons, unit, screen);
    let size = letters.of(LETTERS);
    let find = || find(&shapes(&words::say(message), size, screen), &around, screen);

    let Some(shown) = &mut *shown else {
        let place = find();
        let row = Node { justify_content: JustifyContent::Center, ..at(0.0, 0.0, place.width(), place.height()) };
        let pill = Node {
            max_width: percent(100),
            padding: UiRect::horizontal(px(PADDING.x)),
            align_items: AlignItems::Center,
            ..default()
        };
        let text = (
            theme::text(message, LETTERS, 600, Color::NONE),
            LineHeight::RelativeToFont(1.2),
            TextLayout::justify(Justify::Center),
        );
        let entity = commands
            .spawn((
                row,
                Pose::at(place.min.x, place.min.y),
                Flow::arrive(0, way(place, screen)),
                Pickable::IGNORE,
                ChildOf(*root),
            ))
            .with_children(|row| {
                _ = row.spawn((dark_pill(pill), Pop::up(), Pickable::IGNORE)).with_child((text, Paint(theme::WHITE)))
            })
            .id();
        *shown = Some(Shown {
            message: message.clone(),
            entity,
            place,
            x: Spring::rest(place.min.x),
            y: Spring::rest(place.min.y),
            covered: 0.0,
        });
        return;
    };
    let dt = passed(&time);
    let covered = cover(shown.place, &around);
    shown.covered = if covered > 0.0 { shown.covered + dt } else { 0.0 };
    let Ok((_, mut pose, mut node)) = toasts.get_mut(shown.entity) else { return };
    if shown.covered > PATIENCE {
        shown.covered = 0.0;
        let better = find();
        if cover(better, &around) < covered {
            shown.place = better;
            (node.width, node.height) = (px(better.width()), px(better.height()));
        }
    }
    shown.x.follow(shown.place.min.x, still.feel(Feel::NORMAL), dt);
    shown.y.follow(shown.place.min.y, still.feel(Feel::NORMAL), dt);
    let at = Vec2::new(snap(shown.x.at, unit), snap(shown.y.at, unit));
    if pose.at != at {
        pose.at = at;
    }
}

/// It comes from the closer edge.
fn way(place: Rect, screen: Vec2) -> Vec2 {
    Vec2::new(0.0, if place.center().y < screen.y / 2.0 { -TRAVEL } else { TRAVEL })
}

/// The places of all visible buttons.
fn areas(buttons: &Buttons, unit: f32, screen: Vec2) -> Vec<Rect> {
    let window = Rect::from_corners(Vec2::ZERO, screen);
    let seen = buttons.iter().filter(|(node, .., fade, seen)| {
        // Rows that are scrolled beyond the edge of a list are transparent.
        seen.get() && node.size.min_element() > 0.0 && fade.is_none_or(|fade| fade.0 > 0.05)
    });
    let areas = seen.filter_map(|(node, place, clip, ..)| {
        let mut area = Rect::from_center_size(place.translation, node.size);
        match clip {
            Some(CalculatedClip::FullyClipped) => return None,
            Some(CalculatedClip::Rects(clips)) => {
                for clip in clips {
                    let back = clip.world_to_clip_local.inverse();
                    area = area.intersect(Rect::from_corners(
                        back.transform_point2(clip.rect.min),
                        back.transform_point2(clip.rect.max),
                    ));
                }
            }
            None => {}
        }
        Some(Rect::from_corners(area.min / unit, area.max / unit).intersect(window)).filter(|area| !area.is_empty())
    });
    // Something that fills the screen only closes something when it is pressed.
    areas.filter(|area| area.size().element_product() < screen.element_product() / 2.0).collect()
}

/// The possible sizes of the message, with one line first.
fn shapes(said: &str, size: f32, screen: Vec2) -> Vec<Vec2> {
    let widest = screen.x - 2.0 * EDGE;
    let shape = |most: usize| {
        let rooms = (4..).map(|step| step as f32 * 40.0).take_while(|room| *room < widest - 2.0 * PADDING.x);
        let (width, lines) = rooms.filter_map(|room| wrapped(said, size, room)).find(|(_, lines)| *lines <= most)?;
        Some(Vec2::new(width.ceil(), (lines as f32 * size * 1.2).ceil()) + 2.0 * PADDING)
    };
    let mut shapes: Vec<Vec2> = (1..=MOST_LINES).filter_map(shape).collect();
    shapes.dedup();
    if shapes.is_empty() {
        shapes.push(Vec2::new(widest, MOST_LINES as f32 * size * 1.2) + Vec2::new(0.0, 2.0 * PADDING.y));
    }
    shapes
}

/// Between the logo and the profile if there is room, then below them, then at the bottom, then anywhere.
fn find(shapes: &[Vec2], around: &[Rect], screen: Vec2) -> Rect {
    let row = |size: Vec2| (TOP + (LOGO - size.y) / 2.0).max(INSET + GAP);
    let rows: [&dyn Fn(Vec2) -> f32; 3] = [&row, &|_| TOP + LOGO + 2.0 * GAP, &|size| screen.y - INSET - 30.0 - size.y];
    let good = rows.iter().flat_map(|row| shapes.iter().map(|&size| (row(size), size)));
    let steps = (screen.y / 24.0) as usize;
    let rest = (1..steps).flat_map(|step| shapes.iter().map(move |&size| (step as f32 * 24.0, size)));
    let places = good.chain(rest).filter(|(top, size)| top + size.y <= screen.y - INSET - GAP);

    let mut best: Option<(f32, Rect)> = None;
    for (top, size) in places {
        let place = beside(top, size, around, screen);
        let covered = cover(place, around);
        if covered == 0.0 {
            return place;
        }
        if best.is_none_or(|(least, _)| covered < least) {
            best = Some((covered, place));
        }
    }
    let size = shapes.first().copied().unwrap_or_default();
    best.map_or(Rect::from_center_size(screen / 2.0, size), |(_, place)| place)
}

/// The free place in a row that is closest to the centre, or the centre itself.
fn beside(top: f32, size: Vec2, around: &[Rect], screen: Vec2) -> Rect {
    let middle = (screen.x - size.x) / 2.0;
    let place = |left: f32| Rect::from_corners(Vec2::new(left, top), Vec2::new(left + size.x, top + size.y));
    let ends = around.iter().flat_map(|area| [area.min.x - GAP - size.x - 0.5, area.max.x + GAP + 0.5]);
    let lefts = ends.chain([middle]).filter(|left| *left >= EDGE && left + size.x <= screen.x - EDGE);
    let free = lefts.filter(|left| cover(place(*left), around) == 0.0);
    place(free.min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs())).unwrap_or(middle))
}

/// The area of the buttons that it would cover.
fn cover(place: Rect, around: &[Rect]) -> f32 {
    around.iter().map(|area| area.inflate(GAP).intersect(place).size().element_product()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Vec2 = Vec2::new(1920.0, 1080.0);
    const LONG: &str =
        "The copy is back, but it is too old to be checked for damage. The saves from before were copied too";

    fn area(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_corners(Vec2::new(x, y), Vec2::new(x + width, y + height))
    }

    fn free(words: &str, around: &[Rect]) -> Rect {
        let place = find(&shapes(words, LETTERS, SCREEN), around, SCREEN);
        assert_eq!(cover(place, around), 0.0, "{place:?}");
        assert!(place.min.x >= 0.0 && place.min.y >= 0.0 && place.max.x <= SCREEN.x && place.max.y <= SCREEN.y);
        place
    }

    #[test]
    fn it_appears_where_no_button_is() {
        let shell = [area(64.0, 58.0, 76.0, 76.0), area(1500.0, 58.0, 356.0, 76.0)];
        let place = free("Added to favourites", &shell);
        assert_eq!((place.center().x, place.height()), (960.0, 62.0));
        // Next to a bar with many words there is little room.
        let bar = [shell[0], shell[1], area(160.0, 58.0, 700.0, 76.0), area(160.0, 170.0, 1600.0, 900.0)];
        assert!(free(LONG, &bar).height() > 62.0);
        // The bar reaches the profile, so it goes below.
        let full = [shell[0], area(160.0, 58.0, 1700.0, 76.0), area(160.0, 800.0, 1700.0, 280.0)];
        assert!(free(LONG, &full).min.y > 134.0);
    }

    #[test]
    fn it_shows_even_when_there_is_no_room() {
        let around = [area(0.0, 0.0, 1920.0, 1080.0)];
        let place = find(&shapes(&"word ".repeat(400), LETTERS, SCREEN), &around, SCREEN);
        assert!(place.width() <= SCREEN.x && !place.is_empty());
    }
}
