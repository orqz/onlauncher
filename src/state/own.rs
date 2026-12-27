//! The user's own pictures of a game, between their stars and the news. No drawing here.
use super::{Action, App, Strip, page::step};
use crate::{
    sound::Cue,
    worker::{Msg, Worker},
};
use onlauncher_core::{
    Game,
    library::{self, OwnShot},
};

#[derive(Default)]
pub struct Own {
    /// The game they are of.
    game: String,
    asked: bool,
    shots: Vec<OwnShot>,
    /// All there are, also those that are not in the list.
    pub count: usize,
    /// The picture to go back to from below.
    pub at: usize,
}

impl Own {
    pub fn ask_again(&mut self) {
        self.asked = false;
    }
}

impl App {
    /// Newest first.
    pub fn own_shots(&self) -> &[OwnShot] {
        let own = &self.page.own;
        if self.game().is_some_and(|game| game.id == own.game) { &own.shots } else { &[] }
    }

    /// The pictures, then the button for their folder. Nothing without a picture.
    pub(super) fn own_places(&self) -> usize {
        let count = self.own_shots().len();
        if count > 0 { count + 1 } else { 0 }
    }

    /// The button for the folder has the focus, not a picture.
    pub fn at_own_folder(&self) -> bool {
        self.strip == Strip::Pictures && self.focus >= self.own_shots().len()
    }

    /// True when that was all there is to do.
    pub(super) fn act_pictures(&mut self, action: Action) -> bool {
        let count = self.own_shots().len();
        if self.at_own_folder() {
            if action == Action::Up {
                self.focus = self.page.own.at.min(count.saturating_sub(1));
            }
            return action == Action::Up;
        }
        self.page.own.at = self.focus;
        match step(self.focus, count, action) {
            Some(next) => (self.focus, self.page.own.at) = (next, next),
            None if action == Action::Down => self.focus = count,
            None => return false,
        }
        true
    }

    pub(super) fn choose_picture(&mut self) {
        if !self.at_own_folder() {
            self.viewing = true;
            return;
        }
        if self.asks_code() {
            return;
        }
        let shot = self.own_shots().get(self.page.own.at).or(self.own_shots().first());
        match shot.and_then(|shot| shot.path.parent()).map(library::open_folder) {
            Some(Ok(())) => self.cue = Some(Cue::Choose),
            Some(Err(problem)) => self.fail(problem),
            None => {}
        }
    }

    pub(super) fn fetch_pictures_of(&mut self, game: &Game, worker: &Worker) {
        let own = &mut self.page.own;
        // Steam's folders are left alone while a game runs. They are looked at once it is over.
        if own.asked && own.game == game.id || self.playing.is_some() {
            return;
        }
        if own.game != game.id {
            *own = Own { game: game.id.clone(), ..Own::default() };
        }
        own.asked = true;
        let (id, game) = (game.id.clone(), self.stock.entries.to_start(game, &self.config).clone());
        worker.run(move || {
            let (shots, count) = library::own_shots(&game);
            Msg::Own(id, shots, count)
        });
    }

    pub(super) fn learn_own(&mut self, id: String, shots: Vec<OwnShot>, count: usize) {
        if self.page.own.game != id {
            return;
        }
        let here = self.strip == Strip::Pictures && self.game().is_some_and(|game| game.id == id);
        let folder = self.at_own_folder();
        let find = |at: usize| {
            shots.iter().position(|shot| self.page.own.shots.get(at).is_some_and(|old| old.path == shot.path))
        };
        // New ones come first, and the focus stays on what it is on.
        let (focus, at) = (find(self.focus).unwrap_or(0), find(self.page.own.at).unwrap_or(0));
        let left = shots.len();
        let own = &mut self.page.own;
        (own.shots, own.count, own.at) = (shots, count, at);
        if here && left == 0 {
            (self.strip, self.focus, self.viewing) = (Strip::Yours, 0, false);
        } else if here {
            self.focus = if folder { left } else { focus };
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::state::{more_tests, yours_tests};
    use onlauncher_core::achievements::Achievements;

    pub fn shots(range: std::ops::Range<u32>) -> Vec<OwnShot> {
        range.rev().map(|at| OwnShot { path: format!("/none/{at}.jpg").into(), day: None }).collect()
    }

    /// The page with so many pictures, at the first one.
    pub fn page(count: u32) -> App {
        let mut app = yours_tests::page(Achievements::None, 0);
        app.page.own = Own { game: "steam:7".into(), asked: true, ..Own::default() };
        app.receive(Msg::Own("steam:7".into(), shots(0..count), count as usize));
        while !matches!(app.strip, Strip::Pictures | Strip::More) {
            more_tests::go(&mut app, &[Action::Down]);
        }
        app
    }

    #[test]
    fn the_folder_is_below_the_pictures() {
        use Action::{Accept, Back, Down, Right, Up};
        let mut app = page(5);
        assert_eq!((app.strip, app.focus), (Strip::Pictures, 0));
        more_tests::go(&mut app, &[Right, Down, Down]);
        assert!(app.at_own_folder() && !app.viewing);
        more_tests::go(&mut app, &[Up]);
        assert_eq!(app.focus, 2);
        // Looking at one never ends up on the folder.
        more_tests::go(&mut app, &[Accept, Right, Right, Right, Right]);
        assert!(app.viewing && app.focus == 4);
        more_tests::go(&mut app, &[Back]);
        assert!(!app.viewing && app.page_open && app.strip == Strip::Pictures);
        more_tests::go(&mut app, &[Down, Down]);
        assert_eq!(app.strip, Strip::More);
        more_tests::go(&mut app, &[Up]);
        assert_eq!((app.strip, app.focus), (Strip::Pictures, 4));
    }

    #[test]
    fn without_pictures_there_is_no_such_part() {
        assert_eq!(page(0).strip, Strip::More);
        let mut app = page(3);
        app.receive(Msg::Own("steam:7".into(), vec![], 0));
        assert_eq!(app.strip, Strip::Yours);
    }

    #[test]
    fn nothing_is_read_while_a_game_runs() {
        let (mut app, worker) = (page(3), Worker::default());
        let game = app.game().unwrap().clone();
        app.page.own.ask_again();
        app.playing = Some("other".into());
        app.fetch_pictures_of(&game, &worker);
        assert!(!app.page.own.asked && app.own_shots().len() == 3);
        app.playing = None;
        app.fetch_pictures_of(&game, &worker);
        assert!(app.page.own.asked);
    }

    #[test]
    fn a_new_picture_leaves_the_focus_alone() {
        let mut app = page(3);
        more_tests::go(&mut app, &[Action::Right, Action::Accept]);
        app.receive(Msg::Own("steam:7".into(), shots(0..5), 5));
        assert_eq!((app.focus, app.viewing), (3, true));
        app.receive(Msg::Own("steam:8".into(), vec![], 0));
        assert_eq!(app.own_shots().len(), 5);
    }
}
