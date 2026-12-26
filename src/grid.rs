//! The All games screen: which games it shows, and what is in focus. Drawn by `views::games`.
use crate::{
    state::{Action, App, PICKS, Tab, picks},
    worker::Worker,
};
use onlauncher_core::{Game, Shelf, Source};

/// The most games that stand in one large row instead of a grid.
pub const ROW: usize = PICKS;
/// The letters to choose from while searching, then a space, then taking one back.
pub const KEYS: usize = 28;
const LETTERS: usize = 26;
const LONGEST: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    Filters,
    /// The button behind the filters.
    Search,
    /// The letters, while searching.
    Keys,
    #[default]
    Games,
    /// The words below the games that lead to the settings.
    Hint,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Shelf(Shelf),
    Installed,
    Missing,
    Console(String),
}

impl Filter {
    pub fn name(&self) -> &str {
        match self {
            Filter::All | Filter::Shelf(Shelf::None) => "All",
            Filter::Shelf(Shelf::Playing) => "Playing",
            Filter::Shelf(Shelf::Backlog) => "Backlog",
            Filter::Shelf(Shelf::Finished) => "Finished",
            Filter::Installed => "Installed",
            Filter::Missing => "Not installed",
            Filter::Console(name) => name,
        }
    }

    /// Filters of one kind stand together, with a thin line between the kinds.
    pub fn kind(&self) -> u8 {
        match self {
            Filter::All | Filter::Shelf(_) => 0,
            Filter::Installed | Filter::Missing => 1,
            Filter::Console(_) => 2,
        }
    }
}

#[derive(Default)]
pub struct Grid {
    /// As indices into `App::games`.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub part: Part,
    pub filter: Filter,
    /// What is searched for, while the search is open.
    pub search: Option<String>,
    pub key: usize,
    /// How many games stand side by side. The drawing knows.
    pub columns: usize,
}

/// What an action can change here, to tell which sound it gets.
#[derive(PartialEq)]
pub struct Spot {
    part: Part,
    selected: usize,
    filter: Filter,
    key: usize,
    letters: usize,
}

impl Grid {
    pub fn spot(&self) -> Spot {
        let letters = self.search.as_ref().map_or(0, String::len);
        Spot { part: self.part, selected: self.selected, filter: self.filter.clone(), key: self.key, letters }
    }

    /// Few enough games to show them large, with the art of the selected one.
    pub fn is_row(&self) -> bool {
        self.search.is_none() && self.shown.len() <= ROW
    }

    fn columns(&self) -> usize {
        self.columns.max(1)
    }
}

/// A title the way people type it: small letters, single spaces, and no signs.
fn plain(text: &str) -> String {
    let letters = text.chars().filter(|c| !matches!(c, '.' | '\'' | '’' | '™' | '®' | '©'));
    let spaced: String = letters.map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    spaced.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well a title fits what was typed. 0 is best, None is not at all.
fn rank(title: &str, wanted: &str) -> Option<u8> {
    let title = plain(title);
    match () {
        _ if title.starts_with(wanted) => Some(0),
        _ if title.contains(&format!(" {wanted}")) => Some(1),
        // Two letters are in nearly every title.
        _ if wanted.chars().count() > 2 && title.contains(wanted) => Some(2),
        _ => None,
    }
}

impl App {
    fn fits(&self, at: usize, filter: &Filter) -> bool {
        let game = &self.games[at];
        match filter {
            Filter::All => true,
            Filter::Shelf(shelf) => self.shelf(game) == *shelf,
            Filter::Installed => at < self.installed,
            Filter::Missing => at >= self.installed,
            Filter::Console(name) => game.platform == *name,
        }
    }

    /// The filters that have games, and how many. The one in use is always there.
    pub fn filters(&self) -> Vec<(Filter, usize)> {
        let mut filters = vec![Filter::All];
        filters.extend([Shelf::Playing, Shelf::Backlog, Shelf::Finished].map(Filter::Shelf));
        if self.installed < self.games.len() {
            filters.extend([Filter::Installed, Filter::Missing]);
        }
        let mut consoles: Vec<(&str, usize)> = vec![];
        for game in &self.games {
            match consoles.iter_mut().find(|(name, _)| *name == game.platform) {
                Some((_, count)) => *count += 1,
                None => consoles.push((&game.platform, 1)),
            }
        }
        if consoles.len() > 1 {
            consoles.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), *name));
            filters.extend(consoles.into_iter().map(|(name, _)| Filter::Console(name.into())));
        }
        if !filters.contains(&self.grid.filter) {
            filters.push(self.grid.filter.clone());
        }
        let count = |filter: &Filter| (0..self.games.len()).filter(|&at| self.fits(at, filter)).count();
        let counted = filters.into_iter().map(|filter| {
            let count = count(&filter);
            (filter, count)
        });
        counted.filter(|(filter, count)| *count > 0 || *filter == Filter::All || *filter == self.grid.filter).collect()
    }

    /// Decides which games are shown. The selection goes to `game` if it is among them.
    pub fn fill_grid(&mut self, game: Option<String>) {
        let mut order: Vec<usize> =
            picks(&self.games[..self.installed], &self.config).into_iter().map(|(at, _)| at).collect();
        let mut rest: Vec<usize> = (0..self.installed).filter(|at| !order.contains(at)).collect();
        rest.sort_by_cached_key(|&at| self.games[at].title.to_lowercase());
        order.extend(rest);
        order.extend(self.installed..self.games.len());
        match self.grid.search.as_deref().map(plain) {
            None => order.retain(|&at| self.fits(at, &self.grid.filter)),
            Some(wanted) if wanted.is_empty() => {}
            Some(wanted) => {
                let mut found: Vec<_> =
                    order.into_iter().filter_map(|at| Some((rank(&self.games[at].title, &wanted)?, at))).collect();
                found.sort_by_key(|(rank, _)| *rank);
                order = found.into_iter().map(|(_, at)| at).collect();
            }
        }
        self.grid.shown = order;
        // An open page keeps its game, even when that fits the filter no more.
        if self.tab == Tab::Search && self.page_open {
            let open = self.games.iter().position(|open| Some(&open.id) == game.as_ref());
            match open.filter(|at| !self.grid.shown.contains(at)) {
                Some(at) => self.grid.shown.insert(self.grid.selected.min(self.grid.shown.len()), at),
                None => self.page_open = open.is_some(),
            }
            self.viewing &= self.page_open;
        }
        let place = self.grid.shown.iter().position(|&at| Some(&self.games[at].id) == game.as_ref());
        if place.is_none() && self.tab == Tab::Search {
            self.settle = 0.0;
        }
        self.grid.selected = place.unwrap_or(0);
        self.touch();
    }

    fn grid_game(&self) -> Option<&Game> {
        self.grid.shown.get(self.grid.selected).map(|&at| &self.games[at])
    }

    /// Fills the grid again and stays on the same game.
    pub fn sort_grid(&mut self) {
        let game = self.grid_game().map(|game| game.id.clone());
        self.fill_grid(game);
    }

    /// Opens the grid with the game that is selected at home.
    pub fn open_grid(&mut self) {
        let game = self.home_game().map(|game| game.id.clone());
        self.grid = Grid { columns: self.grid.columns, ..Grid::default() };
        self.fill_grid(game);
    }

    fn open_search(&mut self) {
        self.grid.search = Some(String::new());
        self.grid.part = Part::Keys;
        self.fill_grid(None);
    }

    fn close_search(&mut self) {
        // A game that was found stays selected, also when it is not on the shelf of before.
        if self.grid.part == Part::Games
            && let Some(&at) = self.grid.shown.get(self.grid.selected)
            && !self.fits(at, &self.grid.filter)
        {
            self.grid.filter = Filter::All;
        }
        self.grid.search = None;
        self.grid.part = Part::Games;
        self.sort_grid();
    }

    /// Letters are typed rather than doing something.
    pub fn searching(&self) -> bool {
        self.tab == Tab::Search && self.grid.search.is_some() && !self.page_open && !self.menu
    }

    pub fn spell(&mut self, text: &str) {
        let Some(search) = &mut self.grid.search else { return };
        let before = search.len();
        for c in text.chars().filter(|c| !c.is_control()) {
            let double = c == ' ' && (search.is_empty() || search.ends_with(' '));
            if !double && search.chars().count() < LONGEST {
                search.extend(c.to_lowercase());
            }
        }
        if search.len() != before {
            self.grid.part = Part::Keys;
            self.fill_grid(None);
        }
    }

    pub fn unspell(&mut self) {
        if self.grid.search.as_mut().and_then(String::pop).is_some() {
            self.grid.part = Part::Keys;
            self.fill_grid(None);
        }
    }

    fn press_key(&mut self) {
        match self.grid.key {
            key @ 0..LETTERS => self.spell(&char::from(b'a' + key as u8).to_string()),
            LETTERS => self.spell(" "),
            _ => self.unspell(),
        }
    }

    fn step_filter(&mut self, step: isize) {
        let filters = self.filters();
        let at = filters.iter().position(|(filter, _)| *filter == self.grid.filter).unwrap_or(0);
        let next = at.saturating_add_signed(step).min(filters.len() - 1);
        self.set_filter(filters[next].0.clone());
    }

    fn set_filter(&mut self, filter: Filter) {
        if filter != self.grid.filter {
            self.grid.filter = filter;
            self.sort_grid();
        }
    }

    /// There is a line below the games that leads to the settings.
    pub fn grid_hint(&self) -> Option<&'static str> {
        let empty = self.grid.search.is_some() || self.grid.shown.is_empty();
        self.steam_hint().filter(|_| !empty)
    }

    pub fn act_grid(&mut self, action: Action, worker: &Worker) {
        let before = self.grid_game().map(|game| game.id.clone());
        let (columns, at) = (self.grid.columns(), self.grid.selected);
        let last = self.grid.shown.len().saturating_sub(1);
        let searching = self.grid.search.is_some();
        match (action, self.grid.part) {
            (Action::Back, _) if searching => self.close_search(),
            (Action::Back, _) => self.tab = Tab::Library,
            (Action::Search, _) if !searching => self.open_search(),
            (Action::Search, _) => self.grid.part = Part::Keys,
            (Action::Filter(index), _) => {
                if let Some((filter, _)) = self.filters().into_iter().nth(index) {
                    self.set_filter(filter);
                }
            }
            (Action::Key(key), _) => {
                (self.grid.part, self.grid.key) = (Part::Keys, key);
                self.press_key();
            }
            (Action::PageStep(step), _) if !searching => self.step_filter(step as isize),
            (Action::Play, _) if self.grid_game().is_some() => self.play(worker),
            (Action::Pick(index), _) if index != at || self.grid.part != Part::Games => {
                (self.grid.part, self.grid.selected) = (Part::Games, index.min(last));
            }

            (Action::Left, Part::Filters) if self.grid.filter == Filter::All => self.menu = true,
            (Action::Left, Part::Filters) => self.step_filter(-1),
            (Action::Right, Part::Filters) => {
                let end = self.filters().last().is_some_and(|(filter, _)| *filter == self.grid.filter);
                if end { self.grid.part = Part::Search } else { self.step_filter(1) }
            }
            (Action::Left, Part::Search) => self.grid.part = Part::Filters,
            (Action::Accept, Part::Search) => self.open_search(),
            (Action::Down | Action::Accept, Part::Filters) | (Action::Down, Part::Search) => {
                self.grid.part = Part::Games
            }

            (Action::Left, Part::Keys) if self.grid.key == 0 => self.menu = true,
            (Action::Left, Part::Keys) => self.grid.key -= 1,
            (Action::Right, Part::Keys) => self.grid.key = (self.grid.key + 1).min(KEYS - 1),
            (Action::Down, Part::Keys) if before.is_some() => self.grid.part = Part::Games,
            // Whoever types on a keyboard has no use for the letters on the screen.
            (Action::Accept, Part::Keys) if !self.gamepad => {
                if before.is_some() {
                    self.grid.part = Part::Games;
                }
            }
            (Action::Accept, Part::Keys) => self.press_key(),
            (Action::Shelf, Part::Keys) => self.unspell(),
            (Action::Trailer, Part::Keys) => self.spell(" "),

            (Action::Accept, Part::Hint) => {
                self.open_tab(Tab::Settings, worker);
                self.show_connections();
            }
            (Action::Up, Part::Hint) => self.grid.part = Part::Games,
            (Action::Left, Part::Hint) => self.menu = true,

            (Action::Left, Part::Games) if at.is_multiple_of(columns) => self.menu = true,
            (Action::Left, Part::Games) => self.grid.selected -= 1,
            (Action::Right, Part::Games) if at % columns + 1 < columns => self.grid.selected = (at + 1).min(last),
            (Action::Up, Part::Games) if at < columns => {
                self.grid.part = if searching { Part::Keys } else { Part::Filters };
            }
            (Action::Up, Part::Games) => self.grid.selected -= columns,
            (Action::Down, Part::Games) if at / columns < last / columns => {
                self.grid.selected = (at + columns).min(last);
            }
            (Action::Down, Part::Games) if self.grid_hint().is_some() => self.grid.part = Part::Hint,
            (Action::Accept | Action::Pick(_), Part::Games) if before.is_some() => self.open_page(),
            (Action::Accept, Part::Games) if self.games.is_empty() => self.open_tab(Tab::Add, worker),
            (Action::Accept, Part::Games) => self.set_filter(Filter::All),
            (Action::Shelf, Part::Games) => self.cycle_shelf(),
            (Action::Favourite | Action::Trailer, Part::Games) => self.toggle_favourite(),
            _ => {}
        }
        if self.tab == Tab::Search && self.grid_game().map(|game| &game.id) != before.as_ref() {
            self.settle = 0.0;
        }
    }

    /// Whether a game has to say where it is played.
    pub fn console(game: &Game) -> Option<&str> {
        (game.source == Source::Emulated).then_some(&*game.platform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{state::Button, worker::Msg};
    use onlauncher_core::{
        Config, LaunchTarget,
        library::owned::{Owned, OwnedGame},
    };

    fn game(title: &str) -> Game {
        Game {
            id: title.into(),
            title: title.into(),
            source: Source::Steam,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    fn owned(titles: &[&str]) -> Msg {
        let games = titles.iter().map(|title| OwnedGame { game: game(title) }).collect();
        Msg::Owned(Owned { games, problem: None }, 0)
    }

    fn library(titles: &[&str]) -> Msg {
        Msg::Library(titles.iter().map(|title| game(title)).collect())
    }

    /// An open grid, three games wide.
    fn app(titles: &[&str]) -> App {
        let mut app = App { config: Config::default(), ..App::default() };
        app.receive(library(titles));
        app.act(Action::AllGames, &Worker::default());
        app.grid.columns = 3;
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        let worker = Worker::default();
        actions.iter().for_each(|&action| app.act(action, &worker));
    }

    fn titles(app: &App) -> Vec<&str> {
        app.grid.shown.iter().map(|&at| app.games[at].title.as_str()).collect()
    }

    fn selected(app: &App) -> &str {
        app.game().map_or("", |game| &game.title)
    }

    const NINE: [&str; 9] = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];

    #[test]
    fn owned_games_come_last_and_never_at_home() {
        let mut app = app(&["a", "b"]);
        app.receive(owned(&["x", "b", "y"]));
        assert_eq!((titles(&app), app.shown.len()), (vec!["a", "b", "x", "y"], 2));
        assert!(!app.installs());
        app.grid.selected = 2;
        assert!(app.installs() && app.buttons()[0] == Button::Play);
        let filters: Vec<_> =
            app.filters().into_iter().map(|(filter, count)| (filter.name().to_owned(), count)).collect();
        assert_eq!(filters, [("All".into(), 4), ("Installed".into(), 2), ("Not installed".into(), 2)]);
    }

    #[test]
    fn the_selection_stays_on_its_game() {
        let mut app = app(&["a", "b"]);
        app.receive(owned(&["x", "y"]));
        app.grid.selected = 3;
        app.receive(owned(&["w", "x", "y"]));
        assert_eq!((selected(&app), app.grid.selected), ("y", 4));
        app.receive(library(&["a", "b", "y"]));
        assert_eq!((selected(&app), app.installs(), app.games.len()), ("y", false, 5));
        // The answer to an earlier question.
        app.stores.asked = 2;
        app.receive(owned(&[]));
        assert_eq!(app.games.len(), 5);
    }

    #[test]
    fn moving_goes_through_rows_and_out_at_the_edges() {
        let mut app = app(&NINE[..8]);
        go(&mut app, &[Action::Right, Action::Right, Action::Right]);
        assert_eq!(selected(&app), "c");
        go(&mut app, &[Action::Down, Action::Down]);
        assert_eq!(selected(&app), "h");
        go(&mut app, &[Action::Down]);
        assert_eq!(app.grid.part, Part::Hint);
        go(&mut app, &[Action::Up, Action::Up, Action::Up, Action::Up]);
        assert_eq!((selected(&app), app.grid.part), ("b", Part::Filters));
        go(&mut app, &[Action::Right, Action::Down, Action::Left, Action::Left]);
        assert!(app.menu && selected(&app) == "a");
        go(&mut app, &[Action::Right, Action::Accept]);
        assert!(app.page_open && app.tab == Tab::Search);
        go(&mut app, &[Action::Back]);
        assert!(!app.page_open && app.tab == Tab::Search);
        go(&mut app, &[Action::Back]);
        assert!(app.tab == Tab::Library);
    }

    #[test]
    fn filters_leave_out_what_is_empty() {
        let mut app = app(&NINE);
        app.config.shelves.insert("c".into(), Shelf::Playing);
        app.games[4].platform = "GameCube".into();
        let names: Vec<_> = app.filters().into_iter().map(|(filter, _)| filter.name().to_owned()).collect();
        assert_eq!(names, ["All", "Playing", "PC", "GameCube"]);
        go(&mut app, &[Action::PageStep(1)]);
        assert_eq!(titles(&app), ["c"]);
        go(&mut app, &[Action::PageStep(1), Action::PageStep(1), Action::PageStep(1)]);
        assert_eq!(titles(&app), ["e"]);
        // An empty shelf stays until it is left.
        app.config.shelves.clear();
        app.set_filter(Filter::Shelf(Shelf::Playing));
        assert!(app.grid.shown.is_empty() && app.filters().len() == 4);
        go(&mut app, &[Action::Accept]);
        assert_eq!((app.grid.shown.len(), app.filters().len()), (9, 3));
    }

    #[test]
    fn searching_finds_the_start_of_words() {
        let mut app = app(&["Hollow Knight", "Tom Clancy's Siege", "R.E.P.O.", "Super Hot", "Echo"]);
        go(&mut app, &[Action::Search]);
        assert!(app.searching() && app.grid.shown.len() == 5);
        app.spell("ho");
        assert_eq!(titles(&app), ["Hollow Knight", "Super Hot"]);
        app.unspell();
        app.unspell();
        app.spell("repo");
        assert_eq!(titles(&app), ["R.E.P.O."]);
        (0..4).for_each(|_| app.unspell());
        app.spell("clancys  si");
        assert_eq!(app.grid.search.as_deref(), Some("clancys si"));
        assert_eq!(titles(&app), ["Tom Clancy's Siege"]);
        go(&mut app, &[Action::Down, Action::Back]);
        assert_eq!((app.grid.shown.len(), selected(&app), app.searching()), (5, "Tom Clancy's Siege", false));
    }

    #[test]
    fn letters_are_typed_with_a_controller() {
        let mut app = app(&NINE);
        go(&mut app, &[Action::Search, Action::Right, Action::Accept]);
        assert_eq!((titles(&app), app.grid.part), (vec!["b"], Part::Keys));
        go(&mut app, &[Action::Accept]);
        assert!(app.grid.shown.is_empty());
        go(&mut app, &[Action::Down]);
        assert_eq!(app.grid.part, Part::Keys);
        go(&mut app, &[Action::Shelf, Action::Key(KEYS - 1)]);
        assert_eq!((app.grid.search.as_deref(), app.grid.shown.len()), (Some(""), 9));
        // Enter on a keyboard goes to what was found.
        app.gamepad = false;
        go(&mut app, &[Action::Accept]);
        assert_eq!(app.grid.part, Part::Games);
    }
}
