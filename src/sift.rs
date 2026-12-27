//! The panel that filters and sorts all games. Every change shows at once in the grid next to it.
//! Drawn by `views::games::panel`.
use crate::{
    grid::{Filter, Part},
    sound::Cue,
    state::{Action, App},
};
use onlauncher_core::{
    Rule, Sort,
    library::{arrange::Choice, suggest::size},
};

/// Hours to choose from, then any.
const HOURS: [u32; 9] = [2, 5, 10, 15, 20, 30, 40, 60, 100];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Genre,
    Length,
    Controller,
    Together,
    Unplayed,
    Drive,
    Console,
    Hidden,
    Sort,
    /// How many games fit, and the buttons.
    End,
}

impl Line {
    pub fn title(self) -> &'static str {
        match self {
            Line::Genre => "Genre",
            Line::Length => "Length up to",
            Line::Controller => "With controller",
            Line::Together => "Play together",
            Line::Unplayed => "Never played",
            Line::Drive => "Drive",
            Line::Console => "Console",
            Line::Hidden => "Hidden games",
            Line::Sort => "Sort by",
            Line::End => "",
        }
    }
}

/// What a line shows at its end.
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Words(String),
    /// From 0 to 1, and in words.
    Slider(f32, String),
    Switch(bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    /// Keeps what was changed about a collection.
    Keep,
    Save,
    Clear,
}

impl Button {
    pub fn words(self) -> &'static str {
        match self {
            Button::Keep => "Keep",
            Button::Save => "Save as a collection",
            Button::Clear => "Clear",
        }
    }
}

/// The choices of one line, in the place of the others.
#[derive(Clone, PartialEq, Debug)]
pub struct List {
    pub line: Line,
    pub at: usize,
}

#[derive(Default)]
pub struct Sift {
    pub lines: Vec<Line>,
    pub at: usize,
    /// The button in focus on the last line.
    pub end: usize,
    pub list: Option<List>,
    /// What could be asked for, and how many games that would show.
    choices: Vec<(Choice, usize)>,
    /// Games that may fit, but whose length is not known.
    pub unknown: usize,
    /// The collection whose rule is being changed.
    pub changes: Option<u32>,
}

impl Sift {
    pub fn line(&self) -> Line {
        self.lines.get(self.at).copied().unwrap_or(Line::End)
    }
}

/// Something in the panel was clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Line(usize),
    Choice(usize),
    Button(usize),
    /// In the place of the games when none fits.
    Clear,
}

/// How many filters are on.
pub fn count(rule: &Rule) -> usize {
    let lists = [
        rule.genres.is_empty(),
        rule.consoles.is_empty(),
        rule.drives.is_empty(),
        rule.sources.is_empty(),
        rule.shelves.is_empty(),
    ];
    let switches = [rule.controller, rule.coop || rule.couch, rule.unplayed, rule.almost_finished, rule.favourites];
    lists.iter().filter(|empty| !**empty).count()
        + switches.iter().filter(|on| **on).count()
        + rule.hours.is_some() as usize
        + rule.installed.is_some() as usize
        + rule.rated.is_some() as usize
        + rule.years.is_some() as usize
}

/// What the choices of a line have in common.
fn is_of(line: Line, choice: &Choice) -> bool {
    matches!(
        (line, choice),
        (Line::Genre, Choice::Genre(_)) | (Line::Drive, Choice::Drive(_)) | (Line::Console, Choice::Console(_))
    )
}

fn clear_line(rule: &mut Rule, line: Line) {
    match line {
        Line::Genre => rule.genres.clear(),
        Line::Length => rule.hours = None,
        Line::Controller => rule.controller = false,
        Line::Together => (rule.coop, rule.couch) = (false, false),
        Line::Unplayed => rule.unplayed = false,
        Line::Drive => rule.drives.clear(),
        Line::Console => rule.consoles.clear(),
        Line::Hidden | Line::Sort | Line::End => {}
    }
}

impl App {
    pub fn open_sift(&mut self) {
        if self.grid.in_tiles() {
            self.set_filter(Filter::All);
        }
        let choices = self.all().choices(&Rule::default());
        let has = |line| choices.iter().any(|(choice, _)| is_of(line, choice));
        let rule = &self.grid.rule;
        let mut lines = vec![];
        let mut add = |line, useful: bool| lines.extend(useful.then_some(line));
        add(Line::Genre, has(Line::Genre) || !rule.genres.is_empty());
        add(Line::Length, rule.hours.is_some() || self.stock.facts.values().any(|facts| facts.hours.is_some()));
        add(Line::Controller, rule.controller || choices.iter().any(|(choice, _)| *choice == Choice::Controller));
        let together = |(choice, _): &(Choice, usize)| matches!(choice, Choice::Coop | Choice::Couch);
        add(Line::Together, rule.coop || rule.couch || choices.iter().any(together));
        add(Line::Unplayed, rule.unplayed || choices.iter().any(|(choice, _)| *choice == Choice::Unplayed));
        add(Line::Drive, has(Line::Drive) || !rule.drives.is_empty());
        add(Line::Console, has(Line::Console) || !rule.consoles.is_empty());
        add(Line::Hidden, self.grid.hidden || !self.config.library.hidden.is_empty());
        add(Line::Sort, true);
        add(Line::End, true);
        self.grid.sift = Some(Sift { lines, ..Sift::default() });
        self.grid.part = Part::Panel;
        self.sort_grid();
    }

    /// The filters stay on.
    pub fn close_sift(&mut self) {
        if self.grid.sift.take().is_some() {
            if self.grid.part == Part::Panel {
                self.grid.part = if self.grid.shown.is_empty() { Part::Sifter } else { Part::Games };
            }
            self.sort_grid();
        }
    }

    /// Runs whenever the grid is filled.
    pub fn look_at_choices(&mut self) {
        if self.grid.sift.is_none() {
            return;
        }
        let rule = self.whole_rule();
        let shown = self.all();
        let (choices, unknown) = (shown.choices(&rule), shown.without_length(&rule));
        let hidden = self.grid.hidden;
        if let Some(sift) = &mut self.grid.sift {
            (sift.choices, sift.unknown) = (choices, if hidden { 0 } else { unknown });
        }
    }

    pub fn sift_buttons(&self) -> Vec<Button> {
        let changes = self.grid.sift.as_ref().is_some_and(|sift| sift.changes.is_some());
        match count(&self.grid.rule) {
            _ if changes => vec![Button::Keep, Button::Clear],
            0 => vec![Button::Clear],
            _ => vec![Button::Save, Button::Clear],
        }
    }

    pub fn sift_value(&self, line: Line) -> Value {
        let rule = &self.grid.rule;
        let words = |list: &[String]| match list {
            [] => "Any".to_owned(),
            [one] => one.clone(),
            [first, others @ ..] => format!("{first} + {}", others.len()),
        };
        match line {
            Line::Genre => Value::Words(words(&rule.genres)),
            Line::Drive => Value::Words(words(&rule.drives)),
            Line::Console => Value::Words(words(&rule.consoles)),
            Line::Length => {
                let at = rule
                    .hours
                    .map_or(HOURS.len(), |hours| HOURS.iter().position(|step| *step >= hours).unwrap_or(HOURS.len()));
                let words = rule.hours.map_or("any".into(), |hours| format!("{hours} h"));
                Value::Slider(at as f32 / HOURS.len() as f32, words)
            }
            Line::Controller => Value::Switch(rule.controller),
            Line::Unplayed => Value::Switch(rule.unplayed),
            Line::Hidden => Value::Switch(self.grid.hidden),
            Line::Together => Value::Words(match (rule.couch, rule.coop) {
                (true, _) => "Same screen".into(),
                (_, true) => "With friends".into(),
                _ => "Any".into(),
            }),
            Line::Sort => {
                let library = &self.config.library;
                let turned = if library.reversed { ", reversed" } else { "" };
                Value::Words(format!("{}{turned}", library.sort.label()))
            }
            Line::End => Value::Words(match self.grid.shown.len() {
                0 => "No game fits".into(),
                1 => "1 game".into(),
                count => format!("{count} games"),
            }),
        }
    }

    /// The choices of the line that is open: words, more words, and whether it is chosen.
    pub fn sift_list(&self) -> Vec<(String, String, bool)> {
        let Some(sift) = &self.grid.sift else { return vec![] };
        let Some(list) = &sift.list else { return vec![] };
        let library = &self.config.library;
        if list.line == Line::Sort {
            let sorts = Sort::ALL.into_iter().map(|sort| {
                let chosen = sort == library.sort;
                (
                    sort.label().to_owned(),
                    if chosen && library.reversed { "Reversed".into() } else { String::new() },
                    chosen,
                )
            });
            return sorts.collect();
        }
        let rule = &self.grid.rule;
        let any = [(
            "Any".to_owned(),
            String::new(),
            !sift.choices.iter().any(|(choice, _)| is_of(list.line, choice) && rule.has(choice)),
        )];
        let choices = sift.choices.iter().filter(|(choice, _)| is_of(list.line, choice)).map(|(choice, count)| {
            let free =
                self.stock.drives.iter().find(|drive| matches!(choice, Choice::Drive(name) if *name == drive.name));
            let more = match free {
                Some(drive) => format!("{} of games, {} free", size(drive.games), size(drive.free)),
                None if *count == 1 => "1 game".into(),
                None => format!("{count} games"),
            };
            let label = choice.label(library);
            let own = matches!(choice, Choice::Collection(_) | Choice::Drive(_));
            (if own { crate::words::name(label) } else { label.to_owned() }, more, rule.has(choice))
        });
        any.into_iter().chain(choices).collect()
    }

    pub fn clear_sift(&mut self) {
        (self.grid.rule, self.grid.hidden) = (Rule::default(), false);
        if let Some(sift) = &mut self.grid.sift {
            sift.end = 0;
        }
        self.cue = Some(Cue::Toggle);
        self.sort_grid();
    }

    pub fn click_sift(&mut self, spot: Spot) {
        if spot == Spot::Clear {
            return self.clear_sift();
        }
        let Some(sift) = &mut self.grid.sift else { return self.open_sift() };
        self.grid.part = Part::Panel;
        match spot {
            Spot::Line(at) if sift.list.is_none() => {
                sift.at = at.min(sift.lines.len() - 1);
                if sift.line() != Line::End {
                    self.press_filter();
                }
            }
            Spot::Choice(at) => {
                if let Some(list) = &mut sift.list {
                    list.at = at;
                    self.take_choice();
                }
            }
            Spot::Button(at) => {
                (sift.at, sift.end) = (sift.lines.len() - 1, at);
                self.press_end();
            }
            Spot::Line(_) | Spot::Clear => {}
        }
    }

    pub fn act_sift(&mut self, action: Action) {
        let choices = self.sift_list().len();
        let buttons = self.sift_buttons().len();
        let Some(sift) = &mut self.grid.sift else { return };
        let line = sift.line();
        if let Some(list) = &mut sift.list {
            match action {
                Action::Up => list.at = list.at.saturating_sub(1),
                Action::Down => list.at = (list.at + 1).min(choices.saturating_sub(1)),
                Action::PageStep(step) => {
                    list.at = list.at.saturating_add_signed(step as isize * 5).min(choices.saturating_sub(1))
                }
                Action::Accept => self.take_choice(),
                Action::Back | Action::Left => sift.list = None,
                Action::Shelf => self.clear_row(line),
                Action::Trailer => self.clear_sift(),
                _ => {}
            }
            return;
        }
        match action {
            Action::Back => self.close_sift(),
            Action::Up if sift.at == 0 => self.grid.part = Part::Sifter,
            Action::Up => sift.at -= 1,
            Action::Down => sift.at = (sift.at + 1).min(sift.lines.len() - 1),
            Action::Left if line == Line::End && sift.end == 0 => self.menu = true,
            Action::Left if line == Line::End => sift.end -= 1,
            Action::Right if line == Line::End => sift.end = (sift.end + 1).min(buttons - 1),
            Action::Left => self.change(-1),
            Action::Right => self.change(1),
            Action::Accept if line == Line::End => self.press_end(),
            Action::Accept => self.press_filter(),
            Action::Shelf => self.clear_row(line),
            Action::Trailer => self.clear_sift(),
            _ => {}
        }
    }

    fn clear_row(&mut self, line: Line) {
        match line {
            Line::Hidden => self.grid.hidden = false,
            Line::Sort => (self.config.library.sort, self.config.library.reversed) = (Sort::default(), false),
            line => clear_line(&mut self.grid.rule, line),
        }
        self.changed();
    }

    fn changed(&mut self) {
        self.cue = Some(Cue::Toggle);
        self.save();
        self.sort_grid();
    }

    /// Opens the choices of the line in focus, or flips it.
    fn press_filter(&mut self) {
        let Some(line) = self.grid.sift.as_ref().map(Sift::line) else { return };
        if !matches!(line, Line::Genre | Line::Drive | Line::Console | Line::Sort) {
            let on = self.sift_value(line) == Value::Switch(true);
            return self.change(if on { -1 } else { 1 });
        }
        if let Some(sift) = &mut self.grid.sift {
            sift.list = Some(List { line, at: 0 });
        }
        let at = self.sift_list().iter().position(|(.., chosen)| *chosen).unwrap_or(0);
        if let Some(list) = self.grid.sift.as_mut().and_then(|sift| sift.list.as_mut()) {
            list.at = at;
        }
        self.cue = Some(Cue::Open);
    }

    /// Takes the choice in focus. Of most lines several can be on.
    fn take_choice(&mut self) {
        let Some(sift) = &mut self.grid.sift else { return };
        let Some(List { line, at }) = sift.list.clone() else { return };
        if line == Line::Sort {
            let (library, sort) = (&mut self.config.library, Sort::ALL[at.min(Sort::ALL.len() - 1)]);
            // Once more turns it around.
            library.reversed = sort == library.sort && !library.reversed;
            library.sort = sort;
        } else if at == 0 {
            clear_line(&mut self.grid.rule, line);
        } else if let Some((choice, _)) = sift.choices.iter().filter(|(choice, _)| is_of(line, choice)).nth(at - 1) {
            self.grid.rule.toggle(choice);
        }
        let label = self.sift_list().get(at).map(|(words, ..)| words.clone());
        self.changed();
        // The others may have moved, but the focus stays on this one.
        let place = self.sift_list().iter().position(|(words, ..)| Some(words) == label.as_ref()).unwrap_or(0);
        if let Some(list) = self.grid.sift.as_mut().and_then(|sift| sift.list.as_mut()) {
            list.at = place;
        }
    }

    /// Left and right.
    fn change(&mut self, step: isize) {
        let Some(sift) = &self.grid.sift else { return };
        let line = sift.line();
        let names: Vec<Choice> =
            sift.choices.iter().map(|(choice, _)| choice).filter(|choice| is_of(line, choice)).cloned().collect();
        let rule = &mut self.grid.rule;
        let before = (rule.clone(), self.grid.hidden, self.config.library.sort);
        let on = step > 0;
        match line {
            Line::Length => {
                let at = rule
                    .hours
                    .map_or(HOURS.len(), |hours| HOURS.iter().position(|step| *step >= hours).unwrap_or(HOURS.len()));
                rule.hours = HOURS.get(at.saturating_add_signed(step)).copied();
            }
            Line::Controller => rule.controller = on,
            Line::Unplayed => rule.unplayed = on,
            Line::Hidden => self.grid.hidden = on,
            Line::Together => {
                let at = if rule.couch { 2 } else { rule.coop as usize };
                let at = (at as isize + step).rem_euclid(3);
                (rule.coop, rule.couch) = (at == 1, at == 2);
            }
            Line::Genre | Line::Drive | Line::Console => {
                let at = names.iter().position(|choice| rule.has(choice)).map_or(0, |at| at + 1);
                let next = (at as isize + step).rem_euclid(names.len() as isize + 1) as usize;
                clear_line(rule, line);
                if let Some(choice) = next.checked_sub(1).and_then(|at| names.get(at)) {
                    rule.toggle(choice);
                }
            }
            Line::Sort => {
                let library = &mut self.config.library;
                let at = Sort::ALL.iter().position(|sort| *sort == library.sort).unwrap_or(0) as isize;
                library.sort = Sort::ALL[(at + step).rem_euclid(Sort::ALL.len() as isize) as usize];
                library.reversed = false;
            }
            Line::End => {}
        }
        if before != (self.grid.rule.clone(), self.grid.hidden, self.config.library.sort) {
            self.changed();
        }
    }

    fn press_end(&mut self) {
        let buttons = self.sift_buttons();
        let Some(sift) = &self.grid.sift else { return };
        let (button, changes) = (buttons[sift.end.min(buttons.len() - 1)], sift.changes);
        let rule = self.grid.rule.clone();
        match (button, changes) {
            (Button::Clear, _) => self.clear_sift(),
            (Button::Keep, Some(id)) => {
                self.config.library.change_rule(id, rule);
                self.grid.rule = Rule::default();
                self.save();
                self.show_tile(id);
            }
            (Button::Keep | Button::Save, _) => {
                let library = &mut self.config.library;
                let name = library.spare_name(&name_for(&rule));
                let Some(id) = library.collect(&name, Some(rule)) else { return };
                self.grid.rule = Rule::default();
                self.save();
                self.show_tile(id);
                self.name_collection(id);
            }
        }
    }

    /// Changes what a collection is filled with, in the same panel.
    pub fn change_collection(&mut self, id: u32) {
        let rule = self.config.library.collection(id).and_then(|collection| collection.rule.clone());
        self.set_filter(Filter::All);
        self.grid.rule = rule.unwrap_or_default();
        self.open_sift();
        if let Some(sift) = &mut self.grid.sift {
            sift.changes = Some(id);
        }
    }
}

/// What a collection with this rule is called until the user has a better idea.
fn name_for(rule: &Rule) -> String {
    let mut words: Vec<String> = vec![];
    words.extend(rule.unplayed.then(|| "Never played".into()));
    words.extend(rule.genres.iter().chain(&rule.consoles).take(2).cloned());
    words.extend(rule.couch.then(|| "Same screen".into()));
    words.extend((rule.coop && !rule.couch).then(|| "With friends".into()));
    words.extend(rule.hours.map(|hours| format!("Up to {hours} h")));
    words.extend(rule.controller.then(|| "With controller".into()));
    words.truncate(2);
    if words.is_empty() { "My collection".into() } else { words.join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Tab,
        worker::{Msg, Worker},
    };
    use onlauncher_core::{Config, library::facts::Facts};

    fn app() -> App {
        let mut app = App { config: Config::default(), ..App::default() };
        let game = crate::state::tests::game;
        app.receive(Msg::Library((0..8).map(|n| game(&n.to_string(), n % 2 * 90, 10 + n as u64)).collect()));
        for n in 0..8 {
            let genres = vec![if n < 3 { "RPG" } else { "Action" }.to_owned()];
            let hours = (n != 7).then_some(n as f32 * 10.0 + 1.0);
            app.stock
                .facts
                .insert(n.to_string(), Facts { genres, hours, size: Some(n * 1_000_000_000), ..Facts::default() });
        }
        app.open_tab(Tab::Search, &Worker::default());
        app.open_grid();
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        actions.iter().for_each(|&action| app.act(action, &Worker::default()));
    }

    #[test]
    fn filters_show_at_once_and_stay() {
        let mut app = app();
        go(&mut app, &[Action::View]);
        let lines = app.grid.sift.as_ref().map(|sift| sift.lines.clone()).unwrap_or_default();
        assert_eq!(lines, [Line::Genre, Line::Length, Line::Sort, Line::End]);
        // The most common genre comes first.
        go(&mut app, &[Action::Right]);
        assert_eq!((app.sift_value(Line::Genre), app.grid.shown.len()), (Value::Words("Action".into()), 5));
        go(&mut app, &[Action::Down, Action::Left, Action::Left, Action::Left, Action::Left]);
        assert_eq!((app.grid.rule.hours, app.grid.shown.len(), app.grid.count()), (Some(30), 0, 2));
        assert_eq!(app.grid.sift.as_ref().map(|sift| sift.unknown), Some(1));
        go(&mut app, &[Action::Shelf, Action::View]);
        assert!(app.grid.sift.is_none() && app.grid.shown.len() == 5 && app.grid.part == Part::Games);
        go(&mut app, &[Action::Back, Action::AllGames]);
        assert_eq!((app.grid.shown.len(), app.grid.count()), (5, 1));
    }

    #[test]
    fn choices_open_in_the_panel() {
        let mut app = app();
        go(&mut app, &[Action::View, Action::Accept]);
        let words = app.sift_list();
        assert_eq!(words[0], ("Any".into(), String::new(), true));
        assert_eq!(words[1], ("Action".into(), "5 games".into(), false));
        go(&mut app, &[Action::Down, Action::Down, Action::Accept]);
        assert_eq!((app.grid.shown.len(), app.sift_value(Line::Genre)), (3, Value::Words("RPG".into())));
        go(&mut app, &[Action::Back, Action::Down, Action::Down, Action::Accept]);
        let size = Sort::ALL.iter().position(|sort| *sort == Sort::Size).unwrap();
        go(&mut app, &[Action::Sift(Spot::Choice(size))]);
        assert_eq!(app.games[app.grid.shown[0]].id, "2");
        go(&mut app, &[Action::Accept]);
        assert_eq!(
            (app.games[app.grid.shown[0]].id.as_str(), app.sift_value(Line::Sort)),
            ("0", Value::Words("Size, reversed".into()))
        );
    }

    #[test]
    fn a_filter_becomes_a_collection_and_can_be_changed() {
        let mut app = app();
        go(&mut app, &[Action::View, Action::Right, Action::Down, Action::Down, Action::Down, Action::Accept]);
        assert!(app.writing.is_some(), "it asks for a name");
        go(&mut app, &[Action::Back]);
        assert!(app.grid.in_tiles() && app.grid.count() == 0);
        let tile = &app.grid.tiles[app.grid.tile];
        assert_eq!((tile.name.as_str(), tile.count, tile.fan.len()), ("Action", 5, 3));
        let id = tile.id;
        app.change_collection(id);
        go(&mut app, &[Action::Right, Action::Down, Action::Down, Action::Down, Action::Accept]);
        assert_eq!((app.grid.tiles[app.grid.tile].count, app.config.library.collections.len()), (3, 3));
    }
}
