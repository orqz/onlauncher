//! Where the parts of the page go. Layout units, measured from the top left of the window.
use bevy::math::{Rect, Vec2};

/// Distance of the content from the left edge, where the menu is, and from the others.
pub const EDGE: f32 = 196.0;
pub const RIGHT: f32 = 46.0;
pub const TOP: f32 = 40.0;
pub const BOTTOM: f32 = 62.0;
/// Height of the logo and Play above the second part.
pub const HEAD: f32 = 76.0;
/// The top of the second part.
const START: f32 = 156.0;
const GAP: f32 = 24.0;
/// Screenshots in the first part.
const SMALL: Vec2 = Vec2::new(356.0, 200.0);
/// The first one of the second part, and those next to it.
const LARGE: Vec2 = Vec2::new(995.0, 560.0);
const PAIR: Vec2 = Vec2::new(476.0, 268.0);
/// Room for the buttons of the first part.
const BUTTONS: f32 = 966.0;
const PRICES: f32 = 160.0;
/// The cards below, and from their headings to them.
pub const CARD: f32 = 116.0;
pub const HEADING: f32 = 60.0;
const CARD_GAP: f32 = 16.0;
const LEAST: f32 = 300.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Room(pub Vec2);

impl Room {
    /// How many screenshots stand in the first part.
    pub fn shots(self) -> usize {
        let free = self.0.x - RIGHT - BUTTONS;
        (((free + GAP) / (SMALL.x + GAP)) as usize).clamp(1, 3)
    }

    /// A screenshot in the first part. Those without room wait beyond the edge.
    pub fn small(self, index: usize) -> Rect {
        self.of(index, self.shots())
    }

    /// The longest row of buttons, with one for prices, needs the place of a screenshot on most screens.
    pub fn is_tight(self) -> bool {
        self.small(0).min.x < BUTTONS + PRICES
    }

    fn of(self, index: usize, count: usize) -> Rect {
        let pitch = SMALL.x + GAP;
        let start = self.0.x - RIGHT + GAP - count as f32 * pitch;
        let away = if index < count { 0.0 } else { 100.0 };
        let corner = Vec2::new(start + index as f32 * pitch + away, self.0.y - BOTTOM - SMALL.y);
        Rect::from_corners(corner, corner + SMALL)
    }

    /// The same one in the second part, before the row is scrolled.
    pub fn large(index: usize) -> Rect {
        let Some(at) = index.checked_sub(1) else {
            return Rect::from_corners(Vec2::new(EDGE, START), Vec2::new(EDGE, START) + LARGE);
        };
        let spot = Vec2::new((at / 2) as f32, (at % 2) as f32) * (PAIR + GAP);
        let corner = Vec2::new(EDGE + LARGE.x + GAP, START) + spot;
        Rect::from_corners(corner, corner + PAIR)
    }

    /// A screenshot on its way from the first part to the second. The upper ones hurry up, and those further back
    /// come later, so that they never cover each other. `fewer` goes from 0 to 1 when one has to leave the first part.
    pub fn between(self, index: usize, reel: f32, down: f32, fewer: f32) -> Rect {
        let small = mix(self.small(index), self.of(index, self.shots() - 1), fewer);
        let large = Self::large(index);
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

    /// How far the row of screenshots is scrolled, so that the one in focus is in view. Moves only when it has to.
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

    /// Left edge and width of the first price, and how many fit. The rest follow at `price`.
    fn prices(self, times: bool) -> (f32, f32, usize) {
        let left = Self::beat(times).max.x + if times { 120.0 } else { 64.0 };
        let free = self.0.x - RIGHT - left;
        let count = (((free + CARD_GAP) / (LEAST + CARD_GAP)) as usize).clamp(1, 3);
        (left, (free + CARD_GAP) / count as f32 - CARD_GAP, count)
    }

    pub fn offers(self, times: bool) -> usize {
        self.prices(times).2
    }

    /// How long the game takes: numbers, or a card with a link. Measured from the top of the cards, like the prices.
    pub fn beat(times: bool) -> Rect {
        Rect::new(EDGE, 0.0, EDGE + if times { 520.0 } else { 400.0 }, CARD)
    }

    pub fn price(self, index: usize, times: bool) -> Rect {
        let (left, width, _) = self.prices(times);
        let left = left + index as f32 * (width + CARD_GAP);
        Rect::new(left, 0.0, left + width, CARD)
    }
}

/// Goes ahead of the rest on the way down, and stays behind on the way back.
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
            assert!(room.small(0).min.x >= BUTTONS, "{screen}");
            assert_eq!(room.small(room.shots() - 1).max.x, screen.x - RIGHT);
            assert!(room.small(room.shots()).min.x > screen.x);
            assert!(room.cards(true) - HEADING > Room::large(2).max.y);
            for times in [false, true] {
                let last = room.price(room.offers(times) - 1, times);
                assert!((last.max.x - (screen.x - RIGHT)).abs() < 0.1 && last.width() >= LEAST, "{screen}");
            }
        }
        assert_eq!(Room(SCREENS[0]).shots(), 3);
        // Only the widest one has room for the button for prices next to all its screenshots.
        assert_eq!(SCREENS.map(|screen| Room(screen).is_tight()), [false, true, true, true]);
    }

    #[test]
    fn screenshots_do_not_cover_each_other_on_the_way() {
        for screen in SCREENS {
            let room = Room(screen);
            for (step, fewer) in (0..=50).flat_map(|step| [(step, 0.0), (step, 0.5), (step, 1.0)]) {
                let places = (0..7).map(|index| room.between(index, 0.0, step as f32 / 50.0, fewer));
                let places: Vec<_> = places.filter(|place| place.min.x < screen.x).collect();
                for (index, place) in places.iter().enumerate() {
                    for other in &places[index + 1..] {
                        let common = place.intersect(*other).size();
                        assert!(common.min_element() < 12.0, "{screen} {step} {fewer} {index} {common}");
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
