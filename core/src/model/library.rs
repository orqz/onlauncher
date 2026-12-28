//! How the user keeps the library: collections, own names and pictures, hidden games, and games
//! that are in more than one store.
use super::{Config, Rating, Shelf, Source};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const LONGEST_NAME: usize = 80;
const SEARCHES: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// In the order they are shown.
    pub collections: Vec<Collection>,
    /// Game ids.
    pub hidden: BTreeSet<String>,
    /// Game id to the user's own name for it.
    pub names: BTreeMap<String, String>,
    /// Game id to the user's own pictures.
    pub art: BTreeMap<String, OwnArt>,
    /// Game id to the Steam id of the game that the user says it is, or 0 for none.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub on_steam: BTreeMap<String, u32>,
    /// Game id to when it first appeared, in Unix seconds.
    pub added: BTreeMap<String, u64>,
    /// Id of a copy to the id of the entry it is shown under. Stays when a store is gone for a while.
    pub merged: BTreeMap<String, String>,
    /// Copies the user wants as entries of their own.
    pub split: BTreeSet<String>,
    /// Id of an entry to the id of the copy that Play starts.
    pub starts: BTreeMap<String, String>,
    /// Newest first.
    pub searches: Vec<String>,
    pub sort: Sort,
    /// In the opposite direction.
    pub reversed: bool,
    pub ask: Ask,
    /// The first collections were made. They can be deleted like any other.
    pub begun: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    pub id: u32,
    pub name: String,
    /// Game ids the user put in, in that order.
    pub games: Vec<String>,
    /// Makes it a smart collection: games that fit are in it automatically.
    pub rule: Option<Rule>,
}

/// The rules of the first collections.
fn starters() -> [Rule; 2] {
    [Rule { almost_finished: true, ..Rule::default() }, Rule { unplayed: true, ..Rule::default() }]
}

impl Collection {
    /// The user did not make this one, so it is only shown with games in it.
    pub fn is_starter(&self) -> bool {
        self.rule.as_ref().is_some_and(|rule| starters().contains(rule))
    }
}

/// The user's own pictures of one game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnArt {
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    /// What the user is likely to want next. The default.
    #[default]
    Picks,
    Name,
    LastPlayed,
    MostPlayed,
    Rating,
    Size,
    Length,
    Release,
    Added,
}

impl Sort {
    pub const ALL: [Sort; 9] = [
        Sort::Picks,
        Sort::Name,
        Sort::LastPlayed,
        Sort::MostPlayed,
        Sort::Rating,
        Sort::Size,
        Sort::Length,
        Sort::Release,
        Sort::Added,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Picks => "For you",
            Sort::Name => "Name",
            Sort::LastPlayed => "Last played",
            Sort::MostPlayed => "Most played",
            Sort::Rating => "Your rating",
            Sort::Size => "Size",
            Sort::Length => "Length",
            Sort::Release => "Release",
            Sort::Added => "Added",
        }
    }
}

/// The answers to "What should I play?".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub time: SpareTime,
    pub company: Company,
    pub mood: Mood,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpareTime {
    HalfHour,
    Hour,
    #[default]
    Evening,
    Weekend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Company {
    #[default]
    Alone,
    Friends,
    Couch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mood {
    New,
    GoOn,
    Old,
    #[default]
    Anything,
}

impl SpareTime {
    pub const ALL: [SpareTime; 4] = [SpareTime::HalfHour, SpareTime::Hour, SpareTime::Evening, SpareTime::Weekend];

    pub fn label(self) -> &'static str {
        match self {
            SpareTime::HalfHour => "half an hour",
            SpareTime::Hour => "an hour",
            SpareTime::Evening => "an evening",
            SpareTime::Weekend => "all weekend",
        }
    }

    pub fn minutes(self) -> u64 {
        match self {
            SpareTime::HalfHour => 30,
            SpareTime::Hour => 60,
            SpareTime::Evening => 4 * 60,
            SpareTime::Weekend => 16 * 60,
        }
    }
}

impl Company {
    pub const ALL: [Company; 3] = [Company::Alone, Company::Friends, Company::Couch];

    pub fn label(self) -> &'static str {
        match self {
            Company::Alone => "alone",
            Company::Friends => "with friends",
            Company::Couch => "on the couch",
        }
    }
}

impl Mood {
    pub const ALL: [Mood; 4] = [Mood::New, Mood::GoOn, Mood::Old, Mood::Anything];

    pub fn label(self) -> &'static str {
        match self {
            Mood::New => "something new",
            Mood::GoOn => "to go on",
            Mood::Old => "an old favourite",
            Mood::Anything => "anything",
        }
    }
}

/// Leaves out names from another version that this one does not know.
fn known<'de, D: Deserializer<'de>>(names: D) -> Result<Vec<Source>, D::Error> {
    let names = Vec::<serde_json::Value>::deserialize(names)?;
    Ok(names.into_iter().filter_map(|name| serde_json::from_value(name).ok()).collect())
}

/// A filter. Within one kind any of the values is enough, and every kind has to fit. The empty rule fits all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub shelves: Vec<Shelf>,
    /// Ids of collections.
    pub collections: Vec<u32>,
    pub genres: Vec<String>,
    pub consoles: Vec<String>,
    #[serde(deserialize_with = "known")]
    pub sources: Vec<Source>,
    /// Names of drives, see [`crate::library::disk`].
    pub drives: Vec<String>,
    /// The story takes at most so many hours.
    pub hours: Option<u32>,
    pub controller: bool,
    /// Can be played together, on one or several PCs.
    pub coop: bool,
    /// Several players in front of one screen.
    pub couch: bool,
    pub favourites: bool,
    pub unplayed: bool,
    /// Close to the end of the story, by the time others need for it.
    pub almost_finished: bool,
    pub installed: Option<bool>,
    /// Rated at least this by the user.
    pub rated: Option<Rating>,
    /// First and last year of release.
    pub years: Option<(u32, u32)>,
}

impl Rule {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// None when nothing readable is left.
fn tidy_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name: String = name.trim().chars().take(LONGEST_NAME).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

impl Library {
    pub fn collection(&self, id: u32) -> Option<&Collection> {
        self.collections.iter().find(|collection| collection.id == id)
    }

    fn collection_mut(&mut self, id: u32) -> Option<&mut Collection> {
        self.collections.iter_mut().find(|collection| collection.id == id)
    }

    /// Makes the first collections. True the first time.
    pub fn begin(&mut self) -> bool {
        if std::mem::replace(&mut self.begun, true) {
            return false;
        }
        for (name, rule) in ["Almost finished", "Never played"].iter().zip(starters()) {
            self.collect(name, Some(rule));
        }
        true
    }

    /// `name`, or the first of "name 2", "name 3" and so on that no collection has.
    pub fn spare_name(&self, name: &str) -> String {
        let numbered = (2..1000).map(|number| format!("{name} {number}"));
        std::iter::once(name.to_owned())
            .chain(numbered)
            .find(|name| self.free_name(name, None).is_some())
            .unwrap_or_default()
    }

    /// Changes what a smart collection is filled with.
    pub fn change_rule(&mut self, id: u32, rule: Rule) {
        if let Some(collection) = self.collection_mut(id) {
            collection.rule = Some(rule);
        }
    }

    /// The id of the new collection. None without a name, or if the name is taken.
    pub fn collect(&mut self, name: &str, rule: Option<Rule>) -> Option<u32> {
        let name = self.free_name(name, None)?;
        let id = self.collections.iter().map(|collection| collection.id).max().unwrap_or(0).checked_add(1)?;
        self.collections.push(Collection { id, name, games: vec![], rule });
        Some(id)
    }

    fn free_name(&self, name: &str, own: Option<u32>) -> Option<String> {
        let name = tidy_name(name)?;
        let taken = |other: &Collection| Some(other.id) != own && other.name.to_lowercase() == name.to_lowercase();
        (!self.collections.iter().any(taken)).then_some(name)
    }

    /// False if the name is empty or taken.
    pub fn rename_collection(&mut self, id: u32, name: &str) -> bool {
        let Some(name) = self.free_name(name, Some(id)) else {
            return false;
        };
        self.collection_mut(id).map(|collection| collection.name = name).is_some()
    }

    /// Deletes only the collection, not its games. The result can be given to [`Library::put_back`].
    pub fn drop_collection(&mut self, id: u32) -> Option<(usize, Collection)> {
        let at = self.collections.iter().position(|collection| collection.id == id)?;
        Some((at, self.collections.remove(at)))
    }

    pub fn put_back(&mut self, (at, collection): (usize, Collection)) {
        if self.collection(collection.id).is_none() {
            self.collections.insert(at.min(self.collections.len()), collection);
        }
    }

    pub fn move_collection(&mut self, id: u32, step: isize) {
        let Some(at) = self.collections.iter().position(|collection| collection.id == id) else {
            return;
        };
        let to = at.saturating_add_signed(step).min(self.collections.len() - 1);
        let collection = self.collections.remove(at);
        self.collections.insert(to, collection);
    }

    /// Puts games in a collection, or takes them out.
    pub fn sort_in<'a>(&mut self, id: u32, games: impl IntoIterator<Item = &'a str>, inside: bool) {
        let Some(collection) = self.collection_mut(id) else {
            return;
        };
        for game in games {
            let at = collection.games.iter().position(|known| known == game);
            match (at, inside) {
                (None, true) => collection.games.push(game.to_owned()),
                (Some(at), false) => drop(collection.games.remove(at)),
                _ => {}
            }
        }
    }

    pub fn hide<'a>(&mut self, games: impl IntoIterator<Item = &'a str>, hidden: bool) {
        for game in games {
            if hidden {
                self.hidden.insert(game.to_owned());
            } else {
                self.hidden.remove(game);
            }
        }
    }

    /// An empty name brings back the store's.
    pub fn rename(&mut self, game: &str, name: &str) {
        match tidy_name(name) {
            Some(name) => self.names.insert(game.to_owned(), name),
            None => self.names.remove(game),
        };
    }

    /// Remembers a search that led somewhere.
    pub fn searched(&mut self, text: &str) {
        let Some(text) = tidy_name(text).filter(|text| text.chars().count() > 1) else {
            return;
        };
        self.searches.retain(|known| known.to_lowercase() != text.to_lowercase());
        self.searches.insert(0, text);
        self.searches.truncate(SEARCHES);
    }
}

impl Config {
    /// Moves many games to a shelf at once, see [`Config::put_on`].
    pub fn put_all_on<'a>(&mut self, games: impl IntoIterator<Item = &'a str>, shelf: Shelf, now: u64) {
        games.into_iter().for_each(|game| self.put_on(game, shelf, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_are_made_filled_and_brought_back() {
        let mut library = Library::default();
        let couch = library.collect(" Couch\n night ", None).unwrap();
        let best = library.collect("Best", Some(Rule { rated: Rating::from_halves(9), ..Rule::default() })).unwrap();
        assert_eq!(library.collection(couch).unwrap().name, "Couch night");
        assert!(library.collect("couch NIGHT", None).is_none() && library.collect(" ", None).is_none());
        assert!(!library.rename_collection(couch, "best") && library.rename_collection(couch, "Couch"));
        library.sort_in(couch, ["a", "b", "a"], true);
        library.sort_in(couch, ["b", "x"], false);
        assert_eq!(library.collection(couch).unwrap().games, ["a"]);
        library.move_collection(best, -5);
        let ids = |library: &Library| library.collections.iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(&library), [best, couch]);
        let gone = library.drop_collection(best).unwrap();
        assert_eq!(ids(&library), [couch]);
        library.put_back(gone.clone());
        library.put_back(gone);
        assert_eq!(ids(&library), [best, couch]);
    }

    #[test]
    fn old_settings_load_and_new_ones_survive() {
        let old: Config = serde_json::from_str(r#"{ "shelves": { "a": "Playing" } }"#).unwrap();
        assert_eq!(old.library, Library::default());
        let mut config = old;
        config.library.rename("a", "  Quail ");
        config.library.rename("b", "x");
        config.library.rename("b", " ");
        config.library.hide(["a", "b"], true);
        config.library.hide(["a"], false);
        config.library.collect("Short", Some(Rule { hours: Some(5), ..Rule::default() }));
        config.put_all_on(["a", "b"], Shelf::Finished, 7);
        let again: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(again.library, config.library);
        assert_eq!((again.library.names.len(), again.library.hidden.len(), again.finished.len()), (1, 1, 2));
    }

    #[test]
    fn unknown_games_and_stores_are_ignored() {
        let saved = r#"{ "favourites": ["gone:1"], "library": { "hidden": ["gone:1"], "collections": [
            { "id": 1, "name": "Mine", "rule": { "sources": ["Steam", "Gone"], "coop": true } }] } }"#;
        let config: Config = serde_json::from_str(saved).unwrap();
        let rule = config.library.collections[0].rule.clone().unwrap();
        assert_eq!((rule.sources, rule.coop), (vec![Source::Steam], true));
        assert!(config.favourites.contains("gone:1") && config.library.hidden.contains("gone:1"));
    }

    #[test]
    fn remembers_the_last_searches_once() {
        let mut library = Library::default();
        for text in ["zelda", "a", "mario", "Zelda", ""] {
            library.searched(text);
        }
        assert_eq!(library.searches, ["Zelda", "mario"]);
        (0..20).for_each(|n| library.searched(&format!("game {n}")));
        assert_eq!((library.searches.len(), &*library.searches[0]), (SEARCHES, "game 19"));
    }
}
