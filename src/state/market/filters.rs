//! The filters in Deals and their panel.
use super::*;
use onlauncher_core::meta::deals::GENRES;

/// A line in the filter panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Price,
    Saving,
    Rating,
    Genre,
    /// Only for a search, as the rows are from one store.
    Store,
    Linux,
    Controller,
    /// Hides music, videos and add-ons.
    Games,
    Owned,
    Order,
    /// Opens a random good one of the results.
    Surprise,
    Clear,
}

/// The control in a line.
pub enum Look {
    /// Position from 0 to 1.
    Slider(f32),
    Switch(bool),
    List,
    Button,
}

const LINES: [Line; 12] = [
    Line::Price,
    Line::Saving,
    Line::Rating,
    Line::Genre,
    Line::Store,
    Line::Linux,
    Line::Controller,
    Line::Games,
    Line::Owned,
    Line::Order,
    Line::Surprise,
    Line::Clear,
];

const ORDERS: [(Order, &str); 6] = [
    (Order::Best, "Best first"),
    (Order::Price, "Lowest price"),
    (Order::Saving, "Biggest saving"),
    (Order::Rating, "Best rated"),
    (Order::Newest, "Newest"),
    (Order::EndingSoon, "Ending soon"),
];

/// The highest value and the step: whole units of the currency, percent, and points.
const PRICES: (u64, u64) = (60, 5);

const SAVINGS: (u32, u32) = (90, 10);

const RATINGS: (u32, u32, u32) = (50, 95, 5);

impl Market {
    pub fn lines(&self) -> Vec<Line> {
        let several = self.stores().len() > 1;
        let has = |line: &Line| match line {
            Line::Linux => cfg!(target_os = "linux"),
            Line::Store => several,
            _ => true,
        };
        LINES.into_iter().filter(has).collect()
    }

    /// Every store with an offer in the search results.
    pub(super) fn stores(&self) -> Vec<String> {
        let found = self.search.iter().filter_map(|search| search.found.as_ref()?.as_ref().ok()).flatten();
        let names: BTreeSet<&String> =
            found.flat_map(|found| found.local.iter().chain(&found.abroad)).map(|deal| &deal.store).collect();
        names.into_iter().cloned().collect()
    }

    pub fn look(&self, line: Line) -> Look {
        let filter = &self.filter;
        match line {
            Line::Price => {
                Look::Slider(filter.most.map_or(1.0, |most| (most / 100) as f32 / (PRICES.0 + PRICES.1) as f32))
            }
            Line::Saving => Look::Slider(filter.least_saving.unwrap_or(0) as f32 / SAVINGS.0 as f32),
            Line::Rating => {
                let (least, most, step) = RATINGS;
                Look::Slider(
                    filter
                        .least_rating
                        .map_or(0.0, |rating| (rating + step - least) as f32 / (most + step - least) as f32),
                )
            }
            Line::Linux => Look::Switch(filter.linux),
            Line::Controller => Look::Switch(filter.controller),
            Line::Games => Look::Switch(filter.hide_dlc),
            Line::Owned => Look::Switch(filter.hide_owned),
            Line::Genre | Line::Store | Line::Order => Look::List,
            Line::Surprise | Line::Clear => Look::Button,
        }
    }

    /// The name of a line, and its value.
    pub fn say(&self, line: Line, currency: &str) -> (&'static str, String) {
        let filter = &self.filter;
        let any = || "Any".to_owned();
        match line {
            Line::Price => (
                "Price up to",
                filter.most.map_or_else(any, |most| {
                    let words = Money::new(most, currency).to_string();
                    words.trim_end_matches(".00").to_owned()
                }),
            ),
            Line::Saving => ("Discount", filter.least_saving.map_or_else(any, |least| format!("{least}%"))),
            Line::Rating => ("Rating", filter.least_rating.map_or_else(any, |least| least.to_string())),
            Line::Genre => {
                let name =
                    GENRES.iter().find(|(_, tag)| Some(*tag) == filter.genre).map(|(name, _)| (*name).to_owned());
                ("Genre", name.unwrap_or_else(any))
            }
            Line::Store => ("Store", filter.stores.first().cloned().unwrap_or_else(any)),
            Line::Games => ("Games only", String::new()),
            Line::Linux => ("Runs on Linux", String::new()),
            Line::Controller => ("With controller", String::new()),
            Line::Owned => ("Hide my games", String::new()),
            Line::Order => {
                ("Sort by", ORDERS.iter().find(|(order, _)| *order == filter.order).map_or("", |(_, name)| name).into())
            }
            Line::Surprise => ("Surprise me", String::new()),
            Line::Clear => ("Clear", String::new()),
        }
    }

    /// One step in a line. False at the end.
    pub(super) fn step(&mut self, line: Line, way: i32) -> bool {
        let before = self.filter.clone();
        let stores = self.stores();
        let filter = &mut self.filter;
        // Moves through a list and, if it is `round`, starts again after the end.
        let next = |at: usize, count: usize| (at as i32 + way).rem_euclid(count as i32) as usize;
        match line {
            Line::Price => {
                // "Any" comes after the highest price.
                let (most, step) = PRICES;
                let at = (filter.most.map_or(most + step, |most| most / 100) as i64 + way as i64 * step as i64)
                    .clamp(step as i64, (most + step) as i64) as u64;
                filter.most = (at <= most).then_some(at * 100);
            }
            Line::Saving => {
                let (most, step) = SAVINGS;
                let at = filter.least_saving.unwrap_or(0).saturating_add_signed(way * step as i32).min(most);
                filter.least_saving = (at > 0).then_some(at);
            }
            Line::Rating => {
                let (least, most, step) = RATINGS;
                let at = filter
                    .least_rating
                    .unwrap_or(least - step)
                    .saturating_add_signed(way * step as i32)
                    .clamp(least - step, most);
                filter.least_rating = (at >= least).then_some(at);
            }
            Line::Genre => {
                let at = GENRES.iter().position(|(_, tag)| Some(*tag) == filter.genre).map_or(0, |at| at + 1);
                filter.genre = next(at, GENRES.len() + 1).checked_sub(1).map(|at| GENRES[at].1);
            }
            Line::Order => {
                let at = ORDERS.iter().position(|(order, _)| *order == filter.order).unwrap_or(0);
                filter.order = ORDERS[next(at, ORDERS.len())].0;
            }
            Line::Linux => filter.linux = way > 0,
            Line::Controller => filter.controller = way > 0,
            Line::Store => {
                let at = stores.iter().position(|store| filter.stores.contains(store)).map_or(0, |at| at + 1);
                filter.stores =
                    next(at, stores.len() + 1).checked_sub(1).map(|at| stores[at].clone()).into_iter().collect();
            }
            Line::Games => filter.hide_dlc = way > 0,
            Line::Owned => filter.hide_owned = way > 0,
            Line::Surprise | Line::Clear => {}
        }
        self.filter != before
    }

    fn clear_line(&mut self, line: Line) {
        let filter = &mut self.filter;
        match line {
            Line::Price => filter.most = None,
            Line::Saving => filter.least_saving = None,
            Line::Rating => filter.least_rating = None,
            Line::Genre => filter.genre = None,
            Line::Linux => filter.linux = false,
            Line::Controller => filter.controller = false,
            Line::Store => filter.stores.clear(),
            Line::Games => filter.hide_dlc = false,
            Line::Owned => filter.hide_owned = false,
            Line::Order => filter.order = Order::Best,
            Line::Surprise | Line::Clear => {}
        }
    }

    pub(super) fn line(&self) -> Line {
        let lines = self.lines();
        lines[self.panel.unwrap_or(0).min(lines.len() - 1)]
    }
}

impl App {
    pub(super) fn press_panel(&mut self) {
        if self.market.wishes_open() {
            if self.market.fetching {
                return;
            }
            if let Some(profile) = self.config.steam_profile.clone() {
                self.say("Asking Steam for your wishlist");
                return self.market.profile = Some(profile);
            }
            let blank = Blank::new("Your Steam profile: its address, or your Steam ID");
            return self.write_text(blank, |app, text| app.market.profile = Some(text).filter(|text| !text.is_empty()));
        }
        if self.market.panel.take().is_some() {
            self.market.part = Part::Games;
            self.cue = Some(Cue::Back);
        } else {
            if self.market.search.is_none() && !matches!(self.market.kind(), Kind::Deals | Kind::Store) {
                self.market.row = 0;
            }
            (self.market.panel, self.market.part) = (Some(0), Part::Panel);
            self.cue = Some(Cue::Open);
        }
        self.sort_market(false);
    }

    pub(super) fn act_panel(&mut self, action: Action, worker: &Worker) {
        let (line, last) = (self.market.line(), self.market.lines().len() - 1);
        let at = self.market.panel.unwrap_or(0);
        let changed = match action {
            Action::Back => return self.press_panel(),
            Action::TabStep(way) => {
                if way > 0 && !self.sale().is_empty() {
                    self.market.part = Part::Games;
                }
                return;
            }
            Action::Up => {
                self.market.panel = Some(at.saturating_sub(1));
                return;
            }
            Action::Down => {
                self.market.panel = Some((at + 1).min(last));
                return;
            }
            // The two buttons are next to each other.
            Action::Left if line == Line::Clear => {
                self.market.panel = Some(at - 1);
                return;
            }
            Action::Right if line == Line::Surprise => {
                self.market.panel = Some(at + 1);
                return;
            }
            Action::Accept if line == Line::Surprise => return self.surprise(worker),
            Action::Left => self.market.step(line, -1),
            Action::Right => self.market.step(line, 1),
            Action::Accept => match self.market.look(line) {
                Look::Switch(on) => self.market.step(line, if on { -1 } else { 1 }),
                Look::Button => {
                    self.market.filter = Filter::default();
                    true
                }
                Look::Slider(_) | Look::List => self.market.step(line, 1),
            },
            Action::Shelf => {
                self.market.clear_line(line);
                true
            }
            Action::Trailer => {
                self.market.filter = Filter::default();
                true
            }
            _ => return,
        };
        if changed {
            if matches!(self.market.look(line), Look::Switch(_)) {
                self.cue = Some(Cue::Toggle);
            }
            self.sort_market(true);
        }
    }

    /// Opens a random good game on a good sale that fits the filters.
    fn surprise(&mut self, worker: &Worker) {
        let seed = crate::picker::seed();
        // Not the same one twice, if there is another.
        let tries =
            (0..4).filter_map(|more| deals::surprise(self.sale(), &self.market.context.mine, seed.wrapping_add(more)));
        let found: Vec<usize> = tries.collect();
        match found.iter().find(|at| **at != self.deal).or(found.first()) {
            Some(&at) => {
                self.deal = at;
                self.open_deal(false, worker);
            }
            None => self.say("No game here is both loved and at half price"),
        }
    }
}
