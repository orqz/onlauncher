//! The year in review: a few pages with the games' own art, and a picture to keep. Drawn by `views::review`.
use crate::{
    sound::Cue,
    state::{Action, App},
    words::name,
};
use onlauncher_core::history::{Date, Year};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Hours,
    Most,
    Longest,
    Finished,
    Stars,
    Picture,
}

/// Where the picture is on its way to a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Save {
    No,
    Wanted,
    Busy,
}

pub struct Review {
    pub year: Year,
    /// Only those that have something to tell.
    pub pages: Vec<Page>,
    pub at: usize,
    /// The game behind each page, as an index into `App::games`. Empty when none of them is in the library.
    pub art: Vec<usize>,
    /// The way the last page went, to the right or to the left.
    pub way: f32,
    /// The button was pressed without a pointer.
    pub tap: bool,
    pub save: Save,
    /// Goes up when the year or its art changed.
    pub revision: u32,
}

impl Review {
    pub fn page(&self) -> Page {
        self.pages.get(self.at).copied().unwrap_or(Page::Hours)
    }
}

fn pages(year: &Year) -> Vec<Page> {
    let told = [
        (Page::Hours, true),
        (Page::Most, !year.games.is_empty()),
        (Page::Longest, year.longest.is_some()),
        (Page::Finished, !year.finished.is_empty()),
        (Page::Stars, !year.rated.is_empty()),
        (Page::Picture, true),
    ];
    told.into_iter().filter(|(_, told)| *told).map(|(page, _)| page).collect()
}

impl App {
    /// The year that can be looked back on now, if there is enough to tell.
    pub fn year_to_review(&self) -> Option<i32> {
        let today = Date::playing();
        let year = Year::due(today)?;
        Year::new(&self.history, &self.config, year, today).is_enough().then_some(year)
    }

    pub fn open_review(&mut self) {
        let Some(year) = self.you.year.filter(|_| self.review.is_none()) else { return };
        let year = Year::new(&self.history, &self.config, year, Date::playing());
        let pages = pages(&year);
        self.review =
            Some(Review { year, pages, at: 0, art: vec![], way: 1.0, tap: false, save: Save::No, revision: 0 });
        self.place_review();
        self.menu = false;
        self.settle = 0.0;
        self.cue = Some(Cue::Open);
    }

    /// Counts again, after the games or the hours changed.
    pub fn refill_review(&mut self) {
        let Some(review) = &mut self.review else { return };
        let (page, now) = (review.page(), Year::new(&self.history, &self.config, review.year.year, Date::playing()));
        review.pages = pages(&now);
        if review.year != now {
            review.year = now;
            review.revision += 1;
        }
        review.at = review.pages.iter().position(|other| *other == page).unwrap_or(0);
        self.place_review();
    }

    fn place_review(&mut self) {
        let Some(review) = &self.review else { return };
        let year = &review.year;
        let place = |id: &str| self.games.iter().position(|game| game.id == id);
        let most = year.games.iter().find_map(|total| place(&total.id));
        let art = review.pages.iter().map(|page| {
            let own = match page {
                Page::Hours | Page::Most | Page::Picture => None,
                Page::Longest => year.longest.as_ref().and_then(|longest| place(&longest.id)),
                Page::Finished => year.finished.iter().find_map(|(id, _)| place(id)),
                Page::Stars => year.rated.iter().find_map(|(id, _)| place(id)),
            };
            own.or(most)
        });
        // Without the most played one, a page may have nothing behind it. Then none has.
        let art = art.collect::<Option<Vec<_>>>().unwrap_or_default();
        if let Some(review) = self.review.as_mut().filter(|review| review.art != art) {
            review.art = art;
            review.revision += 1;
        }
    }

    pub fn act_review(&mut self, action: Action) {
        let Some(review) = &mut self.review else { return };
        let last = review.pages.len().saturating_sub(1);
        let to = match action {
            Action::Back | Action::You => {
                self.review = None;
                self.settle = 0.0;
                self.cue = Some(Cue::Back);
                return;
            }
            Action::Accept if review.at == last => {
                review.tap = true;
                if review.save == Save::No {
                    review.save = Save::Wanted;
                }
                self.cue = Some(Cue::Choose);
                return;
            }
            Action::Accept | Action::Right | Action::Down => (review.at + 1).min(last),
            Action::PageStep(step) | Action::TabStep(step) => review.at.saturating_add_signed(step as isize).min(last),
            Action::Left | Action::Up => review.at.saturating_sub(1),
            Action::Turn(page) => page.min(last),
            _ => return,
        };
        if to == review.at {
            self.cue = Some(Cue::Edge);
            return;
        }
        review.way = if to > review.at { 1.0 } else { -1.0 };
        // All of the art is loaded already, so it doesn't wait for a rest like that of a long list.
        review.at = to;
        self.cue = Some(Cue::Move);
    }

    pub fn hear_saved(&mut self, saved: Result<PathBuf, String>) {
        if let Some(review) = &mut self.review {
            review.save = Save::No;
        }
        match saved {
            Ok(path) => self.say(format!("Saved in {}", name(&path.display().to_string()))),
            Err(error) => self.fail(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Tab,
        worker::{Msg, Worker},
        you::{Part, tests::app},
    };
    use onlauncher_core::{
        Rating, Shelf,
        history::{History, Part as Piece, PlaySession},
    };

    /// Three evenings of this December, whatever day it is now.
    pub fn played(app: &mut App) {
        let now = crate::stock::now();
        let evening = |id: &str, ago: u64, hours: u64| PlaySession {
            id: id.into(),
            title: id.into(),
            parts: vec![Piece { start: now - ago * 86_400 - hours * 3600, seconds: hours * 3600 }],
        };
        app.receive(Msg::History(History::of([
            evening("a", 0, 3),
            evening("b", 1, 4),
            evening("a", 2, 2),
            evening("gone", 3, 1),
        ])));
        let games = app.games.clone();
        app.receive(Msg::Library(games));
        let today = Date::playing();
        app.you.year = Some(today.year);
    }

    #[test]
    fn pages_turn_both_ways_and_stop_at_the_ends() {
        let worker = Worker::default();
        let mut app = app();
        played(&mut app);
        app.config.finished.clear();
        app.config.opinions.clear();
        app.open_you();
        app.you.year = Some(Date::playing().year);
        app.act(Action::Review, &worker);
        let turn = |app: &mut App, action| {
            app.act(action, &worker);
            app.review.as_ref().map(|review| (review.at, review.way))
        };
        assert_eq!(
            app.review.as_ref().map(|review| review.pages.clone()),
            Some(vec![Page::Hours, Page::Most, Page::Longest, Page::Picture])
        );
        assert_eq!(turn(&mut app, Action::Left), Some((0, 1.0)));
        assert_eq!(turn(&mut app, Action::Accept), Some((1, 1.0)));
        assert_eq!(turn(&mut app, Action::TabStep(1)), Some((2, 1.0)));
        assert_eq!(turn(&mut app, Action::Left), Some((1, -1.0)));
        assert_eq!(turn(&mut app, Action::Turn(9)), Some((3, 1.0)));
        assert_eq!(turn(&mut app, Action::Right), Some((3, 1.0)));
        assert_eq!(app.review.as_ref().map(|review| review.save), Some(Save::No));
        turn(&mut app, Action::Accept);
        assert_eq!(app.review.as_ref().map(|review| review.save), Some(Save::Wanted));
        assert_eq!(turn(&mut app, Action::Back), None);
        assert_eq!(app.tab, Tab::You);
    }

    #[test]
    fn it_survives_games_that_are_gone() {
        let mut app = app();
        played(&mut app);
        app.config.put_on("d", Shelf::Finished, crate::stock::now());
        app.config.rate("d", Rating::from_halves(9));
        app.open_you();
        app.you.year = Some(Date::playing().year);
        app.open_review();
        assert_eq!(app.review.as_ref().map(|review| review.art.len() == review.pages.len()), Some(true));
        app.receive(Msg::Library(vec![]));
        assert!(app.game().is_none());
        assert_eq!(app.review.as_ref().map(|review| review.art.len()), Some(0));
    }

    #[test]
    fn only_a_change_is_drawn_again() {
        let mut app = app();
        played(&mut app);
        app.open_you();
        app.you.year = Some(Date::playing().year);
        app.open_review();
        let revision = |app: &App| app.review.as_ref().map(|review| review.revision);
        let first = revision(&app);
        app.refill_review();
        assert_eq!(revision(&app), first);
        app.config.rate("b", Rating::from_halves(3));
        app.refill_review();
        assert!(revision(&app) > first);
        let second = revision(&app);
        app.receive(Msg::Library(vec![]));
        assert!(revision(&app) > second, "the art is gone");
    }

    #[test]
    fn the_button_is_right_of_the_views() {
        let worker = Worker::default();
        let mut app = app();
        app.open_you();
        app.act(Action::Up, &worker);
        for _ in 0..6 {
            app.act(Action::Right, &worker);
        }
        assert_eq!(app.you.part, Part::Bar);
        app.you.year = Some(2026);
        app.act(Action::Right, &worker);
        assert_eq!(app.you.part, Part::Year);
        app.act(Action::Left, &worker);
        assert_eq!(app.you.part, Part::Bar);
    }
}
