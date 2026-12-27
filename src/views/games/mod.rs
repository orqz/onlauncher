//! All games: covers in a grid, or in one large row while there are only a few. Filters and a search are above them.
//!
//! The games on the home screen are the same objects here. Their covers fly from the list to the grid and back.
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
    backdrop::{Boot, INSET, Stage},
    friends::Friends,
    state::App,
    theme,
};
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};

/// Top of the filters, the letters, and their height.
const TOP: f32 = INSET + 40.0;
const KEYS: f32 = INSET + 178.0;
const BAR: f32 = 76.0;
const GAP: f32 = 24.0;
/// Space for the words below the selected cover.
const WORDS: f32 = 100.0;
/// The same with a title of two lines.
const TWO_LINES: f32 = 128.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>()
        .init_resource::<Flight>()
        .init_resource::<grid::Bottom>()
        .add_systems(Update, land.in_set(Draw).after(super::switch).before(home::Home))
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
                .run_if(ready),
        );
}

/// Also while the screen is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Search && slide.seen() > 0.0);
    boot.ready() && (leaving || Screen::of(&app) == Screen::Search)
}

/// What the home screen and this one know about the covers they share.
#[derive(Resource, Default)]
pub struct Flight {
    /// Where covers are on the home screen, by game id, and the white plate behind one of them.
    pub spots: HashMap<String, Rect>,
    pub plate: Rect,
    /// Covers this screen has taken over. The home screen leaves their places empty.
    pub carried: HashSet<String>,
    /// Covers of the collection that opens, and those of the grid when one closes.
    pub fan: HashMap<String, Rect>,
    pub cards: HashMap<String, Rect>,
    /// The white tile of the collection that opens. It becomes the plate behind the first cover.
    pub tile: Option<Rect>,
    /// This screen was closed since it was drawn last.
    closed: bool,
}

/// Runs always, so that it also notices when this screen is gone.
fn land(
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
    // Home has its own light, and brings it along at its own pace.
    if row {
        stage.shade = stage.shade.max(1.2 * seen);
    }
    // Around a game that opens it stays the way it is.
    if portal.around().is_some_and(|(screen, _)| screen == Screen::Search) {
        *blur = !row as u8 as f32;
        if portal.is_moving() {
            return;
        }
    }
    *blur =
        if seen < 0.01 { 0.0 } else { theme::approach(*blur, !row as u8 as f32, 12.0, time.delta_secs().min(0.05)) };
    stage.blur = stage.blur.max(*blur * seen);
}

/// How the games stand.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Kind {
    /// One large row, with the logo of the selected game above it.
    Row,
    #[default]
    Grid,
    /// A few found games, below the letters.
    Found,
}

/// What decides how the games stand.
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

/// Where the parts go, in layout units from the top left of the screen.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    kind: Kind,
    searching: bool,
    /// Where the games start, and the width they have.
    left: f32,
    room: f32,
    columns: usize,
    card: Vec2,
    /// From one game to the next.
    pitch: Vec2,
    top: f32,
    /// Rows that stay above the selected one.
    lead: usize,
}

impl Layout {
    fn new(screen: Vec2, unit: f32, friends: bool, needs: Needs) -> Self {
        let Needs { count, row, searching, typed, panel } = needs;
        // The faces of friends stand at the right edge.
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
                // Smaller covers hang a little lower, so that they stay in the middle of their space.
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

    /// How many rows so many games need.
    fn rows(&self, count: usize) -> usize {
        count.div_ceil(self.columns)
    }

    /// How far the games are scrolled for a row to be where the selected one belongs.
    fn rest(&self, row: f32) -> f32 {
        (row - self.lead as f32).max(0.0) * self.pitch.y
    }

    /// The middle of a cover before anything is scrolled.
    fn place(&self, index: usize) -> Vec2 {
        let spot = Vec2::new(self.column(index) as f32, self.row(index) as f32);
        Vec2::new(self.left, self.top) + spot * self.pitch + self.card / 2.0
    }

    /// Width to keep pictures at. Few different ones, so that nothing is loaded again for a small change.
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
    // On the way out everything keeps its size.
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
    fn it_is_as_drawn() {
        let few = layout(2580.0, 6, false);
        assert_eq!((few.kind, few.card, few.top, few.pitch.x), (Kind::Row, Vec2::new(320.0, 480.0), 420.0, 366.0));
        let many = layout(2580.0, 200, false);
        assert_eq!((many.kind, many.columns, many.top, many.lead), (Kind::Grid, 9, 174.0, 1));
        assert!((many.card.x - 218.0).abs() < 1.0);
        let found = layout(2580.0, 5, true);
        assert_eq!((found.kind, found.card, found.top), (Kind::Found, Vec2::new(400.0, 600.0), 348.0));
        assert_eq!((layout(2580.0, 6, true).kind, layout(2580.0, 0, true).kind), (Kind::Grid, Kind::Grid));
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
