//! The positions of the parts of the page, in layout units from the top left of the window.
use bevy::math::{Rect, Vec2};

/// Distance of the content from the left edge, where the menu is, and from the other edges.
pub const EDGE: f32 = 196.0;
pub const RIGHT: f32 = 46.0;
pub const TOP: f32 = 40.0;
pub const BOTTOM: f32 = 62.0;
/// Height of the logo and Play above the second part.
pub const HEAD: f32 = 76.0;
/// The top of the second part.
const START: f32 = 156.0;
pub const GAP: f32 = 24.0;
/// Size of the screenshots in the first part.
pub const SMALL: Vec2 = Vec2::new(356.0, 200.0);
/// Size of the first one in the second part, and of those next to it.
const LARGE: Vec2 = Vec2::new(995.0, 560.0);
const PAIR: Vec2 = Vec2::new(476.0, 268.0);
/// Width of the buttons of the first part.
const BUTTONS: f32 = 966.0;
const ROW: f32 = 86.0;
/// Between their last label and the screenshots.
pub const BESIDE: f32 = 40.0;
/// Height of the cards below, and the distance from their headings.
pub const CARD: f32 = 116.0;
pub const HEADING: f32 = 60.0;
const CARD_GAP: f32 = 16.0;
const LEAST: f32 = 300.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Room(pub Vec2);

impl Room {
    /// The number of screenshots in the first part, and the corner of the first one. `buttons` is the right end of the
    /// buttons, which depends on their number and the language. The screenshots make room: first there are fewer of
    /// them, and then the last one is above the buttons.
    pub fn shots(self, buttons: f32) -> (usize, Vec2) {
        let free = self.0.x - RIGHT - (buttons + BESIDE).max(BUTTONS);
        let fit = (((free + GAP) / (SMALL.x + GAP)) as usize).min(3);
        let count = fit.max(1);
        let above = if fit == 0 { ROW + GAP } else { 0.0 };
        (count, Vec2::new(self.0.x - RIGHT + GAP - count as f32 * (SMALL.x + GAP), self.0.y - BOTTOM - SMALL.y - above))
    }

    /// A screenshot in the first part. Those without room wait beyond the edge.
    pub fn small(self, index: usize, first: Vec2) -> Rect {
        let pitch = SMALL.x + GAP;
        let left = first.x + index as f32 * pitch;
        let over = (left + SMALL.x - (self.0.x - RIGHT)) / pitch;
        let corner = Vec2::new(left + 100.0 * over.clamp(0.0, 1.0), first.y);
        Rect::from_corners(corner, corner + SMALL)
    }

    /// The same one in the second part, before scrolling.
    pub fn large(index: usize) -> Rect {
        let Some(at) = index.checked_sub(1) else {
            return Rect::from_corners(Vec2::new(EDGE, START), Vec2::new(EDGE, START) + LARGE);
        };
        let spot = Vec2::new((at / 2) as f32, (at % 2) as f32) * (PAIR + GAP);
        let corner = Vec2::new(EDGE + LARGE.x + GAP, START) + spot;
        Rect::from_corners(corner, corner + PAIR)
    }

    /// A screenshot on its way from the first part to the second. The upper ones are faster, and those further back
    /// come later, so that they never cover each other.
    pub fn between(self, index: usize, first: Vec2, reel: f32, down: f32) -> Rect {
        let (small, large) = (self.small(index, first), Self::large(index));
        let (early, late) = (early(down), down * down);
        let part = match index {
            0 => Vec2::splat(down),
            1 => Vec2::new(down, early),
            _ if index % 2 == 1 => Vec2::new(late, early),
            _ => Vec2::new(late, down),
        };
        let corner = small.min + (large.min - Vec2::new(reel, 0.0) - small.min) * part;
        Rect::from_corners(corner, corner + small.size().lerp(large.size(), down))
    }

    /// The scroll position of the screenshots at which the one in focus is visible. Changes only when necessary.
    pub fn reel(self, focus: usize, count: usize, now: f32) -> f32 {
        let right = self.0.x - RIGHT;
        let place = Self::large(focus);
        let end = (0..count).map(|index| Self::large(index).max.x).fold(0.0, f32::max);
        now.clamp(place.max.x - right, place.min.x - EDGE).clamp(0.0, (end - right).max(0.0))
    }

    /// The top of the cards.
    pub fn cards(self, shots: bool) -> f32 {
        if shots { self.0.y - BOTTOM - CARD } else { START + HEADING }
    }

    /// The fourth part, from left to right: how well the game runs, links, and the whole row of add-ons. `links` is
    /// whether there are any. Relative to the top of the cards.
    pub fn facts(self, facts: usize, links: bool) -> [Rect; 3] {
        let right = self.0.x - RIGHT;
        let wide = right - EDGE > 2000.0;
        let column = if wide { 330.0 } else { 270.0 };
        // The text needs no space after it.
        let facts = Rect::new(EDGE, 0.0, EDGE + column * facts as f32 - 30.0 * (facts > 0) as u8 as f32, CARD);
        let start = if facts.width() > 0.0 { facts.max.x + if wide { 60.0 } else { 40.0 } } else { EDGE };
        let pills = Rect::new(start, 0.0, start + if links { 396.0 } else { 0.0 }, CARD);
        let start = if links { pills.max.x + if wide { 64.0 } else { 44.0 } } else { start };
        [facts, pills, Rect::new(start, 0.0, right, CARD)]
    }

    /// The number of facts that fit next to the add-ons.
    pub fn most_facts(self) -> usize {
        if self.0.x > 1700.0 { 2 } else { 1 }
    }

    /// An add-on in its row, and how many of them fit.
    pub fn extra(row: Rect, index: usize) -> (Rect, usize) {
        let count = (((row.width() + CARD_GAP) / (470.0 + CARD_GAP)) as usize).max(1);
        let width = ((row.width() + CARD_GAP) / count as f32 - CARD_GAP).min(740.0);
        let left = row.min.x + index as f32 * (width + CARD_GAP);
        (Rect::new(left, 0.0, left + width, CARD), count)
    }

    /// Left edge and width of the first price, and how many fit. The positions of the rest come from `price`.
    fn prices(self, times: bool) -> (f32, f32, usize) {
        let left = Self::beat(times).max.x + if times { 120.0 } else { 64.0 };
        let free = self.0.x - RIGHT - left;
        let count = (((free + CARD_GAP) / (LEAST + CARD_GAP)) as usize).clamp(1, 3);
        (left, (free + CARD_GAP) / count as f32 - CARD_GAP, count)
    }

    pub fn offers(self, times: bool) -> usize {
        self.prices(times).2
    }

    /// How long the game takes: numbers, or a card with a link. Relative to the top of the cards, like the prices.
    pub fn beat(times: bool) -> Rect {
        Rect::new(EDGE, 0.0, EDGE + if times { 520.0 } else { 400.0 }, CARD)
    }

    pub fn price(self, index: usize, times: bool) -> Rect {
        let (left, width, _) = self.prices(times);
        let left = left + index as f32 * (width + CARD_GAP);
        Rect::new(left, 0.0, left + width, CARD)
    }
}

/// Ahead of the rest on the way down, and behind on the way back.
pub fn early(down: f32) -> f32 {
    1.0 - (1.0 - down) * (1.0 - down)
}

pub fn mix(from: Rect, to: Rect, part: f32) -> Rect {
    Rect { min: from.min.lerp(to.min, part), max: from.max.lerp(to.max, part) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [Vec2; 4] =
        [Vec2::new(2544.0, 1044.0), Vec2::new(1884.0, 1044.0), Vec2::new(1464.0, 1044.0), Vec2::new(1464.0, 1300.0)];

    #[test]
    fn everything_stays_in_the_window() {
        for screen in SCREENS {
            let room = Room(screen);
            for buttons in [0.0, 1100.0, 1400.0, 1700.0] {
                let (count, first) = room.shots(buttons);
                let place = room.small(0, first);
                assert!(
                    place.min.x >= buttons + BESIDE || place.max.y <= screen.y - BOTTOM - ROW,
                    "{screen} {buttons}"
                );
                assert_eq!(room.small(count - 1, first).max.x, screen.x - RIGHT);
                assert!(room.small(count, first).min.x > screen.x);
            }
            assert!(room.cards(true) - HEADING > Room::large(2).max.y);
            for times in [false, true] {
                let last = room.price(room.offers(times) - 1, times);
                assert!((last.max.x - (screen.x - RIGHT)).abs() < 0.1 && last.width() >= LEAST, "{screen}");
            }
        }
        assert_eq!(SCREENS.map(|screen| Room(screen).shots(0.0).0), [3, 2, 1, 1]);
        assert_eq!(SCREENS.map(|screen| Room(screen).shots(1110.0).0), [3, 1, 1, 1]);
        for screen in SCREENS {
            let room = Room(screen);
            let [facts, links, extras] = room.facts(room.most_facts(), true);
            assert!(facts.max.x < links.min.x && links.max.x < extras.min.x);
            let (card, count) = Room::extra(extras, 0);
            assert!(
                card.width() >= 440.0 && Room::extra(extras, count - 1).0.max.x <= screen.x - RIGHT + 0.1,
                "{screen} {card:?}"
            );
        }
    }

    #[test]
    fn screenshots_do_not_cover_each_other_on_the_way() {
        for screen in SCREENS {
            let room = Room(screen);
            for (step, buttons) in (0..=50).flat_map(|step| [(step, 0.0), (step, 1110.0), (step, 1500.0)]) {
                let first = room.shots(buttons).1;
                let places = (0..7).map(|index| room.between(index, first, 0.0, step as f32 / 50.0));
                let places: Vec<_> = places.filter(|place| place.min.x < screen.x).collect();
                for (index, place) in places.iter().enumerate() {
                    for other in &places[index + 1..] {
                        let common = place.intersect(*other).size();
                        assert!(common.min_element() < 12.0, "{screen} {step} {buttons} {index} {common}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_row_scrolls_only_when_it_has_to() {
        for screen in SCREENS {
            let room = Room(screen);
            let mut at = 0.0;
            for focus in (0..7).chain((0..7).rev()) {
                at = room.reel(focus, 7, at);
                let place = Room::large(focus);
                assert!(
                    place.min.x - at >= EDGE - 0.1 && place.max.x - at <= screen.x - RIGHT + 0.1,
                    "{screen} {focus}"
                );
            }
            assert_eq!(at, 0.0);
        }
        assert_eq!(Room(SCREENS[0]).reel(2, 5, 0.0), 0.0);
    }
}
