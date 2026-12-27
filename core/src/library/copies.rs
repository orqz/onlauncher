//! The same game from several stores as one entry.
//!
//! An entry keeps one id for good, whichever copy is installed, so shelves, ratings, notes and everything else
//! stay with it. Nothing kept under the id of another copy is ever changed or removed: joining only copies what
//! the entry does not have yet, and splitting shows the other copies again as they were.
use super::arrange::never_played;
use crate::meta::match_key;
use crate::model::*;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The library as it is shown.
#[derive(Clone, Debug, Default)]
pub struct Entries {
    pub games: Vec<Game>,
    /// By the id of the entry, every copy as its store describes it. Only where that differs from `games`.
    copies: HashMap<String, Vec<Game>>,
}

impl Entries {
    /// All copies of a game. Empty when there is just the one.
    pub fn copies(&self, id: &str) -> &[Game] {
        self.copies.get(id).map(Vec::as_slice).filter(|copies| copies.len() > 1).unwrap_or_default()
    }

    /// The game to hand to [`launch`](super::launch): the chosen copy under its own id and title.
    pub fn to_start<'a>(&'a self, game: &'a Game, config: &Config) -> &'a Game {
        self.copies.get(&game.id).and_then(|copies| chosen(&game.id, copies, config)).unwrap_or(game)
    }

    /// Ids of copies to the ids of their entries, for [`History::under`](crate::history::History::under).
    pub fn ids(&self) -> HashMap<String, String> {
        let ids = self.copies.iter().flat_map(|(id, copies)| copies.iter().map(move |copy| (&copy.id, id)));
        ids.filter(|(copy, id)| copy != id).map(|(copy, id)| (copy.clone(), id.clone())).collect()
    }
}

fn chosen<'a>(id: &str, copies: &'a [Game], config: &Config) -> Option<&'a Game> {
    let find = |wanted: &str| copies.iter().find(|copy| copy.id == wanted);
    config.library.starts.get(id).and_then(|wanted| find(wanted)).or_else(|| find(id)).or(copies.first())
}

/// Joins copies and applies the user's own names and pictures. Call it for the installed games, after
/// [`History::fill`](crate::history::History::fill) and before [`owned`](super::owned) ones are added. `config`
/// learns which copies belong together; true if it has to be saved.
pub fn join(games: Vec<Game>, config: &mut Config) -> (Entries, bool) {
    let groups = group(&games, config);
    let place: HashMap<&str, &str> =
        groups.iter().flat_map(|(id, copies)| copies.iter().map(move |copy| (copy.as_str(), id.as_str()))).collect();
    // An entry takes the place of its first copy.
    let mut order: Vec<Vec<Game>> = vec![];
    let mut begun: HashMap<&str, usize> = HashMap::new();
    for game in games {
        match place.get(game.id.as_str()) {
            Some(id) if begun.contains_key(id) => order[begun[id]].push(game),
            Some(id) => {
                begun.insert(id, order.len());
                order.push(vec![game]);
            }
            None => order.push(vec![game]),
        }
    }
    let ids: HashMap<usize, &str> = begun.into_iter().map(|(id, at)| (at, id)).collect();
    let (mut entries, mut changed) = (Entries::default(), false);
    for (at, copies) in order.into_iter().enumerate() {
        let id = ids.get(&at).map_or_else(|| copies[0].id.clone(), |id| (*id).to_owned());
        changed |= adopt(&id, &copies, config);
        let game = dress(merge(&id, &copies, config), config);
        if copies.len() > 1 || copies[0].id != id || copies[0].title != game.title {
            entries.copies.insert(id, copies);
        }
        entries.games.push(game);
    }
    (entries, changed)
}

/// The id of each entry that is not simply one game, and the ids of its copies.
fn group(games: &[Game], config: &Config) -> BTreeMap<String, Vec<String>> {
    let library = &config.library;
    // Entries that games were joined to before.
    let kept: HashSet<&str> = library.merged.values().map(String::as_str).collect();
    let mut groups: BTreeMap<String, Vec<&Game>> = BTreeMap::new();
    let mut loose: BTreeMap<String, Vec<&Game>> = BTreeMap::new();
    for game in games.iter().filter(|game| !library.split.contains(&game.id)) {
        if let Some(id) = library.merged.get(&game.id) {
            groups.entry(id.clone()).or_default().push(game);
        } else if kept.contains(game.id.as_str()) {
            groups.entry(game.id.clone()).or_default().push(game);
        } else if from_store(game) {
            loose.entry(match_key(&game.title)).or_default().push(game);
        }
    }
    let mut titled: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (id, copies) in &groups {
        for copy in copies.iter().filter(|copy| from_store(copy)) {
            titled.entry(match_key(&copy.title)).or_default().insert(id.clone());
        }
    }
    for (title, same) in loose {
        let known = titled.get(&title);
        let joined = known.and_then(|ids| groups.get(ids.first()?)).map(Vec::as_slice).unwrap_or_default();
        let stores: HashSet<Source> = same.iter().chain(joined).map(|game| game.source).collect();
        // A store with two games of one title means them to be different, and then nobody can tell which is which.
        let clear =
            !title.is_empty() && stores.len() == same.len() + joined.len() && known.is_none_or(|ids| ids.len() == 1);
        if !clear {
            continue;
        }
        let known = known.and_then(|ids| ids.first().cloned());
        let id = known.or_else(|| Some(same.iter().max_by_key(|game| claim(game, config))?.id.clone()));
        if let Some(id) = id {
            groups.entry(id).or_default().extend(same);
        }
    }
    groups.into_iter().map(|(id, copies)| (id, copies.into_iter().map(|copy| copy.id.clone()).collect())).collect()
}

/// Joined by title without asking, unlike games on this PC and for consoles.
fn from_store(game: &Game) -> bool {
    !matches!(game.source, Source::Local | Source::Emulated | Source::Minecraft | Source::Roblox)
}

/// Which copy gives the entry its id: the one the user has done most with, and the same one every time.
fn claim<'a>(game: &'a Game, config: &Config) -> (usize, bool, bool, Reverse<&'a str>) {
    let id = &game.id;
    let kept = [
        config.shelves.contains_key(id),
        config.opinions.contains_key(id),
        config.favourites.contains(id),
        config.library.names.contains_key(id),
        config.library.art.contains_key(id),
    ];
    let kept = kept.into_iter().filter(|has| *has).count();
    // Steam knows most about its games, such as achievements.
    (kept, game.source == Source::Steam, !never_played(game), Reverse(id))
}

fn merge(id: &str, copies: &[Game], config: &Config) -> Game {
    let mut game = chosen(id, copies, config).unwrap_or(&copies[0]).clone();
    game.id = id.to_owned();
    for copy in copies {
        game.steam_appid = game.steam_appid.or(copy.steam_appid);
        game.cover = game.cover.or_else(|| copy.cover.clone());
        game.hero = game.hero.or_else(|| copy.hero.clone());
        game.logo = game.logo.or_else(|| copy.logo.clone());
        game.last_played = game.last_played.max(copy.last_played);
    }
    // Every store counts only what was played through it.
    game.playtime = copies.iter().filter_map(|copy| copy.playtime).reduce(u32::saturating_add);
    game
}

/// Gives the entry what the user kept under its copies, once for each of them.
fn adopt(id: &str, copies: &[Game], config: &mut Config) -> bool {
    let mut changed = false;
    for copy in copies.iter().filter(|copy| copy.id != id) {
        if config.library.merged.get(&copy.id).is_none_or(|known| known != id) {
            config.library.merged.insert(copy.id.clone(), id.to_owned());
            take_over(id, &copy.id, config);
            changed = true;
        }
    }
    changed
}

fn take_over(id: &str, from: &str, config: &mut Config) {
    fn fill<T: Clone>(map: &mut BTreeMap<String, T>, id: &str, from: &str) {
        if let Some(value) = map.get(from).filter(|_| !map.contains_key(id)).cloned() {
            map.insert(id.to_owned(), value);
        }
    }
    if config.shelves.get(id).is_none_or(|shelf| *shelf == Shelf::None) {
        config.shelves.remove(id);
        config.finished.remove(id);
        fill(&mut config.finished, id, from);
        fill(&mut config.shelves, id, from);
    }
    if config.rating(id).is_none() {
        config.rate(id, config.rating(from));
    }
    let (own, theirs) = (config.note(id).to_owned(), config.note(from).to_owned());
    if own.is_empty() || theirs.contains(&own) {
        config.write_note(id, &theirs);
    } else if !theirs.is_empty() && !own.contains(&theirs) {
        config.write_note(id, &format!("{own}\n{theirs}"));
    }
    if config.favourites.contains(from) {
        config.favourites.insert(id.to_owned());
    }
    // Whichever copy is started, friends see no more than they were meant to.
    share(&mut config.discord.games, id, from);
    let library = &mut config.library;
    fill(&mut library.names, id, from);
    fill(&mut library.art, id, from);
    if let Some(earlier) = library.added.get(from).copied() {
        library.added.entry(id.to_owned()).and_modify(|time| *time = earlier.min(*time)).or_insert(earlier);
    }
    for collection in &mut library.collections {
        let has = |wanted: &str| collection.games.iter().position(|game| game == wanted);
        if let (None, Some(at)) = (has(id), has(from)) {
            collection.games.insert(at, id.to_owned());
        }
    }
    // Hidden only if every copy was.
    if !library.hidden.contains(from) {
        library.hidden.remove(id);
    }
}

/// Gives a game the user's own name and pictures.
pub fn dress(mut game: Game, config: &Config) -> Game {
    if let Some(name) = config.library.names.get(&game.id) {
        game.original = Some(std::mem::replace(&mut game.title, name.clone()));
    }
    if let Some(art) = config.library.art.get(&game.id) {
        let own = |path: &Option<std::path::PathBuf>| path.clone().filter(|path| path.is_file());
        game.cover = own(&art.cover).or(game.cover);
        game.hero = own(&art.hero).or(game.hero);
        game.logo = own(&art.logo).or(game.logo);
    }
    game
}

fn share(games: &mut BTreeMap<String, Showing>, a: &str, b: &str) {
    let strictest = [a, b].iter().filter_map(|id| games.get(*id).copied()).max_by_key(|showing| match showing {
        Showing::Everything => 0,
        Showing::Title => 1,
        Showing::Nothing => 2,
    });
    if let Some(showing) = strictest {
        for id in [a, b] {
            games.insert(id.to_owned(), showing);
        }
    }
}

impl Config {
    /// What friends may see of a game, the same for all its copies. None follows the general setting.
    pub fn show_friends(&mut self, id: &str, copies: &[Game], showing: Option<Showing>) {
        for id in copies.iter().map(|copy| copy.id.as_str()).chain([id]) {
            match showing {
                Some(showing) => self.discord.games.insert(id.to_owned(), showing),
                None => self.discord.games.remove(id),
            };
        }
    }

    /// Shows the copies of this entry as games of their own.
    pub fn split_up(&mut self, entry: &str, copies: &[Game]) {
        let library = &mut self.library;
        library.split.extend(copies.iter().map(|copy| copy.id.clone()));
        library.merged.retain(|_, id| id != entry);
        library.starts.remove(entry);
    }

    /// Shows a game under another one that the user says is the same, with all its copies.
    pub fn put_together(&mut self, entry: &str, other: &str) {
        if entry == other {
            return;
        }
        let library = &mut self.library;
        for id in [entry, other] {
            library.split.remove(id);
        }
        library.merged.remove(entry);
        library.merged.values_mut().filter(|id| *id == other).for_each(|id| *id = entry.to_owned());
        library.merged.insert(other.to_owned(), entry.to_owned());
        take_over(entry, other, self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::game;

    fn copy(id: &str, title: &str, source: Source, minutes: u32) -> Game {
        Game { title: title.into(), source, playtime: Some(minutes), last_played: Some(minutes.into()), ..game(id) }
    }

    fn quails() -> Vec<Game> {
        vec![
            copy("gog:1", "Quail Quest", Source::Gog, 30),
            copy("steam:9", "Zebra", Source::Steam, 1),
            copy("steam:1", "Quail Quest™", Source::Steam, 60),
            copy("rom:q", "Quail Quest", Source::Emulated, 5),
        ]
    }

    fn ids(entries: &Entries) -> Vec<&str> {
        entries.games.iter().map(|game| game.id.as_str()).collect()
    }

    #[test]
    fn joins_copies_from_different_stores() {
        let mut config = Config::default();
        let (entries, changed) = join(quails(), &mut config);
        assert_eq!((ids(&entries), changed), (vec!["steam:1", "steam:9", "rom:q"], true));
        let quail = &entries.games[0];
        assert_eq!((quail.playtime, quail.last_played, quail.source), (Some(90), Some(60), Source::Steam));
        assert_eq!((entries.copies("steam:1").len(), entries.copies("steam:9").len()), (2, 0));
        assert_eq!(entries.ids(), [("gog:1".into(), "steam:1".into())].into());
        assert_eq!(entries.to_start(quail, &config).id, "steam:1");
        config.library.starts.insert("steam:1".into(), "gog:1".into());
        let (entries, changed) = join(quails(), &mut config);
        assert_eq!((ids(&entries)[0], entries.games[0].source, changed), ("steam:1", Source::Gog, false));
        assert_eq!(entries.to_start(&entries.games[0], &config).id, "gog:1");
        assert_eq!(entries.to_start(&entries.games[1], &config).id, "steam:9");
    }

    #[test]
    fn what_the_user_kept_is_never_lost() {
        let mut config = Config::default();
        config.put_on("gog:1", Shelf::Finished, 5);
        config.rate("gog:1", Rating::from_halves(8));
        config.write_note("gog:1", "Good");
        config.write_note("steam:1", "Music");
        config.favourites.insert("gog:1".into());
        let list = config.library.collect("Best", None).unwrap();
        config.library.sort_in(list, ["gog:1"], true);
        // The copy with more in it gives the id.
        let (entries, _) = join(quails(), &mut config);
        assert_eq!((ids(&entries)[0], config.note("gog:1")), ("gog:1", "Good\nMusic"));
        config.put_together("steam:1", "gog:1");
        let (entries, _) = join(quails(), &mut config);
        assert_eq!(ids(&entries)[0], "steam:1");
        assert_eq!((config.shelves["steam:1"], config.finished_on("steam:1")), (Shelf::Finished, Some(5)));
        assert_eq!(config.rating("steam:1"), Rating::from_halves(8));
        assert!(config.favourites.contains("steam:1"));
        assert_eq!(config.library.collections[0].games, ["steam:1", "gog:1"]);

        config.split_up("steam:1", entries.copies("steam:1"));
        let (entries, changed) = join(quails(), &mut config);
        assert_eq!((entries.games.len(), changed), (4, false));
        assert_eq!((config.shelves["gog:1"], config.rating("gog:1")), (Shelf::Finished, Rating::from_halves(8)));
        config.put_together("gog:1", "steam:1");
        assert_eq!(join(quails(), &mut config).0.games.len(), 3);
    }

    #[test]
    fn friends_see_no_more_through_another_copy() {
        let mut config = Config::default();
        config.discord.games = [("gog:1".into(), Showing::Nothing), ("steam:1".into(), Showing::Everything)].into();
        let (entries, _) = join(quails(), &mut config);
        assert!(["gog:1", "steam:1"].iter().all(|id| config.discord.games[*id] == Showing::Nothing));
        config.show_friends("steam:1", entries.copies("steam:1"), None);
        assert!(config.discord.games.is_empty() && !join(quails(), &mut config).1);
    }

    #[test]
    fn what_was_taken_back_stays_away() {
        let mut config = Config::default();
        config.rate("gog:1", Rating::from_halves(8));
        config.shelves.insert("steam:1".into(), Shelf::Playing);
        config.favourites.insert("steam:1".into());
        join(quails(), &mut config);
        assert!(config.rating("steam:1").is_some());
        config.rate("steam:1", None);
        assert!(!join(quails(), &mut config).1);
        assert_eq!(config.rating("steam:1"), None);
    }

    #[test]
    fn an_entry_outlives_its_copy() {
        let mut config = Config::default();
        join(quails(), &mut config);
        config.rate("steam:1", Rating::from_halves(8));
        let left = || quails().into_iter().filter(|game| game.id != "steam:1").collect::<Vec<_>>();
        let (entries, _) = join(left(), &mut config);
        assert_eq!(ids(&entries), ["steam:1", "steam:9", "rom:q"]);
        assert_eq!(entries.to_start(&entries.games[0], &config).id, "gog:1");
        assert!(entries.copies("steam:1").is_empty());
        // A third store joins the entry that is there.
        let more = [left(), vec![copy("epic:q", "Quail Quest", Source::Epic, 1)]].concat();
        let (entries, _) = join(more, &mut config);
        assert_eq!((ids(&entries)[0], entries.copies("steam:1").len()), ("steam:1", 2));
    }

    #[test]
    fn does_not_guess() {
        let mut config = Config::default();
        let games = vec![
            copy("steam:1", "Prey", Source::Steam, 0),
            copy("steam:2", "Prey", Source::Steam, 0),
            copy("gog:1", "Prey", Source::Gog, 0),
            copy("local:p", "Prey", Source::Local, 0),
        ];
        assert_eq!(join(games.clone(), &mut config).0.games.len(), 4);
        config.put_together("steam:2", "gog:1");
        config.put_together("steam:2", "local:p");
        let (entries, _) = join(games, &mut config);
        assert_eq!((ids(&entries), entries.copies("steam:2").len()), (vec!["steam:1", "steam:2"], 3));
    }

    #[test]
    fn own_names_do_not_reach_the_store() {
        let mut config = Config::default();
        config.library.rename("lutris:1", "Bird");
        let (entries, _) = join(vec![copy("lutris:1", "Quail Quest", Source::Lutris, 0)], &mut config);
        assert_eq!((entries.games[0].title.as_str(), entries.games[0].original_title()), ("Bird", "Quail Quest"));
        assert_eq!(entries.to_start(&entries.games[0], &config).title, "Quail Quest");
        assert!(entries.copies("lutris:1").is_empty() && entries.ids().is_empty());
    }
}
