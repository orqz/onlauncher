//! Which games to show and in which order. Quick enough for thousands of games, but still meant to run
//! only when something changed.
use super::facts::{AllFacts, Controller, Facts};
use crate::model::*;
use std::cmp::Ordering;
use std::collections::HashSet;

/// Everything there is to know about the library when choosing from it.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub games: &'a [Game],
    /// So many of `games` are installed. The others follow them.
    pub installed: usize,
    pub config: &'a Config,
    pub facts: &'a AllFacts,
}

/// One value a [`Rule`] can ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Shelf(Shelf),
    Collection(u32),
    Genre(String),
    Console(String),
    Source(Source),
    Drive(String),
    Controller,
    Coop,
    Couch,
    Favourites,
    Unplayed,
    AlmostFinished,
    Installed(bool),
}

impl Choice {
    /// Choices of one kind stand together.
    pub fn kind(&self) -> u8 {
        match self {
            Choice::Shelf(_) => 0,
            Choice::Collection(_) => 1,
            Choice::Favourites | Choice::Unplayed | Choice::AlmostFinished => 2,
            Choice::Installed(_) => 3,
            Choice::Genre(_) => 4,
            Choice::Controller | Choice::Coop | Choice::Couch => 5,
            Choice::Console(_) => 7,
            Choice::Source(_) => 8,
            Choice::Drive(_) => 9,
        }
    }

    pub fn label<'a>(&'a self, library: &'a Library) -> &'a str {
        match self {
            Choice::Shelf(Shelf::None) => "On no shelf",
            Choice::Shelf(Shelf::Backlog) => "Backlog",
            Choice::Shelf(Shelf::Playing) => "Playing",
            Choice::Shelf(Shelf::Finished) => "Finished",
            Choice::Collection(id) => library.collection(*id).map_or("", |collection| &collection.name),
            Choice::Genre(name) | Choice::Console(name) | Choice::Drive(name) => name,
            Choice::Source(source) => source.label(),
            Choice::Controller => "Controller",
            Choice::Coop => "Co-op",
            Choice::Couch => "Same screen",
            Choice::Favourites => "Favourites",
            Choice::Unplayed => "Never played",
            Choice::AlmostFinished => "Almost finished",
            Choice::Installed(true) => "Installed",
            Choice::Installed(false) => "Not installed",
        }
    }
}

fn flip<T: PartialEq + Clone>(list: &mut Vec<T>, value: &T) {
    match list.iter().position(|known| known == value) {
        Some(at) => drop(list.remove(at)),
        None => list.push(value.clone()),
    }
}

impl Rule {
    pub fn has(&self, choice: &Choice) -> bool {
        match choice {
            Choice::Shelf(shelf) => self.shelves.contains(shelf),
            Choice::Collection(id) => self.collections.contains(id),
            Choice::Genre(name) => self.genres.contains(name),
            Choice::Console(name) => self.consoles.contains(name),
            Choice::Source(source) => self.sources.contains(source),
            Choice::Drive(name) => self.drives.contains(name),
            Choice::Controller => self.controller,
            Choice::Coop => self.coop,
            Choice::Couch => self.couch,
            Choice::Favourites => self.favourites,
            Choice::Unplayed => self.unplayed,
            Choice::AlmostFinished => self.almost_finished,
            Choice::Installed(installed) => self.installed == Some(*installed),
        }
    }

    /// Asks for it, or stops asking for it.
    pub fn toggle(&mut self, choice: &Choice) {
        match choice {
            Choice::Shelf(shelf) => flip(&mut self.shelves, shelf),
            Choice::Collection(id) => flip(&mut self.collections, id),
            Choice::Genre(name) => flip(&mut self.genres, name),
            Choice::Console(name) => flip(&mut self.consoles, name),
            Choice::Source(source) => flip(&mut self.sources, source),
            Choice::Drive(name) => flip(&mut self.drives, name),
            Choice::Controller => self.controller ^= true,
            Choice::Coop => self.coop ^= true,
            Choice::Couch => self.couch ^= true,
            Choice::Favourites => self.favourites ^= true,
            Choice::Unplayed => self.unplayed ^= true,
            Choice::AlmostFinished => self.almost_finished ^= true,
            Choice::Installed(installed) => {
                self.installed = if self.has(choice) { None } else { Some(*installed) };
            }
        }
    }

    /// The same rule, asking for nothing of this kind.
    fn without(&self, choice: &Choice) -> Self {
        let mut rule = self.clone();
        match choice {
            Choice::Shelf(_) => rule.shelves.clear(),
            Choice::Collection(_) => rule.collections.clear(),
            Choice::Genre(_) => rule.genres.clear(),
            Choice::Console(_) => rule.consoles.clear(),
            Choice::Source(_) => rule.sources.clear(),
            Choice::Drive(_) => rule.drives.clear(),
            // These add up instead of standing in for each other.
            Choice::Controller | Choice::Coop | Choice::Couch => {}
            Choice::Favourites | Choice::Unplayed | Choice::AlmostFinished => {}
            Choice::Installed(_) => rule.installed = None,
        }
        rule
    }
}

/// A [`Rule`] made ready to be asked about many games.
struct Test<'a> {
    rule: &'a Rule,
    /// Games and rules of the collections asked for.
    collections: Vec<(HashSet<&'a str>, Option<&'a Rule>)>,
}

impl<'a> Shown<'a> {
    fn test(&self, rule: &'a Rule) -> Test<'a> {
        let collections = rule.collections.iter().filter_map(|id| self.config.library.collection(*id));
        let collections =
            collections.map(|list| (list.games.iter().map(String::as_str).collect(), list.rule.as_ref())).collect();
        Test { rule, collections }
    }

    fn known(&self, at: usize) -> Option<&'a Facts> {
        self.facts.get(&self.games[at].id)
    }

    fn passes(&self, at: usize, test: &Test) -> bool {
        let id = self.games[at].id.as_str();
        let inside = |(games, rule): &(HashSet<&str>, Option<&Rule>)| {
            // Collections asked for by a smart collection are left out here, so two can not go round in circles.
            games.contains(id) || rule.is_some_and(|rule| !rule.is_empty() && self.fits(at, rule))
        };
        // Collections that are gone hold nothing.
        (test.rule.collections.is_empty() || test.collections.iter().any(inside)) && self.fits(at, test.rule)
    }

    /// Whether everything but the collections fits.
    fn fits(&self, at: usize, rule: &Rule) -> bool {
        let (game, config) = (&self.games[at], self.config);
        let facts = self.known(at);
        let any = |list: &[String], value: Option<&str>| {
            list.is_empty() || value.is_some_and(|value| list.iter().any(|wanted| wanted == value))
        };
        let shelf = config.shelves.get(&game.id).copied().unwrap_or_default();
        (rule.shelves.is_empty() || rule.shelves.contains(&shelf))
            && (rule.sources.is_empty() || rule.sources.contains(&game.source))
            && any(&rule.consoles, Some(&game.platform))
            && any(&rule.drives, facts.and_then(|facts| facts.drive.as_deref()))
            && (rule.genres.is_empty()
                || facts.is_some_and(|facts| facts.genres.iter().any(|genre| rule.genres.contains(genre))))
            && rule
                .hours
                .is_none_or(|most| facts.and_then(|facts| facts.hours).is_some_and(|hours| hours <= most as f32))
            && (!rule.controller
                || game.source == Source::Emulated
                || facts.is_some_and(|facts| facts.controller == Some(Controller::Full)))
            && (!rule.coop || facts.is_some_and(|facts| facts.coop))
            && (!rule.couch || facts.is_some_and(|facts| facts.couch))
            && (!rule.favourites || config.favourites.contains(&game.id))
            && (!rule.unplayed || never_played(game))
            && (!rule.almost_finished || self.left(game).is_some())
            && rule.installed.is_none_or(|installed| installed == (at < self.installed))
            && rule.rated.is_none_or(|least| config.rating(&game.id).is_some_and(|rating| rating >= least))
            && rule.years.is_none_or(|(first, last)| {
                facts.and_then(Facts::year).is_some_and(|year| (first..=last).contains(&year))
            })
    }

    /// Hidden games only show up in the list of hidden games.
    fn visible(&self) -> impl Iterator<Item = usize> {
        let hidden = &self.config.library.hidden;
        (0..self.games.len()).filter(move |&at| !hidden.contains(&self.games[at].id))
    }

    pub fn hidden(&self) -> Vec<usize> {
        (0..self.games.len()).filter(|&at| self.config.library.hidden.contains(&self.games[at].id)).collect()
    }

    /// The games that fit, as places in `games` and in that order.
    pub fn matching(&self, rule: &'a Rule) -> Vec<usize> {
        let test = self.test(rule);
        self.visible().filter(|&at| self.passes(at, &test)).collect()
    }

    /// How many games would fit if their length was known.
    pub fn without_length(&self, rule: &Rule) -> usize {
        let unknown = |at: &usize| self.known(*at).and_then(|facts| facts.hours).is_none();
        let rest = Rule { hours: None, almost_finished: false, ..rule.clone() };
        if rule.hours.is_none() && !rule.almost_finished {
            return 0;
        }
        Shown { ..*self }.matching(&rest).iter().filter(|at| unknown(at)).count()
    }

    /// Hours to the end of the story for a game that is well into it, by how long it takes others.
    pub fn left(&self, game: &Game) -> Option<f32> {
        let whole = self.facts.get(&game.id)?.hours.filter(|hours| *hours > 0.0)?;
        let played = game.playtime? as f32 / 60.0;
        let finished = self.config.shelves.get(&game.id) == Some(&Shelf::Finished);
        // Far beyond the end, the time has gone into something else than the story.
        ((0.6..1.3).contains(&(played / whole)) && !finished).then(|| (whole - played).max(0.0))
    }

    /// What can be asked for on top of `rule`, and how many games that would show. Leaves out what would show
    /// none or change nothing, but never what is asked for already.
    pub fn choices(&self, rule: &Rule) -> Vec<(Choice, usize)> {
        let library = &self.config.library;
        let all: Vec<usize> = self.visible().collect();
        let texts = |of: &dyn Fn(usize) -> Vec<String>| {
            let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
            all.iter().flat_map(|&at| of(at)).for_each(|name| *counts.entry(name).or_default() += 1);
            let mut names: Vec<_> = counts.into_iter().collect();
            names.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            names.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        };
        let facts = |at: usize| self.known(at);
        let mut wanted = vec![];
        wanted.extend([Shelf::Playing, Shelf::Backlog, Shelf::Finished, Shelf::None].map(Choice::Shelf));
        wanted.extend(library.collections.iter().map(|collection| Choice::Collection(collection.id)));
        wanted.extend([
            Choice::Favourites,
            Choice::Unplayed,
            Choice::AlmostFinished,
            Choice::Installed(true),
            Choice::Installed(false),
        ]);
        let genres = texts(&|at| facts(at).map(|facts| facts.genres.clone()).unwrap_or_default());
        wanted.extend(genres.into_iter().map(Choice::Genre));
        wanted.extend([Choice::Controller, Choice::Coop, Choice::Couch]);
        wanted.extend(texts(&|at| vec![self.games[at].platform.clone()]).into_iter().map(Choice::Console));
        let mut sources: Vec<Source> = vec![];
        for &at in &all {
            if !sources.contains(&self.games[at].source) {
                sources.push(self.games[at].source);
            }
        }
        wanted.extend(sources.into_iter().map(Choice::Source));
        wanted.extend(
            texts(&|at| facts(at).and_then(|facts| facts.drive.clone()).into_iter().collect())
                .into_iter()
                .map(Choice::Drive),
        );

        let mut found = Vec::with_capacity(wanted.len());
        let mut base: Option<(u8, usize, Vec<usize>)> = None;
        for choice in wanted {
            // Within a kind the others do not count, as any of them will do.
            if base.as_ref().is_none_or(|(kind, ..)| *kind != choice.kind()) {
                let rest = rule.without(&choice);
                let test = Shown { ..*self }.test(&rest);
                let left: Vec<usize> = all.iter().copied().filter(|&at| self.passes(at, &test)).collect();
                base = Some((choice.kind(), left.len(), left));
            }
            let Some((_, total, left)) = &base else {
                continue;
            };
            let mut only = Rule::default();
            only.toggle(&choice);
            let test = Shown { ..*self }.test(&only);
            let count = left.iter().filter(|&&at| self.passes(at, &test)).count();
            if rule.has(&choice) || count > 0 && count < *total {
                found.push((choice, count));
            }
        }
        found
    }

    /// Puts games in order. Those without a date, size and so on come last, whichever way round it is.
    /// [`Sort::Picks`] leaves the order as it is.
    pub fn sort(&self, order: &mut Vec<usize>, sort: Sort, reversed: bool) {
        let number = |at: usize| -> Option<f64> {
            let game = &self.games[at];
            let facts = self.known(at);
            match sort {
                Sort::Picks | Sort::Name => None,
                Sort::LastPlayed => game.last_played.map(|time| time as f64),
                Sort::MostPlayed => game.playtime.filter(|minutes| *minutes > 0).map(f64::from),
                Sort::Rating => self.config.rating(&game.id).map(|rating| f64::from(rating.halves())),
                Sort::Size => facts?.size.map(|size| size as f64),
                // The shortest is what someone who sorts by length looks for.
                Sort::Length => facts?.hours.map(|hours| -f64::from(hours)),
                Sort::Release => facts?.released.map(|time| time as f64),
                Sort::Added => self.config.library.added.get(&game.id).map(|time| *time as f64),
            }
        };
        if sort == Sort::Picks {
            if reversed {
                order.reverse();
            }
            return;
        }
        let mut keys: Vec<_> = order.iter().map(|&at| (number(at), name_key(&self.games[at].title), at)).collect();
        let turn = |order: Ordering| if reversed { order.reverse() } else { order };
        keys.sort_by(|(a, a_name, _), (b, b_name, _)| {
            let names = a_name.cmp(b_name);
            match (a, b) {
                (Some(a), Some(b)) => turn(b.total_cmp(a)).then(names),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) if sort == Sort::Name => turn(names),
                (None, None) => names,
            }
        });
        *order = keys.into_iter().map(|(.., at)| at).collect();
    }

    /// The first letter of each stretch of games sorted by name, and where it starts. `#` stands for numbers.
    pub fn letters(&self, order: &[usize]) -> Vec<(char, usize)> {
        let mut letters: Vec<(char, usize)> = vec![];
        for (place, &at) in order.iter().enumerate() {
            let first = name_key(&self.games[at].title).chars().next().filter(|c| c.is_alphabetic());
            let letter = first.map_or('#', |c| c.to_uppercase().next().unwrap_or(c));
            if letters.last().is_none_or(|(last, _)| *last != letter) {
                letters.push((letter, place));
            }
        }
        letters
    }
}

/// As far as anyone counted.
pub fn never_played(game: &Game) -> bool {
    game.playtime.unwrap_or(0) == 0 && game.last_played.is_none()
}

/// Sorts the way people look for a title: without "The", accents or capitals, and 2 before 10.
pub fn name_key(title: &str) -> String {
    let title = super::search::plain(title);
    let title = ["the ", "a ", "an "].iter().find_map(|article| title.strip_prefix(article)).unwrap_or(&title);
    let mut key = String::with_capacity(title.len() + 8);
    let mut number = String::new();
    for c in title.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        push_number(&mut key, &mut number);
        key.push(c);
    }
    push_number(&mut key, &mut number);
    key
}

fn push_number(key: &mut String, number: &mut String) {
    if !number.is_empty() {
        key.push_str(&format!("{number:0>6}"));
        number.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::game;

    fn library() -> (Vec<Game>, Config, AllFacts) {
        let mut games = ["The Quail 10", "Quail 2", "Échó", "1000 Eggs", "Zoo"].map(|title| {
            let mut game = game(title);
            (game.title, game.source) = (title.into(), Source::Steam);
            game
        });
        (games[1].playtime, games[1].last_played) = (Some(90), Some(50));
        (games[2].playtime, games[2].last_played) = (Some(9), Some(70));
        (games[3].platform, games[3].source) = ("Wii".into(), Source::Emulated);
        let facts = |genres: &[&str], hours, size, year: u64| Facts {
            genres: genres.iter().map(|genre| genre.to_string()).collect(),
            hours,
            size,
            released: Some((year - 1970) * 31_557_600),
            ..Facts::default()
        };
        let all = [
            facts(&["RPG", "Indie"], Some(60.0), Some(5), 2020),
            facts(&["RPG"], Some(3.0), None, 2001),
            facts(&["Action"], None, Some(9), 2010),
        ];
        let facts = games.iter().map(|game| game.id.clone()).zip(all).collect();
        (games.into(), Config::default(), facts)
    }

    fn rule(choices: &[Choice]) -> Rule {
        let mut rule = Rule::default();
        choices.iter().for_each(|choice| rule.toggle(choice));
        rule
    }

    #[test]
    fn filters_work_together() {
        let (games, mut config, facts) = library();
        config.shelves.insert("Quail 2".into(), Shelf::Playing);
        config.shelves.insert("Échó".into(), Shelf::Finished);
        config.library.hide(["Zoo"], true);
        let shown = Shown { games: &games, installed: 4, config: &config, facts: &facts };
        let matching = |choices: &[Choice]| shown.matching(&rule(choices)).to_vec();
        let genre = |name: &str| Choice::Genre(name.into());
        assert_eq!(matching(&[]), [0, 1, 2, 3]);
        assert_eq!(matching(&[genre("RPG")]), [0, 1]);
        assert_eq!(matching(&[genre("RPG"), genre("Action")]), [0, 1, 2]);
        let short = Rule { hours: Some(5), genres: vec!["RPG".into()], ..Rule::default() };
        assert_eq!((shown.matching(&short), shown.without_length(&short)), (vec![1], 0));
        assert_eq!(shown.without_length(&Rule { hours: Some(5), ..Rule::default() }), 2);
        assert_eq!(matching(&[Choice::Shelf(Shelf::Playing), Choice::Shelf(Shelf::Finished)]), [1, 2]);
        assert_eq!(matching(&[Choice::Unplayed]), [0, 3]);
        assert_eq!(matching(&[Choice::Controller]), [3]);
        assert!(matching(&[Choice::Installed(false)]).is_empty());
        assert_eq!(shown.hidden(), [4]);
        let years = Rule { years: Some((2005, 2015)), ..Rule::default() };
        assert_eq!(shown.matching(&years), [2]);
        let mut twice = rule(&[genre("RPG"), Choice::Installed(true)]);
        twice.toggle(&genre("RPG"));
        twice.toggle(&Choice::Installed(true));
        assert!(twice.is_empty());
    }

    #[test]
    fn collections_hold_picked_and_fitting_games() {
        let (games, mut config, facts) = library();
        let own = config.library.collect("Own", None).unwrap();
        config.library.sort_in(own, ["Zoo", "gone"], true);
        let circle = config.library.collections.len() as u32 + 1;
        let smart = Rule { genres: vec!["RPG".into()], collections: vec![circle], ..Rule::default() };
        let smart = config.library.collect("Smart", Some(smart)).unwrap();
        config.library.sort_in(smart, ["1000 Eggs"], true);
        let empty = config.library.collect("Empty", Some(Rule::default())).unwrap();
        let shown = Shown { games: &games, installed: 5, config: &config, facts: &facts };
        let of = |ids: &[u32]| shown.matching(&Rule { collections: ids.to_vec(), ..Rule::default() }).to_vec();
        assert_eq!((of(&[own]), of(&[smart]), of(&[own, smart])), (vec![4], vec![0, 1, 3], vec![0, 1, 3, 4]));
        assert!(of(&[empty]).is_empty() && of(&[99]).is_empty());
    }

    #[test]
    fn offers_only_what_makes_a_difference() {
        let (games, config, facts) = library();
        let shown = Shown { games: &games, installed: 5, config: &config, facts: &facts };
        let labels = |rule: &Rule| -> Vec<String> {
            let choices = shown.choices(rule);
            choices.iter().map(|(choice, count)| format!("{} {count}", choice.label(&config.library))).collect()
        };
        let all = labels(&Rule::default());
        assert_eq!(
            all,
            [
                "Never played 3",
                "RPG 2",
                "Action 1",
                "Indie 1",
                "Controller 1",
                "PC 4",
                "Wii 1",
                "Steam 4",
                "Emulated 1",
            ]
        );
        let rpg = labels(&Rule { genres: vec!["RPG".into()], ..Rule::default() });
        assert_eq!(rpg, ["Never played 1", "RPG 2", "Action 1", "Indie 1"]);
        // What is asked for stays, so that it can be taken back.
        let none = labels(&Rule { genres: vec!["RPG".into()], consoles: vec!["Wii".into()], ..Rule::default() });
        assert!(none.contains(&"Wii 0".into()));
    }

    #[test]
    fn sorts_every_way() {
        let (games, mut config, facts) = library();
        config.rate("Zoo", Rating::from_halves(3));
        config.library.added.insert("Échó".into(), 5);
        let shown = Shown { games: &games, installed: 5, config: &config, facts: &facts };
        let sorted = |sort, reversed| {
            let mut order: Vec<usize> = (0..5).collect();
            shown.sort(&mut order, sort, reversed);
            order
        };
        assert_eq!(sorted(Sort::Name, false), [3, 2, 1, 0, 4]);
        assert_eq!(sorted(Sort::Name, true), [4, 0, 1, 2, 3]);
        assert_eq!(sorted(Sort::Picks, false), [0, 1, 2, 3, 4]);
        assert_eq!(sorted(Sort::LastPlayed, false), [2, 1, 3, 0, 4]);
        assert_eq!(sorted(Sort::LastPlayed, true), [1, 2, 3, 0, 4], "unknown ones stay last");
        assert_eq!(sorted(Sort::MostPlayed, false)[0], 1);
        assert_eq!(sorted(Sort::Rating, false)[0], 4);
        assert_eq!(sorted(Sort::Size, false)[..2], [2, 0]);
        assert_eq!(sorted(Sort::Length, false)[..2], [1, 0]);
        assert_eq!(sorted(Sort::Release, false)[..3], [0, 2, 1]);
        assert_eq!(sorted(Sort::Added, false)[0], 2);
        let letters = shown.letters(&sorted(Sort::Name, false));
        assert_eq!(letters, [('#', 0), ('E', 1), ('Q', 2), ('Z', 4)]);
        assert!(shown.letters(&[]).is_empty());
    }

    #[test]
    fn stays_quick_with_thousands_of_games() {
        let games: Vec<Game> = (0..3000).map(|n| game(&format!("Quail {n}"))).collect();
        let (config, facts) = (Config::default(), games.iter().map(|g| (g.id.clone(), Facts::default())).collect());
        let shown = Shown { games: &games, installed: 3000, config: &config, facts: &facts };
        let begun = std::time::Instant::now();
        let rule = Rule::default();
        let mut order = shown.matching(&rule);
        shown.sort(&mut order, Sort::Name, false);
        assert_eq!((order.len(), order[2999]), (3000, 2999));
        shown.choices(&rule);
        assert!(begun.elapsed().as_millis() < 1500, "{:?}", begun.elapsed());
    }
}
