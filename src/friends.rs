//! The friends shown on the home screen, and what the buttons do in the open panel.
//! Whatever knows friends fills in `Friends`, and the panel follows.
use crate::{
    state::{Action, App, Tab, Zone},
    worker::Worker,
};
use bevy::prelude::*;
use std::path::PathBuf;

#[derive(Resource, Default, Debug)]
pub struct Friends {
    /// False until the user has connected an account.
    pub connected: bool,
    /// Connected, but nothing is known yet.
    pub loading: bool,
    /// In the order they are shown: people in a game first.
    pub list: Vec<Friend>,
    /// One sentence to show when there is trouble.
    pub problem: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Status {
    Online,
    Away,
    Busy,
    #[default]
    Offline,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Online => "Online",
            Status::Away => "Away",
            Status::Busy => "Busy",
            Status::Offline => "Offline",
        }
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Friend {
    /// Stays the same between updates, so that the panel can tell who moved.
    pub id: String,
    pub name: String,
    pub avatar: Option<PathBuf>,
    pub status: Status,
    pub playing: Option<Playing>,
    /// Their public page.
    pub profile: Option<String>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Playing {
    pub title: String,
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    /// Its id in the library, if it is there.
    pub game: Option<String>,
    pub steam_appid: Option<u32>,
}

impl Friends {
    /// Those who are here, whatever they do.
    pub fn online(&self) -> impl Iterator<Item = &Friend> {
        self.list.iter().filter(|friend| friend.status != Status::Offline)
    }
}

/// The parts of the open panel, from top to bottom.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Group {
    Playing,
    Here,
    Offline,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Playing, Group::Here, Group::Offline];

    pub fn of(friend: &Friend) -> Self {
        match friend.status {
            Status::Offline => Group::Offline,
            _ if friend.playing.is_some() => Group::Playing,
            _ => Group::Here,
        }
    }

    /// How many stand next to each other.
    pub fn across(self) -> usize {
        match self {
            Group::Playing => 1,
            Group::Here => 2,
            Group::Offline => 10,
        }
    }
}

/// One friend in the panel.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub id: String,
    /// Place in `Friends::list`.
    pub index: usize,
    pub group: Group,
    /// What choosing them leads to.
    game: Option<String>,
    link: Option<String>,
}

/// What the buttons need to know of the panel.
#[derive(Default)]
pub struct Panel {
    /// There is a panel that can open, and somebody to show in it.
    pub ready: bool,
    pub open: bool,
    /// The friend in focus.
    pub at: usize,
    pub people: Vec<Entry>,
}

impl Panel {
    /// Follows the friends. The focus stays on the same person, wherever they go.
    pub fn sync(&mut self, friends: &Friends, ready: bool) {
        let entry = |(index, friend): (usize, &Friend)| {
            let playing = friend.playing.as_ref().filter(|_| friend.status != Status::Offline);
            let store =
                playing.and_then(|p| p.steam_appid).map(|id| format!("https://store.steampowered.com/app/{id}/"));
            Entry {
                id: friend.id.clone(),
                index,
                group: Group::of(friend),
                game: playing.and_then(|playing| playing.game.clone()),
                link: store.or_else(|| friend.profile.clone()),
            }
        };
        let current = self.people.get(self.at).map(|person| person.id.clone());
        self.people = friends.list.iter().enumerate().map(entry).collect();
        self.people.sort_by_key(|person| person.group);
        let same = self.people.iter().position(|person| Some(&person.id) == current.as_ref());
        self.at = same.unwrap_or(self.at).min(self.people.len().saturating_sub(1));
        self.ready = ready && (friends.loading || !self.people.is_empty());
        self.open &= self.ready;
    }

    /// First place and size of a group.
    fn group(&self, group: Group) -> (usize, usize) {
        let first = self.people.partition_point(|person| person.group < group);
        (first, self.people.partition_point(|person| person.group <= group) - first)
    }

    /// Who is next in a direction. None at the edge.
    pub fn next(&self, at: usize, direction: Action) -> Option<usize> {
        let group = self.people.get(at)?.group;
        let (first, count) = self.group(group);
        let across = group.across();
        let (row, column) = ((at - first) / across, (at - first) % across);
        // Rows of different widths keep to the same part of the panel.
        // A card is as wide as all of them, so it leads to the first.
        let below = |to: Group| {
            if across == 1 { 0 } else { ((column as f32 + 0.5) / across as f32 * to.across() as f32) as usize }
        };
        match direction {
            Action::Left => (column > 0).then(|| at - 1),
            Action::Right => (column + 1 < across && at + 1 < first + count).then_some(at + 1),
            Action::Up if row > 0 => Some(at - across),
            Action::Up => Group::ALL.into_iter().rev().filter(|to| *to < group).find_map(|to| {
                let (first, count) = self.group(to);
                let last_row = count.checked_sub(1)? / to.across() * to.across();
                Some(first + (last_row + below(to)).min(count - 1))
            }),
            Action::Down if (row + 1) * across < count => Some((at + across).min(first + count - 1)),
            Action::Down => Group::ALL.into_iter().filter(|to| *to > group).find_map(|to| {
                let (first, count) = self.group(to);
                Some(first + below(to).min(count.checked_sub(1)?))
            }),
            _ => None,
        }
    }
}

/// What choosing a friend leads to.
#[derive(PartialEq, Debug)]
enum Goal {
    /// A game in the library, as an index into `games`.
    Game(usize),
    Page(String),
}

impl App {
    pub fn open_friends(&mut self) {
        if self.friends.open {
            self.close_friends();
        } else if self.friends.ready {
            self.friends.open = true;
            self.friends.at = 0;
            self.zone = Zone::Friends;
        }
    }

    pub fn close_friends(&mut self) {
        if self.friends.open {
            self.friends.open = false;
            self.zone = Zone::List;
        }
    }

    fn goal(&self, at: usize) -> Option<Goal> {
        let person = self.friends.people.get(at)?;
        let own = person.game.as_ref().and_then(|id| self.games.iter().position(|game| game.id == *id));
        own.map(Goal::Game).or_else(|| person.link.clone().map(Goal::Page))
    }

    /// Buttons while the panel is open. False for what belongs to the rest of the home screen.
    pub fn act_friends(&mut self, action: Action, worker: &Worker) -> bool {
        match action {
            Action::Play | Action::Favourite => return false,
            Action::Connect => {
                self.open_tab(Tab::Settings, worker);
                self.show_connections();
            }
            Action::Back | Action::Friends => self.close_friends(),
            // The game list is behind the panel, so a click there is a click beside it.
            Action::Pick(_) | Action::AllGames => self.close_friends(),
            Action::Friend(index) if index != self.friends.at => {
                self.friends.at = index.min(self.friends.people.len().saturating_sub(1));
            }
            Action::Accept | Action::Friend(_) => {
                self.tap = Some(Zone::Friends);
                self.visit(self.friends.at);
            }
            Action::PageStep(step) => {
                let direction = if step < 0 { Action::Up } else { Action::Down };
                for _ in 0..4 {
                    self.friends.at = self.friends.next(self.friends.at, direction).unwrap_or(self.friends.at);
                }
            }
            Action::Left | Action::Right | Action::Up | Action::Down => {
                match self.friends.next(self.friends.at, action) {
                    Some(next) => self.friends.at = next,
                    None if action == Action::Left => self.close_friends(),
                    None => {}
                }
            }
            _ => {}
        }
        true
    }

    /// Opens the game someone plays, or their page.
    pub fn visit(&mut self, at: usize) {
        match self.goal(at) {
            Some(Goal::Game(index)) => {
                (self.tab, self.menu) = (Tab::Library, false);
                self.show_game(index);
            }
            Some(Goal::Page(url)) => self.open_url(&url),
            None => {}
        }
    }

    /// Opens the page of any game, also one that is not among the picks.
    fn show_game(&mut self, index: usize) {
        self.bring(index);
        self.open_page();
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{settings::Section, sound::Cue, worker::Msg};
    use onlauncher_core::{Game, LaunchTarget, Source};

    /// Invented friends: so many who play, are here, and are offline.
    pub fn people(playing: usize, here: usize, offline: usize) -> Friends {
        let friend = |at: usize| Friend {
            id: format!("steam:{at}"),
            name: format!("Friend {at}"),
            status: if at < playing + here { Status::Online } else { Status::Offline },
            playing: (at < playing).then(|| Playing { title: format!("Game {at}"), ..default() }),
            ..default()
        };
        Friends { connected: true, list: (0..playing + here + offline).map(friend).collect(), ..default() }
    }

    fn panel(playing: usize, here: usize, offline: usize) -> Panel {
        let mut panel = Panel::default();
        panel.sync(&people(playing, here, offline), true);
        panel
    }

    #[test]
    fn every_friend_can_be_reached_and_the_way_back_exists() {
        for (playing, here, offline) in [(3, 4, 10), (0, 3, 23), (2, 0, 1), (0, 0, 12), (5, 1, 0), (0, 0, 0)] {
            let panel = panel(playing, here, offline);
            let count = playing + here + offline;
            let mut seen = vec![false; count];
            let mut waiting: Vec<usize> = (0..count.min(1)).collect();
            while let Some(at) = waiting.pop() {
                if std::mem::replace(&mut seen[at], true) {
                    continue;
                }
                for direction in [Action::Left, Action::Right, Action::Up, Action::Down] {
                    let Some(next) = panel.next(at, direction) else { continue };
                    assert!(next < count && next != at, "{at} {direction:?} {next}");
                    waiting.push(next);
                }
            }
            assert!(seen.iter().all(|seen| *seen), "{playing} {here} {offline}");
        }
    }

    #[test]
    fn moving_between_groups_keeps_the_side() {
        let panel = panel(3, 4, 10);
        assert_eq!(panel.next(2, Action::Down), Some(3));
        // The right one of two leads to the right half of ten, and back.
        assert_eq!(panel.next(6, Action::Down), Some(14));
        assert_eq!(panel.next(16, Action::Up), Some(6));
        assert_eq!(panel.next(3, Action::Up), Some(2));
        assert_eq!((panel.next(0, Action::Up), panel.next(3, Action::Left)), (None, None));
    }

    #[test]
    fn the_focus_stays_on_the_same_person() {
        let mut friends = people(1, 3, 2);
        let mut panel = Panel::default();
        panel.sync(&friends, true);
        panel.at = 3;
        friends.list[3].playing = Some(Playing::default());
        friends.list.swap(1, 3);
        panel.sync(&friends, true);
        assert_eq!(
            (panel.at, panel.people[panel.at].id.as_str(), panel.people[1].group),
            (1, "steam:3", Group::Playing)
        );
        friends.list.truncate(1);
        panel.sync(&friends, true);
        assert_eq!(panel.at, 0);
        for (friends, connected) in [(&friends, false), (&people(0, 0, 0), true)] {
            panel.open = true;
            panel.sync(friends, connected);
            assert!(!panel.open && !panel.ready);
        }
    }

    fn game(id: usize) -> Game {
        Game {
            id: format!("steam:{id}"),
            title: format!("Game {id}"),
            source: Source::Steam,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: Some(id as u32),
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    #[test]
    fn choosing_a_friend_leads_to_their_game_or_their_page() {
        let mut app = App { config: default(), ..default() };
        app.receive(Msg::Library((0..9).map(game).collect()));
        let mut friends = people(3, 1, 1);
        for (at, friend) in friends.list.iter_mut().enumerate() {
            friend.profile = Some(format!("https://steamcommunity.com/profiles/{at}"));
        }
        let playing =
            |game: Option<&str>, appid| Some(Playing { game: game.map(String::from), steam_appid: appid, ..default() });
        friends.list[0].playing = playing(Some("steam:8"), Some(8));
        friends.list[1].playing = playing(None, Some(77));
        friends.list[2].playing = playing(None, None);
        app.friends.sync(&friends, true);
        let mut goals = vec![];
        for at in 0..5 {
            app.friends.at = at;
            goals.push(app.goal(app.friends.at));
        }
        let profile = |at: usize| Some(Goal::Page(format!("https://steamcommunity.com/profiles/{at}")));
        let store = Some(Goal::Page("https://store.steampowered.com/app/77/".into()));
        assert_eq!(goals, [Some(Goal::Game(8)), store, profile(2), profile(3), profile(4)]);

        // Also when the game is not among the picks.
        let worker = Worker::default();
        app.act(Action::Friends, &worker);
        assert_eq!((app.friends.open, app.cue.take()), (true, Some(Cue::Open)));
        app.act(Action::Accept, &worker);
        assert!(app.page_open && app.game().is_some_and(|game| game.id == "steam:8"));
        assert_eq!(app.cue.take(), Some(Cue::Open));
        app.act(Action::Back, &worker);
        assert_eq!((app.page_open, app.friends.open, app.cue.take()), (false, true, Some(Cue::Back)));
    }

    #[test]
    fn the_panel_opens_moves_and_closes_with_fitting_sounds() {
        let worker = Worker::default();
        let mut app = App { config: default(), ..default() };
        app.receive(Msg::Library((0..3).map(game).collect()));
        let hear = |app: &mut App, steps: &[(Action, Option<Cue>)]| {
            for (action, cue) in steps {
                app.act(*action, &worker);
                assert_eq!(app.cue.take(), *cue, "{action:?}");
            }
        };
        hear(&mut app, &[(Action::Right, Some(Cue::Edge))]);
        app.friends.sync(&people(2, 2, 0), true);
        hear(
            &mut app,
            &[
                (Action::Right, Some(Cue::Open)),
                (Action::Right, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Move)),
                (Action::Down, Some(Cue::Move)),
                (Action::Right, Some(Cue::Move)),
                (Action::Friend(0), Some(Cue::Move)),
                (Action::Up, Some(Cue::Edge)),
                (Action::Left, Some(Cue::Back)),
            ],
        );
        assert_eq!((app.friends.open, app.zone), (false, Zone::List));
        hear(&mut app, &[(Action::Friends, Some(Cue::Open)), (Action::Back, Some(Cue::Back))]);
        // Leaving for another screen closes it too.
        hear(&mut app, &[(Action::Friends, Some(Cue::Open)), (Action::Open(Tab::Settings), Some(Cue::Tab))]);
        assert!(!app.friends.open);
        app.act(Action::Back, &worker);
        // Without friends there is only the button that connects them.
        app.friends.sync(&Friends::default(), false);
        app.can_connect = true;
        hear(&mut app, &[(Action::Right, Some(Cue::Move)), (Action::Accept, Some(Cue::Open))]);
        assert_eq!((app.tab, app.friends.open), (Tab::Settings, false));
        assert!(app.settings.section == Section::Connections);
        // The open panel leads to the same place.
        app.settings.section = Section::General;
        app.act(Action::Open(Tab::Library), &worker);
        app.friends.sync(&people(1, 0, 0), true);
        app.act(Action::Friends, &worker);
        app.act(Action::Connect, &worker);
        assert!(!app.friends.open && app.settings.section == Section::Connections);
    }
}
