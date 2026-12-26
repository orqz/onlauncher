//! Where everything of the third part goes. Layout units, measured from the top left of the window.
use super::super::place::{BOTTOM, EDGE};
use crate::{parts::stars_width, state::SESSIONS};
use bevy::math::{Rect, Vec2};

/// Between the small pictures, and between the two cards above them.
const GAP: f32 = 20.0;
/// Height of a heading, and from its top to what it is about.
pub const HEADING: f32 = 30.0;
/// The list: its top, the height of a card, and the space between two.
pub const LIST: f32 = 156.0;
pub const CARD: f32 = 116.0;
const LIST_GAP: Vec2 = Vec2::new(24.0, 16.0);
/// Rows that stay above the one in focus.
const LEAD: f32 = 2.0;
/// How much of its step a session takes.
const BAR: f32 = 0.7;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(x, y, x + width, y + height)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan {
    room: Vec2,
    /// There is a column of achievements at the left. Otherwise the rating stands there.
    achievements: bool,
    /// Widths of the two columns.
    left: f32,
    right: f32,
    /// Small pictures side by side.
    pub row: usize,
    /// Size of the stars.
    pub stars: f32,
    /// Little room, so words are smaller.
    pub tight: bool,
}

impl Plan {
    pub fn new(room: Vec2, achievements: bool) -> Self {
        let content = room.x - 2.0 * EDGE;
        let wide = content > 1900.0;
        let stars = if achievements || content < 1200.0 { 84.0 } else { 104.0 };
        let (left, right) = match (achievements, wide) {
            (true, true) => (990.0, content - 990.0 - 130.0),
            (true, false) => ((content * 0.46).round(), (content * 0.46).round()),
            (false, _) => {
                let left = stars_width(stars).max(420.0);
                (left, (content - left - 90.0).min(1140.0))
            }
        };
        Self {
            room,
            achievements,
            left,
            right,
            row: if wide { 8 } else { 6 },
            stars,
            tight: left < 600.0 && achievements,
        }
    }

    fn bottom(&self) -> f32 {
        self.room.y - BOTTOM
    }

    fn top(&self) -> f32 {
        if self.achievements { 190.0 } else { 300.0 }
    }

    // ---- Achievements ----

    pub fn heading(&self) -> Rect {
        rect(EDGE, self.top(), self.left, HEADING)
    }

    pub fn number(&self) -> Rect {
        // Large digits have some space before them.
        rect(EDGE - 6.0, 254.0, self.left, 150.0)
    }

    pub fn bar(&self) -> Rect {
        rect(EDGE, 438.0, self.left, 12.0)
    }

    fn side(&self) -> f32 {
        (self.left - (self.row - 1) as f32 * GAP) / self.row as f32
    }

    /// `icons` is how many there are. The button behind them takes the rest of the last row.
    pub fn icon(&self, at: usize, icons: usize) -> Rect {
        let side = self.side();
        let below = (icons / self.row - at / self.row) as f32;
        rect(EDGE + (at % self.row) as f32 * (side + GAP), self.bottom() - side - below * (side + GAP), side, side)
    }

    pub fn all(&self, icons: usize) -> Rect {
        Rect { max: Vec2::new(EDGE + self.left, self.bottom()), ..self.icon(icons, icons) }
    }

    pub fn card(&self, right: bool, icons: usize) -> Rect {
        let width = (self.left - GAP) / 2.0;
        let height = if self.tight { 104.0 } else { 148.0 };
        let top = self.icon(0, icons).min.y - 22.0 - height;
        rect(EDGE + if right { width + GAP } else { 0.0 }, top, width, height)
    }

    /// The name of the small picture in focus.
    pub fn caption(&self, icons: usize, cards: bool) -> Rect {
        let below = if cards { self.card(false, icons).min.y } else { self.icon(0, icons).min.y };
        rect(EDGE, below - 52.0, self.left, HEADING)
    }

    /// What stands in place of achievements that can't be shown: pictures, a title, words, and a button.
    pub fn help(&self, lines: usize) -> [Rect; 4] {
        let button = rect(EDGE, self.bottom() - 86.0, self.left, 86.0);
        let words = lines as f32 * 34.0;
        let words = rect(EDGE, button.min.y - 34.0 - words, self.left, words);
        let title = if self.tight { 108.0 } else { 134.0 };
        let title = rect(EDGE, words.min.y - 18.0 - title, self.left, title);
        let fan = Vec2::new(598.0, 250.0) * (self.left / 620.0).min(1.0);
        [rect(EDGE + 6.0, title.min.y - 56.0 - fan.y, fan.x, fan.y), title, words, button]
    }

    // ---- Rating ----

    /// Left edge of the rating.
    fn rating(&self) -> f32 {
        if self.achievements { self.room.x - EDGE - self.right } else { EDGE }
    }

    fn rating_width(&self) -> f32 {
        if self.achievements { self.right } else { self.left }
    }

    pub fn rating_heading(&self) -> Rect {
        rect(self.rating(), self.top(), self.rating_width(), HEADING)
    }

    pub fn star_row(&self) -> Rect {
        rect(self.rating(), self.top() + HEADING + 26.0, stars_width(self.stars), self.stars)
    }

    /// Room for two lines.
    pub fn note(&self) -> Rect {
        rect(
            self.rating(),
            self.star_row().max.y + if self.achievements { 26.0 } else { 30.0 },
            self.rating_width(),
            72.0,
        )
    }

    pub fn rate(&self) -> Rect {
        rect(self.rating(), self.note().min.y + if self.achievements { 66.0 } else { 76.0 }, 260.0, 86.0)
    }

    // ---- Sessions ----

    pub fn chart(&self) -> Rect {
        let left = self.room.x - EDGE - self.right;
        match self.achievements {
            true => rect(left, self.bottom() - 38.0 - 240.0, self.right, 240.0),
            false => rect(left, self.top() + 82.0, self.right, 330.0),
        }
    }

    pub fn chart_heading(&self) -> Rect {
        let chart = self.chart();
        rect(chart.min.x, chart.min.y - 82.0, chart.width(), HEADING)
    }

    /// `part` is its length compared to the longest one. They are as wide as if there were always the most.
    pub fn session(&self, at: usize, part: f32) -> Rect {
        let chart = self.chart();
        let step = chart.width() / (SESSIONS as f32 - 1.0 + BAR);
        let height = (chart.height() * part).max(8.0);
        rect(chart.min.x + at as f32 * step, chart.max.y - height, step * BAR, height)
    }

    // ---- The list, and the letters ----

    pub fn columns(&self) -> usize {
        if self.room.x - 2.0 * EDGE > 1900.0 { 3 } else { 2 }
    }

    /// A card of the list before anything is scrolled. `row` and `column` may lie between two.
    pub fn listed(&self, column: f32, row: f32) -> Rect {
        let columns = self.columns() as f32;
        let width = (self.room.x - 2.0 * EDGE - (columns - 1.0) * LIST_GAP.x) / columns;
        rect(EDGE + column * (width + LIST_GAP.x), LIST + row * (CARD + LIST_GAP.y), width, CARD)
    }

    /// How far the list goes, and how far it is scrolled for this row to be in focus.
    pub fn scrolled(&self, row: f32, count: usize) -> (f32, f32) {
        let pitch = CARD + LIST_GAP.y;
        let rows = count.div_ceil(self.columns()) as f32;
        let end = (LIST + rows * pitch - LIST_GAP.y - self.bottom()).max(0.0);
        (end, ((row - LEAD).max(0.0) * pitch).min(end))
    }

    /// The rows that can be seen, and one more at each end.
    pub fn rows(&self, scroll: f32) -> std::ops::Range<usize> {
        let pitch = CARD + LIST_GAP.y;
        let first = ((scroll - CARD) / pitch).floor().max(0.0) as usize;
        first..((scroll + self.room.y - LIST) / pitch).ceil().max(0.0) as usize + 1
    }

    /// Nothing in focus goes lower than this.
    pub fn end(&self) -> f32 {
        self.bottom()
    }

    pub fn letters(&self) -> (Vec2, f32) {
        (Vec2::new(EDGE, self.bottom() - 76.0), self.room.x - 2.0 * EDGE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOMS: [Vec2; 4] =
        [Vec2::new(2544.0, 1044.0), Vec2::new(1884.0, 1044.0), Vec2::new(1464.0, 1044.0), Vec2::new(1464.0, 1300.0)];

    #[test]
    fn it_is_the_drawing_on_a_wide_screen() {
        let plan = Plan::new(ROOMS[0], true);
        assert_eq!((plan.icon(0, 14).min, plan.icon(0, 14).width()), (Vec2::new(196.0, 749.5), 106.25));
        assert_eq!((plan.card(false, 14).min.y.round(), plan.card(true, 14).max.x), (580.0, 1186.0));
        assert_eq!((plan.rating_heading().min.x, plan.chart().max.x, plan.chart().min.y), (1316.0, 2348.0, 704.0));
        let plan = Plan::new(ROOMS[0], false);
        assert_eq!((plan.chart_heading().min, plan.chart().width()), (Vec2::new(1208.0, 300.0), 1140.0));
    }

    #[test]
    fn nothing_covers_anything_else() {
        for room in ROOMS {
            let window = Rect::from_corners(Vec2::new(EDGE, 156.0), room - Vec2::new(EDGE, BOTTOM - 0.1));
            for achievements in [true, false] {
                let plan = Plan::new(room, achievements);
                let mut places =
                    vec![plan.rating_heading(), plan.star_row(), plan.rate(), plan.chart_heading(), plan.chart()];
                if achievements {
                    places.extend([
                        plan.heading(),
                        plan.bar(),
                        plan.caption(plan.row * 2 - 2, true),
                        plan.all(plan.row * 2 - 2),
                    ]);
                    places.extend([false, true].map(|right| plan.card(right, plan.row * 2 - 2)));
                    places.extend((0..plan.row * 2 - 2).map(|at| plan.icon(at, plan.row * 2 - 2)));
                }
                for (index, place) in places.iter().enumerate() {
                    assert!(
                        window.inflate(0.5).contains(place.min) && window.inflate(0.5).contains(place.max),
                        "{room} {place:?}"
                    );
                    for other in &places[index + 1..] {
                        assert!(place.intersect(*other).is_empty(), "{room} {place:?} {other:?}");
                    }
                }
                assert!(plan.help(2)[0].min.y > plan.heading().max.y || !achievements);
                assert!((plan.session(SESSIONS - 1, 1.0).max.x - plan.chart().max.x).abs() < 0.1);
            }
        }
    }

    #[test]
    fn the_row_in_focus_is_in_view() {
        for room in ROOMS {
            let plan = Plan::new(room, true);
            let rows = 700_usize.div_ceil(plan.columns());
            for row in 0..rows {
                let (end, scroll) = plan.scrolled(row as f32, 700);
                let place = plan.listed(0.0, row as f32);
                assert!(
                    scroll <= end
                        && place.min.y - scroll >= LIST - 0.1
                        && place.max.y - scroll <= room.y - BOTTOM + 0.1
                );
                assert!(plan.rows(scroll).contains(&row) && plan.rows(scroll).len() < 14);
            }
        }
    }
}
