//! A short list over everything else: the shelves and collections of a game, and what can be done with a collection.
//! Drawn by `views::choices`.
use crate::words::name;
use crate::{
    grid::{Filter, Into, Part},
    parts::Icon,
    sound::Cue,
    state::{Action, App, Tab},
    stock::now,
    worker::Worker,
    writing::Blank,
};
use onlauncher_core::{
    Collection, Game, Shelf, Sort,
    library::{
        care::{self, Broken},
        own_art,
    },
};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    Nothing,
    Off,
    On,
    /// Holds for some of the games.
    Some,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Job {
    Shelf(Shelf),
    Collection(u32),
    NewCollection,
    /// Starts choosing games.
    Several,
    Hide(bool),
    /// Another list, about the game itself.
    More,
    Rename,
    /// Plays this copy from now on.
    Start(String),
    SplitUp,
    ShowFolder,
    Remove,
    OwnPicture(own_art::Slot),
    /// Pictures to choose from for a game.
    Pictures(String, own_art::Slot),
    Picture(own_art::Slot, PathBuf),
    Letters,
    /// Goes to a place in the grid.
    Letter(usize),
    // For `crate::upkeep`.
    Coverless,
    FindBroken,
    Broken(Broken),
    Forget(PathBuf),
    BackUp,
    Backups,
    Restore(PathBuf, bool),
    WriteList,
    Tables,
    Ratings(PathBuf, Option<bool>),
    Nothing,
    // For collections.
    ChooseGames(Option<u32>),
    FillsItself,
    RenameCollection(u32),
    ChangeRule(u32),
    MoveCollection(u32, isize),
    Delete(u32),
    /// Starts it although its saves could not be copied.
    PlayAnyway(Box<Game>),
    // About the PC.
    Updates,
    /// Goes to the page of a game.
    Page(String),
    /// Asks a program to close, once the user is sure.
    Close(String, bool),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub words: String,
    pub icon: Icon,
    pub mark: Mark,
    /// The first of its kind, so there is a line above it.
    pub apart: bool,
    pub job: Job,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Choices {
    pub title: String,
    pub entries: Vec<Entry>,
    pub at: usize,
    /// The games it is about, by id.
    pub games: Vec<String>,
}

/// A collection that was deleted, and the seconds in which it can come back.
pub struct Removed {
    pub collection: (usize, Collection),
    pub left: f32,
}

const UNDO: f32 = 5.0;

pub fn entry(words: impl std::convert::Into<String>, icon: Icon, job: Job) -> Entry {
    Entry { words: words.into(), icon, mark: Mark::Nothing, apart: false, job }
}

/// The first of a group.
pub fn apart(entry: Entry) -> Entry {
    Entry { apart: true, ..entry }
}

fn mark(count: usize, all: usize) -> Mark {
    match count {
        0 => Mark::Off,
        count if count == all => Mark::On,
        _ => Mark::Some,
    }
}

impl App {
    pub fn open_choices(&mut self, title: String, entries: Vec<Entry>, games: Vec<String>) {
        let at = entries.iter().position(|entry| entry.mark == Mark::On).unwrap_or(0);
        self.choices = Some(Choices { title, entries, at, games });
        self.cue = Some(Cue::Open);
    }

    /// The copy of the saves that the user wants before each start could not be made.
    pub fn ask_to_play(&mut self, game: Game, reason: String) {
        let entries = vec![
            entry("Play anyway", Icon::Play, Job::PlayAnyway(Box::new(game))),
            entry("Don't play", Icon::Close, Job::Nothing),
        ];
        self.open_choices("Your saves could not be copied".into(), entries, vec![]);
        self.fail(reason);
    }

    /// The shelves and collections for the game in focus, or for all that are chosen.
    pub fn offer_lists(&mut self) {
        let marked = self.grid.marks.as_ref().filter(|_| self.tab == Tab::Search && !self.page_open);
        let several = marked.is_some();
        let games: Vec<String> = match marked {
            Some(marks) if marks.into.is_some() => return,
            Some(marks) => marks.games.iter().cloned().collect(),
            None => self.game().map(|game| game.id.clone()).into_iter().collect(),
        };
        let title = match (self.game(), games.len()) {
            (_, 0) => return self.say("Choose a game first"),
            (Some(game), 1) if !several => name(&game.title),
            (_, 1) => "1 game".into(),
            (_, count) => format!("{count} games"),
        };
        let (config, all) = (&self.config, games.len());
        let shelf = |shelf: Shelf| {
            games.iter().filter(|id| config.shelves.get(*id).copied().unwrap_or_default() == shelf).count()
        };
        let mut entries: Vec<Entry> = [
            (Shelf::None, "No shelf"),
            (Shelf::Backlog, "Backlog"),
            (Shelf::Playing, "Playing"),
            (Shelf::Finished, "Finished"),
        ]
        .into_iter()
        .map(|(place, words)| Entry { mark: mark(shelf(place), all), ..entry(words, Icon::Shelf, Job::Shelf(place)) })
        .collect();
        let own = config.library.collections.iter().filter(|collection| collection.rule.is_none());
        let first = entries.len();
        entries.extend(own.map(|collection| {
            let inside = games.iter().filter(|id| collection.games.contains(id)).count();
            Entry {
                mark: mark(inside, all),
                ..entry(name(&collection.name), Icon::Folder, Job::Collection(collection.id))
            }
        }));
        entries.push(entry("New collection", Icon::Add, Job::NewCollection));
        entries[first].apart = true;
        let hidden = games.iter().filter(|id| config.library.hidden.contains(*id)).count() == all;
        let hide = entry(
            if hidden { "Show it again" } else { "Hide" },
            if hidden { Icon::Check } else { Icon::Close },
            Job::Hide(!hidden),
        );
        entries.push(apart(hide));
        if !several {
            if self.tab == Tab::Search && !self.page_open {
                entries.push(entry("Choose several", Icon::Check, Job::Several));
            }
            if self.tab == Tab::Search
                && !self.page_open
                && self.config.library.sort == Sort::Name
                && self.grid.shown.len() > 20
            {
                entries.push(entry("Go to a letter", Icon::Next, Job::Letters));
            }
            entries.push(entry("More about this game", Icon::Settings, Job::More));
        }
        self.open_choices(title, entries, games);
    }

    /// What the user can change about the game itself.
    fn offer_more(&mut self, id: &str) {
        let Some(at) = self.games.iter().position(|game| game.id == id) else { return };
        let (game, installed) = (&self.games[at], at < self.installed);
        let copies = self.stock.entries.copies(id);
        let started = self.stock.entries.to_start(game, &self.config);
        let mut entries: Vec<Entry> = copies
            .iter()
            .map(|copy| {
                let mark = if copy.id == started.id { Mark::On } else { Mark::Off };
                Entry {
                    mark,
                    ..entry(format!("Play from {}", copy.source.label()), Icon::Play, Job::Start(copy.id.clone()))
                }
            })
            .collect();
        if !copies.is_empty() {
            entries.push(entry("Show them as separate games", Icon::View, Job::SplitUp));
        }
        let first = entries.len();
        entries.push(entry("Rename", Icon::Settings, Job::Rename));
        if installed && care::folder(started).is_some() {
            entries.push(entry("Open its folder", Icon::Folder, Job::ShowFolder));
        }
        let own = self.config.library.art.get(id).cloned().unwrap_or_default();
        for (slot, set) in
            [(own_art::Slot::Cover, own.cover), (own_art::Slot::Hero, own.hero), (own_art::Slot::Logo, own.logo)]
        {
            let label = slot.label().to_lowercase();
            entries.push(entry(format!("Choose a {label}"), Icon::View, Job::Pictures(id.to_owned(), slot)));
            if set.is_some() {
                let words = format!("Take back your own {}", label);
                entries.push(entry(words, Icon::Again, Job::OwnPicture(slot)));
            }
        }
        if installed && !matches!(care::removal(started), care::Removal::ByHand(_)) {
            entries.push(apart(entry(format!("Uninstall with {}", started.source.label()), Icon::Out, Job::Remove)));
        }
        if let Some(entry) = entries.get_mut(first).filter(|_| first > 0) {
            entry.apart = true;
        }
        let title = name(&game.title);
        self.open_choices(title, entries, vec![id.to_owned()]);
    }

    pub fn offer_collection(&mut self) {
        let entries = vec![
            entry("Choose the games", Icon::Check, Job::ChooseGames(None)),
            entry("Let it fill itself", Icon::Sift, Job::FillsItself),
        ];
        self.open_choices("New collection".into(), entries, vec![]);
    }

    pub fn offer_changes(&mut self, tile: usize) {
        let Some(tile) = self.grid.tiles.get(tile) else { return };
        let (id, name) = (tile.id, name(&tile.name));
        let Some(collection) = self.config.library.collection(id) else { return };
        let mut entries = vec![match collection.rule {
            Some(_) => entry("Change what it is filled with", Icon::Sift, Job::ChangeRule(id)),
            None => entry("Choose the games", Icon::Check, Job::ChooseGames(Some(id))),
        }];
        entries.push(entry("Rename", Icon::Settings, Job::RenameCollection(id)));
        let (at, last) = (self.grid.tile, self.grid.tiles.len() - 1);
        if at > 0 {
            entries.push(entry("Move forward", Icon::Previous, Job::MoveCollection(id, -1)));
        }
        if at < last {
            entries.push(entry("Move back", Icon::Next, Job::MoveCollection(id, 1)));
        }
        entries.push(apart(entry("Delete the collection", Icon::Close, Job::Delete(id))));
        self.open_choices(name, entries, vec![]);
    }

    pub fn act_choices(&mut self, action: Action, worker: &Worker) {
        let Some(choices) = &mut self.choices else { return };
        let last = choices.entries.len().saturating_sub(1);
        let before = choices.at;
        match action {
            Action::Up => choices.at = choices.at.saturating_sub(1),
            Action::Down => choices.at = (choices.at + 1).min(last),
            Action::PageStep(step) => choices.at = if step < 0 { 0 } else { last },
            Action::Back | Action::PutOn | Action::Left => {
                self.choices = None;
                self.cue = Some(Cue::Back);
                return;
            }
            Action::Accept => return self.press_entry(worker),
            Action::Choose(at) => {
                choices.at = at.min(last);
                return self.press_entry(worker);
            }
            _ => return,
        }
        self.cue = Some(if choices.at == before { Cue::Edge } else { Cue::Move });
    }

    fn press_entry(&mut self, worker: &Worker) {
        let Some(choices) = self.choices.take() else { return };
        let Some(chosen) = choices.entries.get(choices.at).cloned() else { return };
        let games = || choices.games.iter().map(String::as_str);
        self.cue = Some(Cue::Shelf);
        let library = &mut self.config.library;
        match chosen.job {
            Job::Shelf(shelf) => {
                self.config.put_all_on(games(), shelf, now());
                self.save();
                self.done_with(&choices, |app| app.offer_lists());
            }
            Job::Collection(id) => {
                library.sort_in(id, games(), chosen.mark != Mark::On);
                self.save();
                self.done_with(&choices, |app| app.offer_lists());
            }
            Job::NewCollection => {
                let name = library.spare_name("My collection");
                if let Some(id) = library.collect(&name, None) {
                    library.sort_in(id, games(), true);
                    self.save();
                    self.sort_grid();
                    self.say(format!("Added to {}", crate::words::name(&name)));
                    self.name_collection(id);
                }
            }
            Job::Hide(hidden) => {
                library.hide(games(), hidden);
                self.save();
                self.page_open = false;
                let home = self.home_game().map(|game| game.id.clone());
                self.list(home);
                self.grid.marks = None;
                self.sort_grid();
                if hidden {
                    self.say("Hidden. Find it again with Filter in All games");
                }
            }
            Job::Several => self.choose_games(None),
            Job::More => {
                if let Some(id) = choices.games.first() {
                    self.offer_more(id);
                }
            }
            Job::Rename => {
                if let Some(id) = choices.games.first() {
                    self.rename_game(id.clone());
                }
            }
            Job::Start(copy) => {
                if let Some(id) = choices.games.first() {
                    library.starts.insert(id.clone(), copy);
                    self.save();
                    self.refill();
                }
            }
            Job::SplitUp => {
                if let Some(id) = choices.games.first() {
                    let copies = self.stock.entries.copies(id).to_vec();
                    self.config.split_up(id, &copies);
                    self.save();
                    self.refill();
                }
            }
            Job::OwnPicture(slot) => {
                if let Some(id) = choices.games.first() {
                    self.use_picture(id, slot, None);
                }
            }
            job @ (Job::ShowFolder | Job::Remove) => {
                if self.asks_code() {
                    return;
                }
                let Some(game) = self.games.iter().find(|game| choices.games.contains(&game.id)) else { return };
                let game = self.stock.entries.to_start(game, &self.config);
                let done = if job == Job::Remove { care::remove(game) } else { care::show_folder(game) };
                let store = game.source.label();
                match done {
                    Ok(()) if job == Job::Remove => self.say(format!("{store} opens. Remove it there")),
                    Ok(()) => {}
                    Err(error) => self.fail(error),
                }
            }
            Job::Pictures(id, slot) => self.offer_pictures(&id, slot),
            Job::Picture(slot, path) => {
                if let Some(id) = choices.games.first() {
                    self.use_picture(id, slot, Some(&path));
                }
            }
            Job::Letters => self.offer_letters(),
            Job::Letter(place) => {
                self.grid.selected = place.min(self.grid.shown.len().saturating_sub(1));
                self.grid.part = Part::Games;
            }
            Job::Coverless => self.offer_coverless(),
            Job::FindBroken => self.find_broken(),
            Job::Broken(broken) => self.offer_broken_one(broken),
            Job::Forget(path) => self.forget_entry(&path),
            Job::BackUp => self.back_up(),
            Job::Backups => self.offer_backups(),
            Job::Restore(path, sure) => self.restore(path, sure),
            Job::WriteList => self.write_list(),
            Job::Tables => self.offer_tables(),
            Job::Ratings(path, replace) => self.take_ratings(path, replace),
            Job::Nothing => {}
            Job::PlayAnyway(game) => self.begin(*game, true, worker),
            Job::Updates => self.offer_updates(),
            Job::Page(id) => {
                if let Some(at) = self.games.iter().position(|game| game.id == id) {
                    self.open_tab(Tab::Library, worker);
                    self.bring(at);
                    self.open_page();
                }
            }
            Job::Close(program, sure) => self.close_program(program, sure, worker),
            Job::ChooseGames(id) => self.choose_games(Some(id.map_or(Into::New, Into::Known))),
            Job::FillsItself => {
                self.set_filter(Filter::All);
                self.open_sift();
            }
            Job::RenameCollection(id) => self.name_collection(id),
            Job::ChangeRule(id) => self.change_collection(id),
            Job::MoveCollection(id, step) => {
                // Past the next one that is shown, not past one that is hidden.
                let tiles = &self.grid.tiles;
                let next =
                    tiles.iter().position(|tile| tile.id == id).and_then(|at| tiles.get(at.checked_add_signed(step)?));
                let place = |id: u32| library.collections.iter().position(|collection| collection.id == id);
                let Some((from, to)) = place(id).zip(next.and_then(|tile| place(tile.id))) else { return };
                library.move_collection(id, to as isize - from as isize);
                self.save();
                self.show_tile(id);
            }
            Job::Delete(id) => {
                let Some(collection) = library.drop_collection(id) else { return };
                self.removed = Some(Removed { collection, left: UNDO });
                self.save();
                self.fill_grid(None);
            }
        }
        self.touch();
    }

    /// Shows the same list again with what changed, so that a game can go to several places at once.
    fn done_with(&mut self, choices: &Choices, again: impl FnOnce(&mut Self)) {
        // An open page keeps its game. In a grid it may leave the shelf that is shown.
        self.sort_grid();
        let about = self.game().is_some_and(|game| choices.games == [game.id.clone()]) || self.grid.marks.is_some();
        if !about {
            return;
        }
        again(self);
        if let Some(open) = &mut self.choices {
            open.at = choices.at.min(open.entries.len().saturating_sub(1));
        }
        self.cue = Some(Cue::Shelf);
    }

    /// Brings back the collection that was deleted last.
    pub fn take_back(&mut self) -> bool {
        let Some(removed) = self.removed.take() else { return false };
        let id = removed.collection.1.id;
        self.config.library.put_back(removed.collection);
        self.save();
        self.quiet();
        self.show_tile(id);
        true
    }

    // ---- Names ----

    /// Leaving keeps the name it has.
    pub fn name_collection(&mut self, id: u32) {
        let Some(text) = self.config.library.collection(id).map(|collection| collection.name.clone()) else { return };
        let blank = Blank { text, longest: 40, ..Blank::new("Name of the collection") };
        self.write_text(blank, move |app, name| {
            let same = app.config.library.collection(id).is_none_or(|collection| collection.name == name);
            if same || name.is_empty() {
                return;
            }
            if !app.config.library.rename_collection(id, &name) {
                return app.say("Another collection has that name");
            }
            app.save();
            app.sort_grid();
        });
    }

    /// An empty name brings the one from the store back.
    fn rename_game(&mut self, id: String) {
        let Some(text) = self.games.iter().find(|game| game.id == id).map(|game| game.title.clone()) else { return };
        let blank = Blank { text: text.clone(), longest: 80, ..Blank::new("Name of the game") };
        self.write_text(blank, move |app, name| {
            if name != text {
                app.config.library.rename(&id, &name);
                app.save();
                app.refill();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::tests::game,
        worker::{Msg, Worker},
    };
    use onlauncher_core::pad::Place;
    use onlauncher_core::{Config, Game, Source};

    fn app() -> App {
        let mut app = App { config: Config::default(), ..App::default() };
        app.receive(Msg::Library((0..9).map(|n| game(&n.to_string(), 0, n)).collect()));
        app.act(Action::AllGames, &Worker::default());
        app.grid.columns = 3;
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        actions.iter().for_each(|&action| app.act(action, &Worker::default()));
    }

    fn press(app: &mut App, job: impl Fn(&Job) -> bool) {
        let at = app.choices.as_ref().and_then(|choices| choices.entries.iter().position(|entry| job(&entry.job)));
        go(app, &[Action::Choose(at.expect("it is not in the list"))]);
    }

    #[test]
    fn the_kid_lock_keeps_games_from_being_removed() {
        let mut app = app();
        app.config.comfort.locked = true;
        app.config.comfort.lock = vec![Place::Left; crate::lock::CODE];
        let game = app.game().map(|game| game.id.clone()).unwrap();
        for job in [Job::Remove, Job::ShowFolder] {
            app.open_choices("Cake".into(), vec![entry("Go", Icon::Out, job)], vec![game.clone()]);
            go(&mut app, &[Action::Accept]);
            assert_eq!(app.sheet.take().map(|sheet| sheet.page), Some(crate::sheet::Page::Unlock));
        }
    }

    #[test]
    fn a_game_goes_to_a_shelf_and_into_a_collection() {
        let mut app = app();
        let id = app.game().map(|game| game.id.clone()).unwrap();
        go(&mut app, &[Action::PutOn]);
        press(&mut app, |job| *job == Job::Shelf(Shelf::Playing));
        assert_eq!(app.config.shelves.get(&id), Some(&Shelf::Playing));
        // The list stays for more, and a new collection asks for its name.
        press(&mut app, |job| *job == Job::NewCollection);
        app.typed(" too");
        go(&mut app, &[Action::Play]);
        assert_eq!(app.config.library.collections[2].name, "My collection too");
        assert_eq!(app.config.library.collections[2].games, std::slice::from_ref(&id));
        go(&mut app, &[Action::PutOn]);
        let marks = |app: &App| {
            app.choices.as_ref().map(|choices| choices.entries.iter().filter(|entry| entry.mark == Mark::On).count())
        };
        assert_eq!(marks(&app), Some(2));
        press(&mut app, |job| matches!(job, Job::Collection(_)));
        assert!(app.config.library.collections[2].games.is_empty() && marks(&app) == Some(1));
        go(&mut app, &[Action::Back]);
        assert!(app.choices.is_none() && app.tab == Tab::Search);
    }

    #[test]
    fn many_games_move_at_once() {
        let mut app = app();
        go(&mut app, &[Action::PutOn]);
        press(&mut app, |job| *job == Job::Several);
        go(&mut app, &[Action::Right, Action::Accept, Action::Right, Action::Accept, Action::Accept, Action::Shelf]);
        press(&mut app, |job| *job == Job::Shelf(Shelf::Backlog));
        assert_eq!(app.config.shelves.len(), 2);
        go(&mut app, &[Action::Back, Action::Back]);
        assert!(app.grid.marks.is_none() && app.tab == Tab::Search && !app.page_open);
    }

    #[test]
    fn collections_are_made_deleted_and_brought_back() {
        let mut app = app();
        app.set_filter(Filter::Collections);
        assert!(app.grid.tiles.is_empty(), "the ones from the start have no games yet");
        go(&mut app, &[Action::Trailer]);
        press(&mut app, |job| *job == Job::ChooseGames(None));
        go(&mut app, &[Action::Accept, Action::Right, Action::Accept, Action::Play, Action::Back]);
        assert_eq!((app.grid.tile, app.grid.tiles[0].count), (0, 2));
        go(&mut app, &[Action::Accept]);
        assert_eq!((app.grid.shown.len(), app.grid.open), (2, Some(app.config.library.collections[2].id)));
        go(&mut app, &[Action::Back, Action::Shelf]);
        assert_eq!(app.grid.tile, 0);
        press(&mut app, |job| matches!(job, Job::Delete(_)));
        assert_eq!(app.config.library.collections.len(), 2);
        go(&mut app, &[Action::Shelf]);
        assert_eq!((app.config.library.collections.len(), app.grid.tiles[0].count), (3, 2));
    }

    #[test]
    fn hidden_games_are_gone_until_they_are_asked_for() {
        let mut app = app();
        let id = app.game().map(|game| game.id.clone()).unwrap();
        go(&mut app, &[Action::PutOn]);
        press(&mut app, |job| *job == Job::Hide(true));
        assert_eq!(app.grid.shown.len(), 8);
        assert!(app.shown.iter().all(|&at| app.games[at].id != id));
        app.grid.hidden = true;
        app.sort_grid();
        assert_eq!(app.game().map(|game| game.id.clone()), Some(id));
        go(&mut app, &[Action::PutOn]);
        press(&mut app, |job| *job == Job::Hide(false));
        assert!(app.config.library.hidden.is_empty());
    }

    #[test]
    fn two_stores_are_one_entry_until_it_is_split() {
        let mut app = App { config: Config::default(), ..App::default() };
        let copy = |id: &str, source| Game { title: "Hades".into(), source, ..game(id, 0, 0) };
        app.receive(Msg::Library(vec![
            copy("steam:1", Source::Steam),
            copy("epic:1", Source::Epic),
            game("other", 0, 5),
        ]));
        assert_eq!(app.games.len(), 2);
        let at = app.games.iter().position(|game| game.title == "Hades").unwrap();
        app.bring(at);
        let id = app.games[at].id.clone();
        go(&mut app, &[Action::PutOn]);
        press(&mut app, |job| *job == Job::More);
        press(&mut app, |job| *job == Job::Start("epic:1".into()));
        assert_eq!(app.stock.entries.to_start(&app.games[at], &app.config).id, "epic:1");
        app.offer_more(&id);
        press(&mut app, |job| *job == Job::SplitUp);
        assert_eq!(app.games.len(), 3);
    }

    #[test]
    fn a_name_of_your_own_goes_when_it_is_empty() {
        let mut app = app();
        let id = app.game().map(|game| game.id.clone()).unwrap();
        let title = |app: &App| app.games.iter().find(|game| game.id == id).map(|game| game.title.clone()).unwrap();
        let first = title(&app);
        app.rename_game(id.clone());
        app.typed("!");
        go(&mut app, &[Action::Play]);
        assert_eq!(title(&app), format!("{first}!"));
        app.rename_game(id.clone());
        app.typed("?");
        go(&mut app, &[Action::Back]);
        assert_eq!(title(&app), format!("{first}!"));
        app.rename_game(id.clone());
        (0..20).for_each(|_| go(&mut app, &[Action::Shelf]));
        go(&mut app, &[Action::Play]);
        assert_eq!(title(&app), first);
    }
}
