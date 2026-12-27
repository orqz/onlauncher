//! Where everyone stands in the closed and in the open panel. Only numbers, nothing is drawn here.
//!
//! Both use the same coordinates: units from the top of the panel, and from the left edge of the open one. The panel
//! is held at its right edge, so what stands still in these numbers also stands still while the panel grows.
use super::Side;
use crate::friends::{Entry, Friends, Group};
use bevy::prelude::*;

pub const FACE: f32 = 58.0;
/// Width of the open panel.
pub const WIDTH: f32 = 812.0;
pub const CARD: Vec2 = Vec2::new(WIDTH - 2.0 * SIDE, 130.0);
pub const ART: Vec2 = Vec2::new(290.0, 106.0);
/// Height of a row in the closed panel, and of somebody online in the open one.
pub const ROW: f32 = 82.0;
pub const CELL: Vec2 = Vec2::new(367.0, 72.0);
/// Rows and faces that fit in the closed panel.
const ROWS: usize = 5;
pub const ACROSS: usize = 4;
const LINES: usize = 2;
/// Faces that fit when there is room for nothing else.
const DOWN: usize = 8;
const PITCH: f32 = FACE + 20.0;
/// Where the rows of the closed panel start, and the space around them.
pub const HEAD: f32 = 64.0;
const PADDING: f32 = 24.0;
/// Space around everything in the open panel, and around its words.
const SIDE: f32 = 28.0;
pub const WORDS: f32 = SIDE + 8.0;
/// Height of a heading, and the space above it.
const HEADING: f32 = 28.0;
const ABOVE: f32 = 20.0;
/// Between two offline faces.
const FAINT_PITCH: Vec2 = Vec2::new((WIDTH - 2.0 * WORDS - FACE) / 9.0, 76.0);
/// Height of the sentence about what is wrong, which may take two lines.
pub const TROUBLE: f32 = 76.0;

/// What stands around a face.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Closed: name, game and cover.
    Row,
    /// Nothing, closed or offline.
    Face,
    /// Open, in a game.
    Card,
    /// Open, online.
    Cell,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub kind: Kind,
    /// Top left of the face.
    pub face: Vec2,
    /// What the white plate covers.
    pub area: Rect,
    pub radius: f32,
}

impl Spot {
    fn around(face: Vec2) -> Self {
        let area = Rect::from_corners(face - 7.0, face + FACE + 7.0);
        Self { kind: Kind::Face, face, area, radius: area.width() / 2.0 }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Heading {
    pub group: Group,
    pub top: f32,
    pub count: usize,
}

/// Everything in one state of the panel.
#[derive(Default, PartialEq, Debug)]
pub struct Plan {
    /// One for each of `Panel::people`. None for those who don't show.
    pub spots: Vec<Option<Spot>>,
    pub headings: Vec<Heading>,
    /// Faces to show while friends load.
    pub ghosts: Vec<Vec2>,
    pub height: f32,
}

pub fn closed(people: &[Entry], friends: &Friends, side: Side) -> Plan {
    let left = WIDTH - side.width();
    let inside = (ROW - FACE) / 2.0;
    let mut plan = Plan { spots: vec![None; people.len()], ..default() };
    let here = people.iter().take_while(|person| person.group != Group::Offline).count();
    if side == Side::Faces {
        let down = |at: usize| Vec2::new(left + 18.0, 18.0 + at as f32 * PITCH);
        let faces = here.min(DOWN);
        plan.spots.iter_mut().take(faces).enumerate().for_each(|(at, spot)| *spot = Some(Spot::around(down(at))));
        plan.ghosts = if friends.loading { (0..3).map(down).collect() } else { vec![] };
        plan.height = 2.0 * 18.0 + faces.max(if friends.loading { 3 } else { 1 }) as f32 * PITCH - 20.0;
        return plan;
    }
    // People in a game get a row while there is room. Everyone else is a face.
    let rows = people.iter().take_while(|person| person.group == Group::Playing).count().min(ROWS);
    let below = HEAD + rows as f32 * ROW + if rows == 0 { 4.0 } else { 10.0 };
    let spread =
        |at: usize| Vec2::new(left + PADDING, below) + Vec2::new((at % ACROSS) as f32, (at / ACROSS) as f32) * PITCH;
    for (at, spot) in plan.spots.iter_mut().take(here).enumerate() {
        *spot = if at < rows {
            let top = HEAD + at as f32 * ROW;
            let area = Rect::new(left + PADDING - 10.0, top, WIDTH - PADDING + 10.0, top + ROW);
            Some(Spot { kind: Kind::Row, face: Vec2::new(left + PADDING, top + inside), area, radius: 28.0 })
        } else if at - rows < ACROSS * LINES {
            Some(Spot::around(spread(at - rows)))
        } else {
            None
        };
    }
    if friends.loading {
        plan.ghosts = (0..ACROSS).map(spread).collect();
    }
    let faces = (here - rows).min(ACROSS * LINES).max(plan.ghosts.len());
    plan.height = match (here, faces) {
        (0, 0) => {
            // About as many letters fit in one line.
            let lines = friends.problem.as_ref().map_or(1, |problem| crate::words::count(problem).div_ceil(27));
            HEAD + lines as f32 * 26.25 + 24.0
        }
        (_, 0) => below + PADDING - 10.0,
        _ => below + faces.div_ceil(ACROSS) as f32 * PITCH - 20.0 + PADDING,
    };
    plan
}

pub fn open(people: &[Entry], friends: &Friends) -> Plan {
    let mut plan = Plan { spots: Vec::with_capacity(people.len()), ..default() };
    let mut top = SIDE;
    if friends.loading {
        plan.ghosts = (0..6).map(|at| cell(at, SIDE).0).collect();
        plan.height = SIDE * 2.0 + 3.0 * CELL.y;
        return plan;
    }
    if people.first().is_none_or(|person| person.group == Group::Offline) {
        // Room for the words that say so.
        top += 34.0 + ABOVE + 6.0;
    }
    let mut first = 0;
    for part in people.chunk_by(|a, b| a.group == b.group) {
        let group = part[0].group;
        plan.headings.push(Heading { group, top, count: part.len() });
        top += HEADING + if group == Group::Playing { 18.0 } else { 10.0 };
        for at in 0..part.len() {
            plan.spots.push(Some(match group {
                Group::Playing => {
                    let area = Rect::from_corners(Vec2::new(SIDE, top), Vec2::new(SIDE, top) + CARD);
                    let area = Rect {
                        min: area.min + Vec2::Y * at as f32 * 142.0,
                        max: area.max + Vec2::Y * at as f32 * 142.0,
                    };
                    let face = Vec2::new(area.max.x - 26.0 - FACE, area.center().y - FACE / 2.0);
                    Spot { kind: Kind::Card, face, area, radius: 30.0 }
                }
                Group::Here => {
                    let (face, area) = cell(at, top);
                    Spot { kind: Kind::Cell, face, area, radius: 36.0 }
                }
                Group::Offline => {
                    let across = group.across();
                    let place = Vec2::new((at % across) as f32, (at / across) as f32);
                    Spot::around(Vec2::new(WORDS, top) + place * FAINT_PITCH)
                }
            }));
        }
        let lines = part.len().div_ceil(group.across()) as f32;
        top += match group {
            Group::Playing => lines * 142.0 - 12.0,
            Group::Here => lines * CELL.y,
            Group::Offline => (lines - 1.0) * FAINT_PITCH.y + FACE,
        };
        first += part.len();
        if first < people.len() {
            top += ABOVE;
        }
    }
    plan.height = top + SIDE;
    plan
}

/// Face and area of somebody online.
fn cell(at: usize, top: f32) -> (Vec2, Rect) {
    let left = SIDE + (at % 2) as f32 * 379.0;
    let corner = Vec2::new(left, top + (at / 2) as f32 * CELL.y);
    (corner + Vec2::new(8.0, 7.0), Rect::from_corners(corner, corner + CELL))
}

/// How far to scroll so that `area` is well inside a view of this height. `now` is where it is scrolled to already.
pub fn scrolled(area: Rect, now: f32, view: f32, content: f32) -> f32 {
    // Room for a heading, or for a part of what comes next.
    let room = 74.0;
    let least = area.max.y + room - view;
    let most = (area.min.y - room).max(least);
    now.clamp(least, most).clamp(0.0, (content - view).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friends::{Panel, tests::people};

    fn plans(playing: usize, here: usize, offline: usize, side: Side) -> [Plan; 2] {
        let friends = people(playing, here, offline);
        let mut panel = Panel::default();
        panel.sync(&friends, true);
        [closed(&panel.people, &friends, side), open(&panel.people, &friends)]
    }

    #[test]
    fn nobody_stands_on_anybody_or_outside() {
        for (playing, here, offline) in [(3, 4, 10), (0, 0, 0), (0, 0, 25), (9, 0, 0), (1, 13, 3)] {
            for side in [Side::Full, Side::Faces] {
                for (plan, left) in plans(playing, here, offline, side).into_iter().zip([WIDTH - side.width(), 0.0]) {
                    assert_eq!(plan.spots.len(), playing + here + offline);
                    let spots: Vec<_> = plan.spots.iter().flatten().collect();
                    for (at, spot) in spots.iter().enumerate() {
                        let face = Rect::from_corners(spot.face, spot.face + FACE);
                        assert!(face.min.x >= left + 18.0 && face.max.x <= WIDTH - 18.0, "{spot:?}");
                        assert!(face.min.y >= 18.0 && face.max.y <= plan.height - 7.0, "{spot:?} {}", plan.height);
                        assert!(spot.area.union(face) == spot.area);
                        for other in &spots[at + 1..] {
                            let other = Rect::from_corners(other.face, other.face + FACE);
                            assert!(face.intersect(other).is_empty(), "{face:?} {other:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_open_panel_matches_the_drawing() {
        let [closed, open] = plans(3, 4, 10, Side::Full);
        assert_eq!(
            open.headings.iter().map(|h| (h.top, h.count)).collect::<Vec<_>>(),
            [(28.0, 3), (508.0, 4), (710.0, 10)]
        );
        // It all fits in the 842 there are on a 1080 screen, without scrolling.
        assert!((820.0..842.0).contains(&open.height), "{}", open.height);
        assert_eq!(closed.height, HEAD + 3.0 * ROW + 10.0 + FACE + PADDING);
    }

    #[test]
    fn scrolling_shows_the_whole_card_and_its_heading() {
        let card = |top: f32| Rect::new(0.0, top, 700.0, top + 130.0);
        assert_eq!(scrolled(card(74.0), 0.0, 800.0, 2000.0), 0.0);
        assert_eq!(scrolled(card(74.0), 300.0, 800.0, 2000.0), 0.0);
        assert_eq!(scrolled(card(900.0), 0.0, 800.0, 2000.0), 304.0);
        assert_eq!(scrolled(card(900.0), 400.0, 800.0, 2000.0), 400.0);
        assert_eq!(scrolled(card(1870.0), 0.0, 800.0, 2000.0), 1200.0);
        assert_eq!(scrolled(card(74.0), 50.0, 800.0, 400.0), 0.0);
    }
}
