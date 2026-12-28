//! The Steam store in Deals: lists that load more games while the user scrolls.
use super::{rows::ending, *};
use onlauncher_core::meta::deals::{Pages, Shelf};
use std::time::Instant;

/// This many games after the one in focus are loaded in advance.
const AHEAD: usize = 240;
/// Lists that are kept for when the user goes back to them.
const KEPT: usize = 6;
/// Prices change, so older lists are loaded again.
const OLD: Duration = Duration::from_secs(3600);
/// With this many games left, a message says that no more come.
const NEAR: usize = 4;
/// Seconds until a failed page is requested again while the user is not near the end.
const AGAIN: f32 = 20.0;
/// Seconds the filters have to rest before the store is asked.
const REST: f32 = 0.3;

#[derive(Clone, PartialEq, Debug)]
pub enum Reach {
    /// There are more pages.
    Open,
    Asking,
    Failed(String),
    /// Nothing on many pages fitted, so the user decides whether to go on.
    Fruitless,
    Over,
}

pub struct List {
    number: u64,
    shelf: Shelf,
    filter: Filter,
    pages: Pages,
    pub games: Vec<(Deal, Label)>,
    pub reach: Reach,
    waited: f32,
    /// The user was told why no more games come.
    told: bool,
    since: Instant,
}

impl Market {
    /// The part of the store for the open row.
    pub fn shelf(&self) -> Option<Shelf> {
        match self.words.get(self.row)?.topic {
            Some(Topic::Store(shelf)) if self.search.is_none() => Some(shelf),
            _ => None,
        }
    }

    pub fn list(&self) -> Option<&List> {
        let shelf = self.shelf()?;
        self.store.iter().find(|list| list.shelf == shelf && list.filter == self.filter)
    }

    fn list_mut(&mut self) -> Option<&mut List> {
        let shelf = self.shelf()?;
        self.store.iter_mut().find(|list| list.shelf == shelf && list.filter == self.filter)
    }

    /// No filter is set.
    pub fn plain(&self) -> bool {
        self.filter.count() == 0 && self.filter.order == Order::Best
    }

    /// Games of the open row that were loaded before anything was filtered.
    pub(super) fn known(&self) -> &[(Deal, Label)] {
        let list = self
            .shelf()
            .and_then(|shelf| self.store.iter().find(|list| list.shelf == shelf && list.filter == Filter::default()));
        list.map_or(&[], |list| &list.games)
    }

    /// Starts the list for the open row unless it exists.
    pub(super) fn open_list(&mut self, country: &str) {
        self.store.retain(|list| list.since.elapsed() < OLD);
        let Some(shelf) = self.shelf().filter(|_| self.list().is_none()) else { return };
        self.turns += 1;
        // Games the user has are hidden, but not in the list of the whole store.
        let hide = self.plain() && !matches!(shelf, Shelf::All | Shelf::New | Shelf::Coming);
        let filter = Filter { hide_owned: hide || self.filter.hide_owned, ..self.filter.clone() };
        self.store.push(List {
            number: self.turns,
            shelf,
            filter: self.filter.clone(),
            pages: Pages::new(shelf, filter, self.context.mine.clone(), country),
            games: vec![],
            reach: Reach::Open,
            waited: 0.0,
            told: false,
            since: Instant::now(),
        });
        if self.store.len() > KEPT {
            self.store.remove(0);
        }
    }

    /// The running request will not be answered any more.
    pub fn give_up(&mut self, reason: &str) {
        self.asking = false;
        for list in self.store.iter_mut().filter(|list| list.reach == Reach::Asking) {
            list.reach = Reach::Failed(reason.into());
        }
    }

    /// The list has no games yet.
    pub(super) fn list_waits(&self) -> bool {
        self.list().is_some_and(|list| list.games.is_empty() && matches!(list.reach, Reach::Open | Reach::Asking))
    }

    /// Requests a failed page again, or more pages after many without a match. False when there is no need.
    pub(super) fn go_on(&mut self) -> bool {
        let Some(list) = self.list_mut().filter(|list| matches!(list.reach, Reach::Failed(_) | Reach::Fruitless))
        else {
            return false;
        };
        (list.reach, list.waited, list.told) = (Reach::Open, REST, false);
        true
    }

    /// The number of games in the store, unless a filter is on that the store does not know.
    pub fn total(&self) -> Option<String> {
        let filter = &self.filter;
        if filter.linux || filter.hide_owned || filter.least_rating.is_some() {
            return None;
        }
        let total = self.list()?.pages.total()?;
        Some(crate::state::more::grouped(total.try_into().ok()?))
    }

    /// The text below the last game, and the label of the button there.
    pub fn end(&self) -> Option<(String, &'static str)> {
        Some(match &self.list()?.reach {
            Reach::Open | Reach::Asking => ("Loading more games…".into(), ""),
            Reach::Failed(reason) => (reason.clone(), WayOut::Again.word()),
            Reach::Fruitless => ("None of the next games fit your filters.".into(), WayOut::Further.word()),
            Reach::Over => ("That is all.".into(), ""),
        })
    }
}

/// A game as the store shows it, even without a price.
fn stocked(item: &Item, shelf: Shelf) -> (Deal, Label) {
    let deal = item.listed();
    let mut label = if shelf == Shelf::Ending { ending(&deal, now()) } else { Label::default() };
    if item.price.is_none() {
        label.price = Some(match item.facts.released.filter(|_| item.coming) {
            Some(day) => format!("Out {}", deals::day(day)),
            None if item.coming => "Not out yet".into(),
            None if item.free => "Free to play".into(),
            None => "No price here".into(),
        });
    }
    (deal, label)
}

impl App {
    /// Requests the next games in time, one page at a time.
    pub(super) fn update_store(&mut self, dt: f32, worker: &Worker) {
        self.tell_end();
        let left = self.sale().len().saturating_sub(self.deal);
        let (plain, asking) = (self.market.plain(), self.market.asking);
        let Some(list) = self.market.list_mut() else { return };
        list.waited += dt;
        if matches!(list.reach, Reach::Failed(_)) && left > AHEAD / 4 && list.waited > AGAIN {
            list.reach = Reach::Open;
        }
        let rests = plain || !list.games.is_empty() || list.waited >= REST;
        // While only known games are shown, the list itself is still empty.
        if asking || !rests || list.reach != Reach::Open || left > AHEAD && (plain || !list.games.is_empty()) {
            return;
        }
        list.reach = Reach::Asking;
        let (number, mut pages) = (list.number, Box::new(list.pages.clone()));
        self.market.asking = true;
        worker.run(move || {
            let answer = pages.more();
            Msg::Market(News::Page(number, pages, answer))
        });
    }

    /// The grid shows this below the last cover, but the row of cards has no room for it.
    fn tell_end(&mut self) {
        let how = match self.market.list().map(|list| &list.reach) {
            Some(Reach::Failed(_)) => "Go right at the end to try again.",
            Some(Reach::Fruitless) => "Go right at the end to look further.",
            _ => return,
        };
        let near = !self.sale().is_empty() && self.sale().len() - self.deal <= NEAR;
        if !near || self.market.covers() {
            return;
        }
        let Some((words, _)) = self.market.end() else { return };
        let Some(list) = self.market.list_mut().filter(|list| !list.told) else { return };
        list.told = true;
        self.say(format!("{words} {how}"));
    }

    pub(super) fn receive_page(&mut self, number: u64, pages: Pages, answer: Result<Vec<Item>, String>) {
        self.market.asking = false;
        let open = self.market.list().is_some_and(|list| list.number == number);
        let Some(list) = self.market.store.iter_mut().find(|list| list.number == number) else { return };
        let first = list.games.is_empty();
        list.reach = match &answer {
            Err(reason) => Reach::Failed(reason.clone()),
            Ok(_) if pages.is_over() => Reach::Over,
            Ok(_) if pages.found_nothing() => Reach::Fruitless,
            Ok(_) => Reach::Open,
        };
        (list.pages, list.waited) = (pages, 0.0);
        let new: Vec<_> = answer.unwrap_or_default().iter().map(|item| stocked(item, list.shelf)).collect();
        list.games.extend(new.iter().cloned());
        if !open {
            return;
        }
        match &mut self.market.shown {
            // Sorting everything again would take longer with every page.
            Some(shown) if !first => new.into_iter().for_each(|(deal, label)| shown.add(deal, label)),
            _ => self.sort_market(false),
        }
        self.market.reattach_pictures();
        self.touch();
    }

    /// The number of games that fit the filters.
    pub fn market_count(&self) -> String {
        let count = self.sale().len();
        match self.market.list().map(|list| &list.reach) {
            None | Some(Reach::Over) if count == 1 => "1 game".into(),
            None | Some(Reach::Over) => format!("{count} games"),
            Some(_) => {
                self.market.total().map_or_else(|| format!("More than {count} games"), |total| format!("{total} games"))
            }
        }
    }

    /// At the last game, more may be loaded.
    pub(super) fn go_on(&mut self) {
        if self.market.go_on() {
            self.cue = Some(Cue::Choose);
            self.touch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::{StoreFacts, meta::deals::Price};

    fn game(id: u32) -> Item {
        let price = Price { now: Money::new(500, "EUR"), normal: Money::new(1000, "EUR"), percent: 50, ends: None };
        Item {
            id,
            title: format!("Game {id}"),
            price: Some(price),
            facts: StoreFacts { reviews: 100, ..StoreFacts::default() },
            ..Item::default()
        }
    }

    fn shop() -> App {
        let mut app = App { tab: Tab::Deals, config: Default::default(), ..App::default() };
        app.shop.wishes = Some(Default::default());
        app.receive(Msg::Deals(Ok(vec![game(1).deal().unwrap(), game(2).deal().unwrap()])));
        app
    }

    fn answer(app: &mut App, answer: Result<Vec<Item>, String>) {
        let list = app.market.list().unwrap();
        let (number, pages) = (list.number, list.pages.clone());
        app.receive_page(number, pages, answer);
    }

    fn ids(app: &App) -> Vec<u32> {
        app.sale().iter().filter_map(|deal| deal.steam_appid).collect()
    }

    #[test]
    fn a_list_goes_on_where_the_first_deals_end() {
        let mut app = shop();
        app.act(Action::Right, &Worker::default());
        answer(&mut app, Ok(vec![game(2), game(3)]));
        answer(&mut app, Ok(vec![game(3), game(4)]));
        // Nothing appears twice, and the focus stays in place.
        assert_eq!((ids(&app), app.deal), (vec![1, 2, 3, 4], 1));
        // They are still there after sorting again, and after a look at another list.
        app.sort_market(false);
        app.act(Action::PageStep(1), &Worker::default());
        assert!(ids(&app).is_empty() && app.market.covers());
        app.act(Action::PageStep(-1), &Worker::default());
        assert_eq!(ids(&app), [1, 2, 3, 4]);
    }

    #[test]
    fn a_page_that_failed_is_asked_for_again() {
        let mut app = shop();
        answer(&mut app, Err("No net.".into()));
        assert_eq!((app.market.end(), ids(&app).len()), (Some(("No net.".into(), "Try again")), 2));
        app.tell_end();
        assert!(app.market.list().unwrap().told);
        app.act(Action::Right, &Worker::default());
        assert_eq!(app.market.list().unwrap().reach, Reach::Failed("No net.".into()));
        app.act(Action::Right, &Worker::default());
        assert_eq!(app.market.list().unwrap().reach, Reach::Open);
        app.crashed();
        assert!(!app.market.asking);
    }

    #[test]
    fn filters_are_for_the_whole_store() {
        let mut app = shop();
        answer(&mut app, Ok(vec![game(3)]));
        app.market.filter.order = Order::Price;
        app.sort_market(true);
        // Known games are shown until the store answers.
        assert_eq!(ids(&app), [1, 2, 3]);
        answer(&mut app, Ok(vec![game(7), game(2)]));
        assert_eq!(ids(&app), [7, 2]);
        app.market.filter = Filter::default();
        app.sort_market(true);
        assert_eq!(ids(&app), [1, 2, 3]);
    }

    #[test]
    fn games_without_a_price_say_why() {
        let says = |item: Item| stocked(&item, Shelf::All).1.price;
        let bare = || Item { price: None, ..game(1) };
        assert_eq!(says(game(1)), None);
        assert_eq!(says(Item { free: true, ..bare() }).as_deref(), Some("Free to play"));
        assert_eq!(says(Item { coming: true, ..bare() }).as_deref(), Some("Not out yet"));
        assert_eq!(says(bare()).as_deref(), Some("No price here"));
    }
}
