//! All games: covers in a grid, or in one large row while there are only a few. Filters and a search are above them.
//!
//! The covers of the home screen are the same entities here. They fly from the list to the grid and back.
mod bar;
mod below;
mod facts;
mod grid;
mod panel;
mod past;
mod search;
mod tiles;

use super::{Draw, Screen, Slide, home, unit};
use crate::{
    backdrop::{INSET, Stage},
    friends::Friends,
    motion::passed,
    state::App,
    theme,
    views::drawn,
};
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};

/// Top of the filters and of the letters, and their height.
const TOP: f32 = INSET + 40.0;
const KEYS: f32 = INSET + 178.0;
const BAR: f32 = 76.0;
const GAP: f32 = 24.0;
/// Space for the text below the selected cover.
const WORDS: f32 = 100.0;
/// The same with a title of two lines.
const TWO_LINES: f32 = 128.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>()
        .init_resource::<Flight>()
        .init_resource::<grid::Bottom>()
        .add_systems(Update, settle_covers.in_set(Draw).after(super::switch).before(home::Home))
        .add_systems(
            Update,
            (
                measure,
                bar::update,
                search::field,
                search::keys,
                past::update,
                panel::update,
                tiles::update,
                grid::update,
                below::hint,
                below::empty,
                below::signs,
                facts::update,
            )
                .chain()
                .in_set(Draw)
                .after(home::Home)
                .run_if(drawn(Screen::Search)),
        );
}

/// The covers that the home screen and this one share.
#[derive(Resource, Default)]
pub struct Flight {
    /// The rectangles of covers on the home screen, by game id, and of the white plate behind one of them.
    pub spots: HashMap<String, Rect>,
    pub plate: Rect,
    /// Covers that this screen has taken over. The home screen leaves their places empty.
    pub carried: HashSet<String>,
    /// Covers of the collection that opens, and those of the grid when one closes.
    pub fan: HashMap<String, Rect>,
    pub cards: HashMap<String, Rect>,
    /// The white tile of the collection that opens. It becomes the plate behind the first cover.
    pub tile: Option<Rect>,
    /// This screen was closed since the last frame.
    closed: bool,
}

/// Always runs, so that it also notices when this screen is gone.
fn settle_covers(
    app: Res<App>,
    screens: Query<(&Screen, &Slide)>,
    mut flight: ResMut<Flight>,
    mut stage: ResMut<Stage>,
    portal: Res<super::Portal>,
    time: Res<Time>,
    mut blur: Local<f32>,
) {
    let Some((_, slide)) = screens.iter().find(|(screen, _)| **screen == Screen::Search) else { return };
    let open = Screen::of(&app) == Screen::Search;
    if !open && slide.seen() < 0.01 {
        flight.carried.clear();
        flight.closed = true;
    }
    let (row, seen) = (app.grid.is_row(), slide.seen());
    // The home screen controls its own background.
    if row {
        stage.shade = stage.shade.max(1.2 * seen);
    }
    // Behind a page that opens, the background does not change.
    if portal.around().is_some_and(|(screen, _)| screen == Screen::Search) {
        *blur = !row as u8 as f32;
        if portal.is_moving() {
            return;
        }
    }
    *blur = if seen < 0.01 { 0.0 } else { theme::approach(*blur, !row as u8 as f32, 12.0, passed(&time)) };
    stage.blur = stage.blur.max(*blur * seen);
}

/// The arrangement of the games.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Kind {
    /// One large row, with the logo of the selected game above it.
    Row,
    #[default]
    Grid,
    /// A few search results, below the letters.
    Found,
}

/// The state that decides the arrangement.
#[derive(Clone, Copy, Default)]
struct Needs {
    count: usize,
    /// Few enough for one large row.
    row: bool,
    searching: bool,
    typed: bool,
    /// The panel with the filters is open.
    panel: bool,
}

/// The positions of all parts, in layout units from the top left of the screen.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    kind: Kind,
    searching: bool,
    /// Left edge of the games, and their width.
    left: f32,
    room: f32,
    columns: usize,
    card: Vec2,
    /// Distance from one game to the next.
    pitch: Vec2,
    top: f32,
    /// Rows that stay visible above the selected one.
    lead: usize,
}

impl Layout {
    fn new(screen: Vec2, unit: f32, friends: bool, needs: Needs) -> Self {
        let Needs { count, row, searching, typed, panel } = needs;
        // The faces of friends are at the right edge.
        let right = if friends { theme::EDGE } else { home::EDGE };
        let left = theme::EDGE + if panel { panel::WIDTH + panel::GAP } else { 0.0 };
        let room = screen.x - left - right;
        let kind = match count {
            1..=5 if typed => Kind::Found,
            _ if row => Kind::Row,
            _ => Kind::Grid,
        };
        let one = |most: f32, columns: usize, gap: f32| {
            let width = ((room - (columns - 1) as f32 * gap) / columns as f32).min(most);
            let gap = ((room - columns as f32 * width) / (columns - 1) as f32).min(46.0).max(gap);
            (columns, Vec2::new(width, width * 1.5), gap)
        };
        let (columns, card, gap) = match kind {
            Kind::Row => one(320.0, crate::grid::ROW, GAP),
            Kind::Found => one(400.0, 5, 38.0),
            Kind::Grid => {
                let columns = match panel {
                    true => ((room + GAP) / (264.0 + GAP) + 0.1).floor().max(2.0),
                    false => ((room + GAP) / (218.0 + GAP) + 0.03).floor().max(3.0),
                };
                let width = (room - (columns - 1.0) * GAP) / columns;
                (columns as usize, Vec2::new(width, width * 1.5), GAP)
            }
        };
        let top = INSET
            + match kind {
                // Smaller covers are a little lower, so that they stay centred in their space.
                Kind::Row => 402.0 + (480.0 - card.y) * 0.4,
                Kind::Found => 330.0 + (600.0 - card.y) * 0.25,
                Kind::Grid if searching => 178.0 + BAR + 40.0,
                Kind::Grid => 156.0,
            };
        let pitch = card + Vec2::new(gap, GAP);
        let lead = (top + pitch.y + card.y + TWO_LINES <= screen.y - INSET) as usize;
        Self { screen, unit, kind, searching, left, room, columns, card, pitch, top, lead }
    }

    fn row(&self, index: usize) -> usize {
        index / self.columns
    }

    fn column(&self, index: usize) -> usize {
        index % self.columns
    }

    /// The number of rows for this many games.
    fn rows(&self, count: usize) -> usize {
        count.div_ceil(self.columns)
    }

    /// The scroll position that puts a row where the selected one belongs.
    fn rest(&self, row: f32) -> f32 {
        (row - self.lead as f32).max(0.0) * self.pitch.y
    }

    /// The centre of a cover before scrolling.
    fn place(&self, index: usize) -> Vec2 {
        let spot = Vec2::new(self.column(index) as f32, self.row(index) as f32);
        Vec2::new(self.left, self.top) + spot * self.pitch + self.card / 2.0
    }

    /// The width of pictures in memory. Only a few different ones, so that a small change does not load everything
    /// again.
    fn pixels(&self) -> u32 {
        ((self.card.x * self.unit / 160.0).ceil() as u32 * 160).clamp(320, 640)
    }
}

fn measure(
    window: Single<&Window>,
    scale: Res<UiScale>,
    friends: Res<Friends>,
    mut app: ResMut<App>,
    mut layout: ResMut<Layout>,
) {
    // While the screen closes everything keeps its size.
    if Screen::of(&app) != Screen::Search {
        return;
    }
    let search = app.grid.search.as_deref();
    let (searching, typed) = (search.is_some(), search.is_some_and(|search| !search.trim().is_empty()));
    let screen = window.size() / scale.0;
    let needs =
        Needs { count: app.grid.shown.len(), row: app.grid.is_row(), searching, typed, panel: app.grid.sift.is_some() };
    let now = Layout::new(screen, unit(&window, &scale), friends.connected, needs);
    layout.set_if_neq(now);
    if app.grid.columns != now.columns {
        app.grid.columns = now.columns;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(width: f32, count: usize, searching: bool) -> Layout {
        let needs =
            Needs { count, row: !searching && count <= crate::grid::ROW, searching, typed: searching, panel: false };
        Layout::new(Vec2::new(width, 1080.0), 4.0 / 3.0, true, needs)
    }

    #[test]
    fn a_few_games_are_in_one_row() {
        let kind = |count, searching| layout(2580.0, count, searching).kind;
        assert_eq!((kind(6, false), kind(200, false)), (Kind::Row, Kind::Grid));
        assert_eq!((kind(5, true), kind(6, true), kind(0, true)), (Kind::Found, Kind::Grid, Kind::Grid));
    }

    #[test]
    fn the_panel_stands_next_to_the_games() {
        for (width, columns) in [(2580.0, 5), (1920.0, 3), (1500.0, 2)] {
            let layout =
                Layout::new(Vec2::new(width, 1080.0), 4.0 / 3.0, true, Needs { count: 3, panel: true, ..default() });
            assert_eq!((layout.kind, layout.columns, layout.left), (Kind::Grid, columns, 890.0));
            assert!(layout.place(columns - 1).x + layout.card.x / 2.0 <= width - theme::EDGE + 0.5);
        }
    }

    #[test]
    fn everything_fits_on_any_screen() {
        for width in [1500.0, 1920.0, 2580.0, 3840.0] {
            for (count, searching) in [(6, false), (200, false), (5, true), (40, true)] {
                let layout = layout(width, count, searching);
                let right = layout.place(layout.columns - 1).x + layout.card.x / 2.0;
                assert!(right <= theme::EDGE + layout.room + 0.5, "{layout:?}");
                let below = layout.top + layout.lead as f32 * layout.pitch.y + layout.card.y + WORDS;
                assert!(below <= layout.screen.y - INSET, "{layout:?}");
            }
        }
    }

    #[test]
    fn the_selected_row_rests_where_the_drawing_has_it() {
        let layout = layout(2580.0, 200, false);
        assert_eq!((layout.rest(0.0), layout.rest(1.0), layout.rest(3.0)), (0.0, 0.0, 2.0 * layout.pitch.y));
        assert_eq!((layout.rows(200), layout.row(10), layout.column(10)), (23, 1, 1));
    }
}
