//! The home screen: a short list of games, and the actions for them.
use super::*;

/// The focus on the home screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    Play,
    Favourite,
    List,
    /// The button below the list.
    All,
    /// The button that connects friends, or the open panel.
    Friends,
    /// At the top right. Opens You.
    Profile,
}

const ASK_TO_QUIT: &str = "Press again to quit";

/// Games on the home screen.
pub const PICKS: usize = 6;

impl App {
    /// The game selected at home, whatever screen is open.
    pub fn home_game(&self) -> Option<&Game> {
        self.shown.get(self.selected).map(|&i| &self.games[i])
    }

    /// Selects any game at home. One that is not in the list is added for now.
    pub fn select_at_home(&mut self, index: usize) {
        if !self.shown.contains(&index) {
            self.list(None);
            self.shown.push(index);
        }
        let place = self.shown.iter().position(|&at| at == index).unwrap_or(0);
        if place != self.selected {
            self.selected = place;
            self.settle = 0.0;
        }
    }

    /// Fills the list on the home screen. The selection goes to `current` if it is still there.
    pub fn list(&mut self, current: Option<String>) {
        let picks = picks(&self.games[..self.installed], &self.config);
        self.tags = picks.iter().filter_map(|&(at, tag)| Some((self.games[at].id.clone(), tag?))).collect();
        self.shown = picks.into_iter().map(|(at, _)| at).collect();
        let at_home = !matches!(self.tab, Tab::Search | Tab::You);
        // An open page keeps its game, even one that is no longer in the list.
        if at_home && (self.page_open || self.launching) {
            let open = self.games.iter().position(|game| Some(&game.id) == current.as_ref());
            self.shown.extend(open.filter(|at| !self.shown.contains(at)));
        }
        let place = self.shown.iter().position(|&i| Some(&self.games[i].id) == current.as_ref());
        self.selected = place.unwrap_or(0);
        if place.is_none() && at_home {
            // The game is gone, and its page must not show another one.
            (self.page_open, self.viewing) = (false, false);
            self.settle = 0.0;
        }
        self.touch();
    }

    /// A short text about a game. None if there is nothing useful to say.
    pub fn tag(&self, game: &Game) -> Option<String> {
        let shelf = match self.shelf(game) {
            Shelf::None => None,
            Shelf::Backlog => Some("Backlog"),
            Shelf::Playing => Some("Playing"),
            Shelf::Finished => Some("Finished"),
        };
        if let Some(words) = self.sorted_by(game).or_else(|| self.price_news(game)) {
            return Some(words);
        }
        let words = self.tags.get(&game.id).copied().or(shelf);
        let console = || (game.source == Source::Emulated).then(|| game.platform.clone());
        words.map(String::from).or_else(|| hours(game)).or_else(console)
    }

    /// Opens a place that needs no code.
    pub fn open_unlocked(&mut self) {
        self.settings.leave();
        (self.tab, self.page_open, self.menu) = (Tab::Library, false, false);
    }

    pub(super) fn act_library(&mut self, action: Action, worker: &Worker) {
        if self.friends.open && self.act_friends(action, worker) {
            return;
        }
        let last = self.shown.len().saturating_sub(1);
        let before = self.selected;
        self.tap = match action {
            Action::Accept => Some(self.zone),
            Action::Play => Some(Zone::Play),
            Action::Favourite | Action::Trailer => Some(Zone::Favourite),
            _ => self.tap,
        };
        match (action, self.zone) {
            (Action::Up, Zone::All) | (Action::Down, Zone::Profile) => self.zone = Zone::List,
            (Action::Up, Zone::List) if self.selected == 0 => self.zone = Zone::Profile,
            (Action::Up, Zone::Profile) => {}
            (Action::Up, _) => self.selected = self.selected.saturating_sub(1),
            (Action::Down, Zone::List) if self.selected == last && self.has_more() => self.zone = Zone::All,
            (Action::Down, Zone::List | Zone::Play | Zone::Favourite) => self.selected = (self.selected + 1).min(last),
            (Action::PageStep(step), _) => {
                self.selected = self.selected.saturating_add_signed(step as isize * (PICKS as isize - 1)).min(last);
            }
            (Action::Accept, Zone::Profile) => self.open_you(),
            (Action::Left, Zone::Friends | Zone::Profile) => self.zone = Zone::List,
            (Action::Left, Zone::List | Zone::All) if self.game().is_some() => self.zone = Zone::Favourite,
            (Action::Left, Zone::Favourite) => self.zone = Zone::Play,
            (Action::Left, _) => self.menu = true,
            (Action::Right, Zone::Play) => self.zone = Zone::Favourite,
            (Action::Right, Zone::Favourite) => self.zone = Zone::List,
            (Action::Right, Zone::List | Zone::All | Zone::Profile) if self.can_connect => self.zone = Zone::Friends,
            (Action::Right, Zone::List | Zone::All | Zone::Profile) | (Action::Friends, _) => self.open_friends(),
            (Action::Accept, Zone::Play) | (Action::Play, _) => self.play(worker),
            (Action::Accept, Zone::Favourite) | (Action::Favourite | Action::Trailer, _) => self.toggle_favourite(),
            (Action::Accept, Zone::All) | (Action::AllGames, _) => {
                self.tab = Tab::Search;
                self.open_grid();
            }
            (Action::Accept, Zone::Friends) | (Action::Connect, _) => {
                self.open_tab(Tab::Settings, worker);
                self.show_connections();
            }
            (Action::Pick(index), _) if index != self.selected => {
                self.zone = Zone::List;
                self.selected = index.min(last);
            }
            (Action::Accept | Action::Pick(_), _) if self.game().is_some() => self.open_page(),
            (Action::Shelf, _) => self.cycle_shelf(),
            (Action::Back, zone) if zone != Zone::List => self.zone = Zone::List,
            (Action::Back, _) if matches!(&self.toast, Some((asked, _)) if asked == ASK_TO_QUIT) => self.quit = true,
            (Action::Back, _) => self.say(ASK_TO_QUIT),
            _ => {}
        }
        if self.selected != before {
            self.settle = 0.0;
        }
    }

    /// Whether All games has something to show, so that its button is useful.
    pub fn has_more(&self) -> bool {
        !self.games.is_empty()
    }

    pub fn toggle_favourite(&mut self) {
        if self.asks_code() {
            return;
        }
        let Some(id) = self.game().map(|g| g.id.clone()) else { return };
        if !self.config.favourites.remove(&id) {
            self.config.favourites.insert(id);
        }
        self.cue = Some(Cue::Shelf);
        self.save();
    }

    pub fn cycle_shelf(&mut self) {
        let Some(game) = self.game() else { return };
        let next = match self.shelf(game) {
            Shelf::None => Shelf::Backlog,
            Shelf::Backlog => Shelf::Playing,
            Shelf::Playing => Shelf::Finished,
            Shelf::Finished => Shelf::None,
        };
        let id = game.id.clone();
        self.config.put_on(&id, next, history::now());
        self.sort_grid();
        self.fill_you();
        self.cue = Some(Cue::Shelf);
        self.save();
    }
}

/// The games to show first, with the reasons. The remaining places go to the last played ones.
pub fn picks(games: &[Game], config: &Config) -> Vec<(usize, Option<&'static str>)> {
    let time = |game: &Game| u64::from(game.playtime.unwrap_or(0));
    let last = |game: &Game| game.last_played.unwrap_or(0);
    let on = |game: &Game, shelf| config.shelves.get(&game.id) == Some(&shelf);
    let mut picks: Vec<(usize, Option<&'static str>)> = vec![];
    let mut pick = |tag: Option<&'static str>, most: usize, rank: &dyn Fn(&Game) -> u64| {
        let mut found: Vec<_> = (0..games.len())
            .filter(|at| !picks.iter().any(|(picked, _)| picked == at) && rank(&games[*at]) > 0)
            .filter(|at| !config.library.hidden.contains(&games[*at].id))
            .collect();
        found.sort_by_key(|&at| std::cmp::Reverse(rank(&games[at])));
        let room = PICKS.saturating_sub(picks.len()).min(most);
        picks.extend(found.into_iter().take(room).map(|at| (at, tag)));
    };
    pick(Some("Last played"), 1, &last);
    // Only Steam tells whether a game was ever started.
    pick(Some("New"), 1, &|game| (game.source == Source::Steam && last(game) == 0 && time(game) == 0) as u64);
    pick(Some("Most played"), 1, &time);
    pick(Some("Favourite"), 2, &|game| if config.favourites.contains(&game.id) { 1 + last(game) } else { 0 });
    // Shelves have labels of their own, and the rest only fills the list.
    pick(None, 2, &|game| if on(game, Shelf::Playing) { 1 + last(game) } else { 0 });
    pick(None, 1, &|game| on(game, Shelf::Backlog) as u64);
    pick(None, PICKS, &last);
    pick(None, PICKS, &|_| 1);
    picks
}

/// "12 h played", from one hour on.
pub fn hours(game: &Game) -> Option<String> {
    game.playtime.filter(|time| *time >= 60).map(|time| format!("{} h played", time / 60))
}

#[cfg(test)]
mod tests {
    use super::{super::tests::*, *};

    #[test]
    fn going_back_twice_quits() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Deals, deals: Some(Ok(vec![])), ..default() };
        go(&mut app, &worker, &[Action::Back, Action::Back]);
        assert!(!app.quit && app.toast.is_some());
        app.say("Something else");
        go(&mut app, &worker, &[Action::Back]);
        assert!(!app.quit);
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.quit);
    }

    #[test]
    fn picks_are_different_games() {
        let games: Vec<_> = (0..9).map(|n| game(&n.to_string(), n * 60, (9 - n as u64) % 9)).collect();
        let mut config = Config::default();
        config.favourites.insert("8".into());
        config.shelves.insert("5".into(), Shelf::Backlog);
        let picks = picks(&games, &config);
        let tags: Vec<_> = picks.iter().map(|(_, tag)| *tag).collect();
        assert_eq!(tags, [Some("Last played"), Some("New"), Some("Most played"), None, None, None]);
        assert_eq!(picks[3].0, 5);
        let mut different: Vec<_> = picks.iter().map(|(at, _)| at).collect();
        different.sort();
        different.dedup();
        assert_eq!(different.len(), PICKS);
    }

    #[test]
    fn every_game_can_be_reached_and_the_place_is_kept() {
        let worker = Worker::default();
        let mut app = App { config: default(), ..default() };
        app.receive(Msg::Library((0..9).map(|n| game(&n.to_string(), 0, n)).collect()));
        go(&mut app, &worker, &[Action::Down; PICKS]);
        assert_eq!((app.selected, app.zone), (PICKS - 1, Zone::All));
        let before = app.game().map(|g| g.id.clone());
        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!((app.grid.shown.len(), app.tab, app.game().map(|g| g.id.clone())), (9, Tab::Search, before));
        go(&mut app, &worker, &[Action::Back]);
        assert_eq!((app.shown.len(), app.selected), (PICKS, PICKS - 1));
    }

    #[test]
    fn played_games_without_a_store_have_hours() {
        let mut app = App { config: default(), ..default() };
        let game = |id: &str, source| Game { source, playtime: None, last_played: None, ..game(id, 0, 0) };
        let part = history::Part { start: 1_800_000_000, seconds: 12 * 3600 + 60 };
        let session = |id: &str| history::PlaySession { id: id.into(), title: id.into(), parts: vec![part] };
        app.receive(Msg::History(History::of([session("rom")])));
        app.receive(Msg::Library(vec![game("other", Source::Local), game("rom", Source::Local)]));
        assert_eq!((app.shown[0], app.tag(&app.games[1]).as_deref()), (1, Some("Last played")));
        app.tags.clear();
        assert_eq!(app.tag(&app.games[1]).as_deref(), Some("12 h played"));
    }

    #[test]
    fn an_open_page_never_changes_its_game() {
        let mut app = App { config: default(), ..default() };
        let games = |ids: std::ops::Range<u64>| Msg::Library(ids.map(|n| game(&n.to_string(), 0, n)).collect());
        app.receive(games(0..6));
        app.selected = app.shown.iter().position(|&at| app.games[at].id == "0").unwrap();
        app.open_page();
        // Newer games push it out of the picks.
        app.receive(games(0..20));
        assert_eq!((app.page_open, app.game().map(|g| g.id.as_str())), (true, Some("0")));
        app.viewing = true;
        app.receive(games(1..20));
        assert!(!app.page_open && !app.viewing);
    }
}
