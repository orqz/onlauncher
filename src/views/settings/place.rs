//! Where everything in the settings goes, in layout units.
use crate::{
    backdrop::INSET,
    settings::{Item, LINE, Section, Settings, Stop},
    theme,
};
use bevy::prelude::*;

pub const CARD: f32 = 116.0;
const PITCH: f32 = CARD + 14.0;
/// Around the rows in the panel.
pub const RIM: f32 = 16.0;
/// Left and right of what is in a row.
pub const PAD: f32 = 34.0;
/// Nine of them fit on the screen.
const ROW: f32 = 101.0;
const NUMBERS: f32 = 198.0;
const FIELD: f32 = 456.0;
/// The panel moves down on low screens, to stay clear of the profile.
const LEAST: f32 = 150.0;
pub const CHIP: f32 = 43.0;
const CHIP_GAP: f32 = 12.0;
const CHIPS_TOP: f32 = 76.0;
/// The words in them are measured by hand, as nothing moves between lines then.
const CHIP_WIDTHS: [f32; 9] = [77.0, 147.0, 103.0, 81.0, 81.0, 84.0, 179.0, 94.0, 112.0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    pub screen: Vec2,
    /// Pixels per unit.
    pub unit: f32,
    pub card: f32,
    pub panel: Vec2,
    /// Left end and width of the picture that shows the overlay, if there is room for it.
    pub preview: Option<(f32, f32)>,
    pub text: theme::TextSize,
}

impl Layout {
    /// `faces` is whether friends stand at the right edge.
    pub fn new(screen: Vec2, unit: f32, faces: bool) -> Self {
        let wide = screen.x >= 2500.0;
        let (card, gap, panel) = if wide { (410.0, 24.0, 860.0) } else { (300.0, 20.0, 760.0) };
        let left = theme::EDGE + card + gap;
        let start = left + panel + if wide { 48.0 } else { 24.0 };
        let end = screen.x - INSET - 46.0 - if faces { 98.0 } else { 0.0 };
        let width = (end - start).min(810.0);
        Self {
            screen,
            unit,
            card,
            panel: Vec2::new(left, panel),
            preview: (width >= 320.0).then_some((start, width)),
            text: default(),
        }
    }

    pub fn card(&self, section: Section) -> Rect {
        let top =
            (self.screen.y - PITCH * Section::ALL.len() as f32 + PITCH - CARD) / 2.0 + section.index() as f32 * PITCH;
        rect(theme::EDGE, top, self.card, CARD)
    }

    /// Width of what is in a row.
    pub fn inner(&self) -> f32 {
        self.panel.y - (RIM + PAD) * 2.0
    }

    pub fn panel(&self, settings: &Settings) -> Rect {
        let rows = settings.items().into_iter().map(|item| self.height(settings, item)).sum::<f32>() + RIM * 2.0;
        let height = if settings.field.is_some() { FIELD } else { rows };
        let top = ((self.screen.y - height) / 2.0).max(LEAST.min(self.screen.y - height - INSET - 20.0));
        rect(self.panel.x, top, self.panel.y, height)
    }

    /// A row, measured from the panel.
    pub fn row(&self, settings: &Settings, item: Item) -> Rect {
        let above = settings
            .items()
            .into_iter()
            .take_while(|other| *other != item)
            .map(|item| self.height(settings, item))
            .sum::<f32>();
        rect(RIM, RIM + above, self.panel.y - RIM * 2.0, self.height(settings, item))
    }

    /// Rows with large letters are higher, as long as all of them fit.
    fn height(&self, settings: &Settings, item: Item) -> f32 {
        if item == Item::Numbers {
            return NUMBERS;
        }
        let items = settings.items();
        let numbers = items.iter().filter(|item| **item == Item::Numbers).count() as f32;
        let free = self.screen.y - LEAST - INSET - 20.0 - RIM * 2.0 - numbers * NUMBERS;
        (self.text.of(1.0) * ROW).min(free / (items.len() as f32 - numbers)).max(ROW).floor()
    }

    pub fn stop(&self, stop: Stop) -> Rect {
        let width = self.panel.y - PAD * 2.0;
        let (left, wide) = match stop {
            Stop::Text => return rect(PAD, 206.0, width, 84.0),
            Stop::Page => (0.0, 270.0),
            Stop::Paste => (282.0, 150.0),
            Stop::Done => (444.0, 190.0),
        };
        rect(PAD + left, 348.0, wide, 74.0)
    }

    /// Where the white plate belongs, measured from the panel or, for a card, from the screen.
    pub fn focus(&self, settings: &Settings) -> (bool, Rect) {
        match &settings.field {
            _ if !settings.inside => (false, self.card(settings.section)),
            Some(field) => (true, self.stop(field.stop)),
            None => (true, self.row(settings, settings.item())),
        }
    }
}

/// A number in the overlay's row of them, measured from the row.
pub fn chip(at: usize) -> Rect {
    let first = at / LINE * LINE;
    let left = CHIP_WIDTHS[first..at].iter().map(|width| width + CHIP_GAP).sum::<f32>();
    rect(PAD + left, CHIPS_TOP + (at / LINE) as f32 * (CHIP + CHIP_GAP), CHIP_WIDTHS[at], CHIP)
}

fn rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect::new(left, top, left + width, top + height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{CHIPS, Field, Service, Sight};

    #[test]
    fn everything_fits_on_every_screen() {
        for screen in [(2580.0, 1080.0), (1920.0, 1080.0), (1728.0, 1080.0), (1500.0, 1080.0), (1500.0, 1200.0)] {
            for (faces, text) in [(false, 0), (true, 0), (true, 2)] {
                let layout = Layout { text: theme::TextSize(text), ..Layout::new(Vec2::from(screen), 1.0, faces) };
                let right = layout.preview.map_or(layout.panel.x + layout.panel.y, |(left, width)| left + width);
                assert!(right <= screen.0 - INSET - 46.0, "{layout:?}");
                for section in Section::ALL {
                    let game = Some(("one".to_owned(), "Crab".to_owned()));
                    let mut settings = Settings::default();
                    settings.sight = Some(Sight { on: true, game });
                    settings.section = section;
                    let panel = layout.panel(&settings);
                    assert!(panel.min.y >= 100.0 && panel.max.y <= screen.1 - INSET, "{panel:?}");
                    let last = *settings.items().last().unwrap();
                    assert_eq!(layout.row(&settings, last).max.y + RIM, panel.height());
                    settings.field = Some(Field::new(Service::Beat));
                    assert!(layout.stop(Stop::Done).max.x <= layout.panel.y - PAD);
                }
                assert!((0..CHIPS.len()).all(|at| chip(at).max.x <= layout.inner() + PAD));
            }
        }
        assert!(chip(CHIPS.len() - 1).max.y <= NUMBERS - 20.0);
    }

    #[test]
    fn the_drawing_is_met_on_a_wide_screen() {
        let layout = Layout::new(Vec2::new(2580.0, 1080.0), 4.0 / 3.0, true);
        assert_eq!((layout.panel.x, layout.preview), (648.0, Some((1556.0, 810.0))));
        assert_eq!(layout.card(Section::Overlay), rect(214.0, 612.0, 410.0, 116.0));
    }
}
