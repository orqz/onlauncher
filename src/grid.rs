//! The All games screen: which games it shows, and what is in focus. Drawn by `views::games`.
use crate::{
    sift::{self, Sift},
    state::{Action, App, PICKS, Tab, picks},
    worker::Worker,
};
use onlauncher_core::{
    Game, Rule, Shelf, Sort, Source,
    library::{arrange::Shown, search::Index},
};
use std::collections::BTreeSet;

/// The most games that stand in one large row instead of a grid.
pub const ROW: usize = PICKS;
/// The letters to choose from while searching, then a space, then taking one back.
pub const KEYS: usize = 28;
const LETTERS: usize = 26;
const LONGEST: usize = 24;
/// Letters of earlier searches that fit in a line.
const PAST: usize = 62;
/// Covers that stand for a collection.
const FAN: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    Filters,
    /// The button behind the filters.
    Search,
    /// The one after that, which opens the panel.
    Sifter,
    /// The panel itself.
    Panel,
    /// The letters, while searching.
    Keys,
    /// What was searched for before, until something is typed.
    Past,
    #[default]
    Games,
    /// The collections, in the place of the games.
    Tiles,
    /// The words below the games that lead to the settings.
    Hint,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Shelf(Shelf),
    Installed,
    Missing,
    Collections,
}

impl Filter {
    pub fn name(self) -> &'static str {
        match self {
            Filter::All | Filter::Shelf(Shelf::None) => "All",
            Filter::Shelf(Shelf::Playing) => "Playing",
            Filter::Shelf(Shelf::Backlog) => "Backlog",
            Filter::Shelf(Shelf::Finished) => "Finished",
            Filter::Installed => "Installed",
            Filter::Missing => "Not installed",
            Filter::Collections => "Collections",
        }
    }

    /// Filters of one kind stand together, with a thin line between the kinds.
    pub fn kind(self) -> u8 {
        match self {
            Filter::All | Filter::Shelf(_) => 0,
            Filter::Installed | Filter::Missing => 1,
            Filter::Collections => 2,
        }
    }
}

/// A collection as it is shown.
#[derive(Clone, PartialEq, Debug)]
pub struct Tile {
    pub id: u32,
    pub name: String,
    pub count: usize,
    /// The games played last, as indices into `App::games`.
    pub fan: Vec<usize>,
}

/// Several games are being chosen.
#[derive(Default)]
pub struct Marks {
    /// Game ids.
    pub games: BTreeSet<String>,
    /// For this collection. None to do something with all of them.
    pub into: Option<Into>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Into {
    /// One that is made when the user is done.
    New,
    Known(u32),
}

#[derive(Default)]
pub struct Grid {
    /// As indices into `App::games`.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub part: Part,
    pub filter: Filter,
    /// The filters that have games, and how many.
    pub filters: Vec<(Filter, usize)>,
    /// What the panel asks for on top of the filter.
    pub rule: Rule,
    /// Only the hidden games.
    pub hidden: bool,
    /// The panel, while it is open.
    pub sift: Option<Sift>,
    /// The collections, while they are shown.
    pub tiles: Vec<Tile>,
    pub tile: usize,
    /// How many of them stand side by side.
    pub across: usize,
    /// The collection that is open.
    pub open: Option<u32>,
    pub marks: Option<Marks>,
    /// What is searched for, while the search is open.
    pub search: Option<String>,
    pub key: usize,
    pub past: usize,
    /// How many games stand side by side. The drawing knows.
    pub columns: usize,
}

/// What an action can change here, to tell which sound it gets.
#[derive(PartialEq)]
pub struct Spot {
    part: Part,
    past: usize,
    selected: usize,
    filter: Filter,
    key: usize,
    letters: usize,
    tile: usize,
    sift: Option<(usize, usize, Option<usize>)>,
}

impl Grid {
    pub fn spot(&self) -> Spot {
        let letters = self.search.as_ref().map_or(0, String::len);
        let sift = self.sift.as_ref().map(|sift| (sift.at, sift.end, sift.list.as_ref().map(|list| list.at)));
        Spot {
            part: self.part,
            past: self.past,
            selected: self.selected,
            filter: self.filter,
            key: self.key,
            letters,
            tile: self.tile,
            sift,
        }
    }

    /// Few enough games to show them large, with the art of the selected one.
    pub fn is_row(&self) -> bool {
        self.search.is_none()
            && self.sift.is_none()
            && self.marks.is_none()
            && !self.in_tiles()
            && self.shown.len() <= ROW
    }

    /// The collections are shown, not games.
    pub fn in_tiles(&self) -> bool {
        self.filter == Filter::Collections && self.open.is_none() && self.search.is_none()
    }

    /// How deep the user is, to tell going in from going out.
    pub fn depth(&self) -> usize {
        self.open.is_some() as usize
            + self.sift.is_some() as usize
            + self.marks.is_some() as usize
            + self.sift.as_ref().is_some_and(|sift| sift.list.is_some()) as usize
    }

    /// How many filters of the panel are on.
    pub fn count(&self) -> usize {
        sift::count(&self.rule) + self.hidden as usize
    }

    fn columns(&self) -> usize {
        self.columns.max(1)
    }
}

impl App {
    fn fits(&self, at: usize, filter: Filter) -> bool {
        match filter {
            Filter::All | Filter::Collections => true,
            Filter::Shelf(shelf) => self.shelf(&self.games[at]) == shelf,
            Filter::Installed => at < self.installed,
            Filter::Missing => at >= self.installed,
        }
    }

    /// The one in use is always among them.
    fn count_filters(&mut self) {
        let mut filters = vec![Filter::All];
        filters.extend([Shelf::Playing, Shelf::Backlog, Shelf::Finished].map(Filter::Shelf));
        if self.installed < self.games.len() {
            filters.extend([Filter::Installed, Filter::Missing]);
        }
        if !filters.contains(&self.grid.filter) && self.grid.filter != Filter::Collections {
            filters.push(self.grid.filter);
        }
        filters.push(Filter::Collections);
        let hidden = &self.config.library.hidden;
        let visible: Vec<usize> = (0..self.games.len()).filter(|&at| !hidden.contains(&self.games[at].id)).collect();
        let counted = filters.into_iter().map(|filter| match filter {
            Filter::Collections => (filter, self.collections().count()),
            _ => (filter, visible.iter().filter(|&&at| self.fits(at, filter)).count()),
        });
        let kept = |(filter, count): &(Filter, usize)| {
            *count > 0 || matches!(filter, Filter::All | Filter::Collections) || *filter == self.grid.filter
        };
        self.grid.filters = counted.filter(kept).collect();
    }

    /// Everything the games in the grid have to fit.
    pub fn whole_rule(&self) -> Rule {
        let mut rule = self.grid.rule.clone();
        match self.grid.filter {
            Filter::Shelf(shelf) => rule.shelves = vec![shelf],
            Filter::Installed => rule.installed = Some(true),
            Filter::Missing => rule.installed = Some(false),
            Filter::All | Filter::Collections => {}
        }
        rule.collections.extend(self.grid.open);
        rule
    }

    /// The games to show, in order.
    fn arrange(&mut self) -> Vec<usize> {
        let shown =
            Shown { games: &self.games, installed: self.installed, config: &self.config, facts: &self.stock.facts };
        let hidden = &self.config.library.hidden;
        let mut order: Vec<usize> =
            picks(&self.games[..self.installed], &self.config).into_iter().map(|(at, _)| at).collect();
        let mut picked = vec![false; self.games.len()];
        order.iter().for_each(|&at| picked[at] = true);
        let mut rest: Vec<usize> = (0..self.installed).filter(|&at| !picked[at]).collect();
        rest.sort_by_cached_key(|&at| self.games[at].title.to_lowercase());
        order.extend(rest);
        order.extend(self.installed..self.games.len());

        if let Some(wanted) = &self.grid.search {
            order.retain(|&at| !hidden.contains(&self.games[at].id));
            if wanted.trim().is_empty() {
                return order;
            }
            return self.stock.index.get_or_insert_with(|| Index::new(&shown)).find(wanted, &order);
        }
        let rule = self.whole_rule();
        let fitting = if self.grid.hidden { shown.hidden() } else { shown.matching(&rule) };
        let mut fits = vec![false; self.games.len()];
        fitting.into_iter().for_each(|at| fits[at] = true);
        order.retain(|&at| fits[at]);
        let library = &self.config.library;
        // A collection opens with the covers that stood for it.
        let sort =
            if library.sort == Sort::Picks && self.grid.open.is_some() { Sort::LastPlayed } else { library.sort };
        shown.sort(&mut order, sort, library.reversed);
        order
    }

    fn spread_tiles(&self) -> Vec<Tile> {
        let shown = self.all();
        let tile = |collection: &onlauncher_core::Collection| {
            let rule = Rule { collections: vec![collection.id], ..Rule::default() };
            let mut games = shown.matching(&rule);
            shown.sort(&mut games, Sort::LastPlayed, false);
            let count = games.len();
            games.truncate(FAN);
            Tile { id: collection.id, name: collection.name.clone(), count, fan: games }
        };
        self.collections().map(tile).collect()
    }

    /// Those to show. The ones everybody starts with stay away until a game fits.
    fn collections(&self) -> impl Iterator<Item = &onlauncher_core::Collection> {
        let shown = self.all();
        self.config.library.collections.iter().filter(move |collection| {
            let empty = || shown.matching(&Rule { collections: vec![collection.id], ..Rule::default() }).is_empty();
            !collection.is_starter() || !empty()
        })
    }

    /// Decides which games are shown. The selection goes to `game` if it is among them.
    pub fn fill_grid(&mut self, game: Option<String>) {
        self.count_filters();
        if self.grid.open.is_some_and(|id| self.config.library.collection(id).is_none()) {
            self.grid.open = None;
        }
        let tiles = self.grid.in_tiles();
        self.grid.tiles = if tiles { self.spread_tiles() } else { vec![] };
        if tiles {
            self.grid.tile = self.grid.tile.min(self.grid.tiles.len());
        }
        self.grid.shown = if tiles { vec![] } else { self.arrange() };
        self.look_at_choices();
        if tiles && self.grid.part == Part::Games {
            self.grid.part = Part::Tiles;
        } else if !tiles && self.grid.part == Part::Tiles {
            self.grid.part = Part::Games;
        }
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

    /// What there is to say about a game when it matters for the order the games are in.
    pub fn sorted_by(&self, game: &Game) -> Option<String> {
        use onlauncher_core::library::suggest::{Reason, size};
        let facts = self.stock.facts.get(&game.id);
        match self.config.library.sort {
            _ if self.tab != Tab::Search => None,
            Sort::Size => facts?.size.map(size),
            Sort::Length => facts?.hours.map(|hours| Reason::Short(hours).text()),
            Sort::Release => facts?.year().map(|year| year.to_string()),
            Sort::MostPlayed => game.playtime.filter(|time| *time >= 60).map(|time| format!("{} h played", time / 60)),
            Sort::LastPlayed => {
                game.last_played.map(|time| Reason::Paused(crate::stock::now().saturating_sub(time) / 86_400).text())
            }
            Sort::Added => {
                let added = self.config.library.added.get(&game.id).filter(|time| **time > 0)?;
                Some(Reason::New(crate::stock::now().saturating_sub(*added) / 86_400).text())
            }
            Sort::Picks | Sort::Name | Sort::Rating => None,
        }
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
        let old = std::mem::take(&mut self.grid);
        // Filters of the panel stay until they are cleared.
        self.grid = Grid { columns: old.columns, across: old.across, rule: old.rule, ..Grid::default() };
        self.fill_grid(game);
    }

    fn open_search(&mut self) {
        self.close_sift();
        self.grid.search = Some(String::new());
        self.grid.part = Part::Keys;
        self.fill_grid(None);
    }

    fn close_search(&mut self) {
        // A game that was found stays selected, also when it is not on the shelf of before.
        if self.grid.part == Part::Games
            && let Some(&at) = self.grid.shown.get(self.grid.selected)
        {
            let found = self.games[at].id.clone();
            self.config.library.searched(self.grid.search.as_deref().unwrap_or_default());
            self.save();
            if !self.all().matching(&self.whole_rule()).contains(&at) {
                (self.grid.filter, self.grid.open, self.grid.hidden) = (Filter::All, None, false);
                self.grid.rule = Rule::default();
            }
            self.grid.search = None;
            return self.fill_grid(Some(found));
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

    /// What was searched for lately, the last one first. As many as fit next to an empty search.
    pub fn past_searches(&self) -> impl Iterator<Item = &str> {
        let empty = self.grid.search.as_ref().is_some_and(String::is_empty);
        let mut room = PAST;
        self.config.library.searches.iter().map(String::as_str).filter(move |_| empty).take_while(move |text| {
            let needed = text.chars().count().min(LONGEST) + 5;
            let fits = needed <= room;
            room = room.saturating_sub(needed);
            fits
        })
    }

    fn search_again(&mut self, at: usize) {
        let Some(text) = self.past_searches().nth(at).map(str::to_lowercase) else { return };
        self.grid.search = Some(text);
        self.fill_grid(None);
        // It may have led to a game that is gone.
        self.grid.part = if self.grid.shown.is_empty() { Part::Keys } else { Part::Games };
    }

    fn press_key(&mut self) {
        match self.grid.key {
            key @ 0..LETTERS => self.spell(&char::from(b'a' + key as u8).to_string()),
            LETTERS => self.spell(" "),
            _ => self.unspell(),
        }
    }

    fn step_filter(&mut self, step: isize) {
        let filters = &self.grid.filters;
        let at = filters.iter().position(|(filter, _)| *filter == self.grid.filter).unwrap_or(0);
        let next = filters[at.saturating_add_signed(step).min(filters.len() - 1)].0;
        // Out of an open collection, back to all of them.
        if self.grid.open.take().is_some() && next == self.grid.filter {
            return self.sort_grid();
        }
        self.set_filter(next);
    }

    pub fn set_filter(&mut self, filter: Filter) {
        if filter != self.grid.filter || self.grid.open.is_some() {
            (self.grid.filter, self.grid.open) = (filter, None);
            if filter == Filter::Collections {
                self.close_sift();
            }
            self.sort_grid();
        }
    }

    pub fn open_tile(&mut self, at: usize) {
        self.grid.tile = at;
        match self.grid.tiles.get(at).map(|tile| tile.id) {
            Some(id) => {
                (self.grid.open, self.grid.part, self.grid.selected) = (Some(id), Part::Games, 0);
                self.fill_grid(None);
            }
            None => self.offer_collection(),
        }
    }

    fn close_tile(&mut self) {
        let left = self.grid.open.take();
        self.grid.part = Part::Tiles;
        self.fill_grid(None);
        self.grid.tile = self.grid.tiles.iter().position(|tile| Some(tile.id) == left).unwrap_or(0);
    }

    fn act_tiles(&mut self, action: Action) {
        let (at, across, last) = (self.grid.tile, self.grid.across.max(1), self.grid.tiles.len());
        match action {
            Action::Left if at.is_multiple_of(across) => self.menu = true,
            Action::Left => self.grid.tile -= 1,
            Action::Right if at % across + 1 < across => self.grid.tile = (at + 1).min(last),
            Action::Up if at < across => self.grid.part = Part::Filters,
            Action::Up => self.grid.tile -= across,
            Action::Down if at / across < last / across => self.grid.tile = (at + across).min(last),
            Action::Accept => self.open_tile(at),
            Action::Shelf if self.take_back() => {}
            Action::Shelf if at < last => self.offer_changes(at),
            Action::Trailer => self.offer_collection(),
            _ => {}
        }
        if self.grid.tile != at {
            self.settle = 0.0;
        }
    }

    // ---- Several at once ----

    /// Starts choosing games. Those that are in the collection already are chosen from the start.
    pub fn choose_games(&mut self, into: Option<Into>) {
        let known = match into {
            Some(Into::Known(id)) => self.config.library.collection(id).map(|collection| collection.games.clone()),
            _ => None,
        };
        let games = match into {
            // It starts with the game that the list was opened on.
            None => self.grid_game().map(|game| game.id.clone()).into_iter().collect(),
            Some(_) => known.into_iter().flatten().collect(),
        };
        self.grid.marks = Some(Marks { games, into });
        if into.is_some() {
            (self.grid.filter, self.grid.open) = (Filter::All, None);
        }
        self.grid.part = Part::Games;
        self.sort_grid();
    }

    fn mark(&mut self) {
        let Some(id) = self.grid_game().map(|game| game.id.clone()) else { return };
        if let Some(marks) = &mut self.grid.marks
            && !marks.games.remove(&id)
        {
            marks.games.insert(id);
        }
        self.cue = Some(crate::sound::Cue::Toggle);
    }

    pub fn finish_marks(&mut self) {
        let Some(marks) = self.grid.marks.take() else { return };
        let Some(into) = marks.into else { return self.sort_grid() };
        let library = &mut self.config.library;
        let id = match into {
            Into::Known(id) => Some(id),
            Into::New => {
                let name = library.spare_name("My collection");
                library.collect(&name, None)
            }
        };
        let Some(id) = id else { return };
        let before = library.collection(id).map(|collection| collection.games.clone()).unwrap_or_default();
        library.sort_in(id, before.iter().map(String::as_str).filter(|game| !marks.games.contains(*game)), false);
        library.sort_in(id, marks.games.iter().map(String::as_str), true);
        self.save();
        self.show_tile(id);
        if into == Into::New {
            self.name_collection(id);
        }
    }

    /// Goes to a collection among the others.
    pub fn show_tile(&mut self, id: u32) {
        (self.grid.filter, self.grid.open, self.grid.part) = (Filter::Collections, None, Part::Tiles);
        self.close_sift();
        self.fill_grid(None);
        self.grid.part = Part::Tiles;
        self.grid.tile = self.grid.tiles.iter().position(|tile| tile.id == id).unwrap_or(0);
        self.cue = Some(crate::sound::Cue::Shelf);
    }

    /// There is a line below the games that leads to the settings.
    pub fn grid_hint(&self) -> Option<&'static str> {
        let empty = self.grid.depth() > 0 || self.grid.search.is_some() || self.grid.shown.is_empty();
        self.steam_hint().filter(|_| !empty)
    }

    pub fn act_grid(&mut self, action: Action, worker: &Worker) {
        let before = self.grid_game().map(|game| game.id.clone());
        let (columns, at) = (self.grid.columns(), self.grid.selected);
        let last = self.grid.shown.len().saturating_sub(1);
        let searching = self.grid.search.is_some();
        match (action, self.grid.part) {
            (Action::View, _) if self.grid.sift.is_some() => self.close_sift(),
            (Action::View, _) if !searching => self.open_sift(),
            (Action::Sift(spot), _) => self.click_sift(spot),
            (Action::Tile(at), _) => {
                self.grid.part = Part::Tiles;
                self.open_tile(at);
            }
            // The panel and what it found are next to each other.
            (Action::TabStep(step), _) if self.grid.sift.is_some() => {
                self.grid.part = if step > 0 && before.is_some() { Part::Games } else { Part::Panel };
            }
            (action, Part::Panel) => self.act_sift(action),

            (Action::Back, _) if searching => self.close_search(),
            (Action::Back, _) if self.grid.sift.is_some() => self.close_sift(),
            (Action::Back, _) if self.grid.marks.is_some() => {
                self.grid.marks = None;
                self.sort_grid();
            }
            (Action::Play, _) if self.grid.marks.is_some() => self.finish_marks(),
            (Action::Back, _) if self.grid.open.is_some() => self.close_tile(),
            (Action::Back, _) => self.tab = Tab::Library,
            (Action::Search, _) if !searching => self.open_search(),
            (Action::Search, _) => self.grid.part = Part::Keys,
            (Action::Filter(index), _) => {
                if let Some(&(filter, _)) = self.grid.filters.get(index) {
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

            (action, Part::Tiles) => self.act_tiles(action),

            (Action::Left, Part::Filters) if self.grid.filter == Filter::All || self.grid.open.is_some() => {
                self.menu = true
            }
            (Action::Left, Part::Filters) => self.step_filter(-1),
            (Action::Right, Part::Filters) => {
                let end = self.grid.filters.last().is_some_and(|(filter, _)| *filter == self.grid.filter);
                if end || self.grid.open.is_some() { self.grid.part = Part::Search } else { self.step_filter(1) }
            }
            (Action::Left, Part::Search) => self.grid.part = Part::Filters,
            (Action::Accept, Part::Search) => self.open_search(),
            (Action::Right, Part::Search) => self.grid.part = Part::Sifter,
            (Action::Left, Part::Sifter) => self.grid.part = Part::Search,
            (Action::Accept, Part::Sifter) => self.open_sift(),
            (Action::Down | Action::Accept, Part::Filters) | (Action::Down, Part::Search | Part::Sifter) => {
                self.grid.part = match () {
                    _ if self.grid.in_tiles() => Part::Tiles,
                    _ if self.grid.sift.is_some() && self.grid.shown.is_empty() => Part::Panel,
                    _ => Part::Games,
                };
            }

            (Action::Past(at), _) => self.search_again(at),
            (Action::Up, Part::Keys) if self.past_searches().next().is_some() => {
                (self.grid.part, self.grid.past) = (Part::Past, 0)
            }
            (Action::Down, Part::Past) => self.grid.part = Part::Keys,
            (Action::Left, Part::Past) if self.grid.past == 0 => self.menu = true,
            (Action::Left, Part::Past) => self.grid.past -= 1,
            (Action::Right, Part::Past) => {
                self.grid.past = (self.grid.past + 1).min(self.past_searches().count().saturating_sub(1))
            }
            (Action::Accept, Part::Past) => self.search_again(self.grid.past),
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

            (Action::Left, Part::Games) if at.is_multiple_of(columns) && self.grid.sift.is_some() => {
                self.grid.part = Part::Panel
            }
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
            (Action::Accept | Action::Pick(_), Part::Games) if before.is_some() && self.grid.marks.is_some() => {
                self.mark()
            }
            (Action::Accept | Action::Pick(_), Part::Games) if before.is_some() => {
                if let Some(wanted) = &self.grid.search {
                    self.config.library.searched(wanted);
                    self.save();
                }
                self.open_page();
            }
            (Action::Accept, Part::Games) if self.games.is_empty() => self.open_tab(Tab::Add, worker),
            (Action::Accept, Part::Games) if self.grid.count() > 0 => self.clear_sift(),
            (Action::Accept, Part::Games) => self.set_filter(Filter::All),
            (Action::Shelf, Part::Games) if self.grid.marks.is_some() => self.offer_lists(),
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
        let filters: Vec<_> = app.grid.filters.iter().map(|(filter, count)| (filter.name(), *count)).collect();
        assert_eq!(filters, [("All", 4), ("Installed", 2), ("Not installed", 2), ("Collections", 1)]);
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
        go(&mut app, &[Action::Down, Action::Left, Action::Left]);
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
        app.sort_grid();
        let names = |app: &App| app.grid.filters.iter().map(|(filter, _)| filter.name()).collect::<Vec<_>>();
        assert_eq!(names(&app), ["All", "Playing", "Collections"]);
        go(&mut app, &[Action::PageStep(1)]);
        assert_eq!(titles(&app), ["c"]);
        // An empty shelf stays until it is left.
        app.config.shelves.clear();
        app.sort_grid();
        assert!(app.grid.shown.is_empty() && names(&app).len() == 3);
        go(&mut app, &[Action::Accept]);
        assert_eq!((app.grid.shown.len(), names(&app).len()), (9, 2));
        go(&mut app, &[Action::PageStep(1)]);
        assert!(app.grid.in_tiles() && app.grid.part == Part::Tiles && app.grid.shown.is_empty());
        go(&mut app, &[Action::PageStep(-1)]);
        assert_eq!((app.grid.part, app.grid.shown.len()), (Part::Games, 9));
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
    fn earlier_searches_are_one_press_away() {
        let mut app = app(&NINE);
        go(&mut app, &[Action::Search, Action::Up]);
        assert_eq!(app.grid.part, Part::Keys, "there are none yet");
        for text in ["b", "bb", "c c"] {
            app.config.library.searched(text);
        }
        go(&mut app, &[Action::Up, Action::Right, Action::Right]);
        assert_eq!((app.grid.part, app.grid.past), (Part::Past, 1));
        assert_eq!(app.past_searches().collect::<Vec<_>>(), ["c c", "bb"]);
        go(&mut app, &[Action::Accept]);
        assert_eq!((app.grid.search.as_deref(), app.past_searches().count()), (Some("bb"), 0));
        app.config.library.searched(&"long ".repeat(12));
        go(&mut app, &[Action::Shelf, Action::Shelf]);
        assert_eq!(app.grid.part, Part::Keys);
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
