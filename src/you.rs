//! The You screen: hours played, the games they went to, and the shelves. Drawn by `views::you`.
//!
//! Hours for a week, month or year are those of games started here, which is all that is known day by day. What Steam
//! counted by itself is only ever shown as a total.
use crate::{
    state::{Action, App, Tab},
    worker::Worker,
};
use onlauncher_core::{
    Game, Shelf, Source,
    history::{Date, History, Period, Total, shelf_counts},
    library::owned,
};
use std::cmp::Reverse;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    Week,
    #[default]
    Month,
    Year,
    Playing,
    Backlog,
    Finished,
}

impl View {
    /// In the order of the bar.
    pub const ALL: [View; 6] = [View::Week, View::Month, View::Year, View::Playing, View::Backlog, View::Finished];

    pub fn name(self) -> &'static str {
        match self {
            View::Week => "Week",
            View::Month => "Month",
            View::Year => "Year",
            View::Playing => "Playing",
            View::Backlog => "Backlog",
            View::Finished => "Finished",
        }
    }

    pub fn period(self) -> Option<Period> {
        match self {
            View::Week => Some(Period::Week),
            View::Month => Some(Period::Month),
            View::Year => Some(Period::Year),
            _ => None,
        }
    }

    pub fn shelf(self) -> Option<Shelf> {
        match self {
            View::Playing => Some(Shelf::Playing),
            View::Backlog => Some(Shelf::Backlog),
            View::Finished => Some(Shelf::Finished),
            _ => None,
        }
    }

    pub fn place(self) -> usize {
        Self::ALL.iter().position(|view| *view == self).unwrap_or(0)
    }
}

/// What is in focus.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    Bar,
    /// The button that opens the year in review.
    Year,
    /// The bars of the chart.
    Days,
    #[default]
    Games,
    /// The faces at the right edge.
    Friends,
}

/// A game in the list or on the shelf.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// Its place in `App::games`. None when it has left the library since it was played.
    pub game: Option<usize>,
    /// Played in the time that is shown. 0 on shelves.
    pub seconds: u64,
    pub finished: Option<Date>,
}

/// One bar: a day, or a month of a year.
#[derive(Clone, PartialEq, Debug)]
pub struct Column {
    pub from: Date,
    pub games: Vec<Total>,
    pub seconds: u64,
    /// Still ahead.
    pub coming: bool,
}

impl Column {
    /// What a game has of it.
    pub fn of(&self, id: &str) -> u64 {
        self.games.iter().find(|total| total.id == id).map_or(0, |total| total.seconds)
    }
}

/// Everything about one week, month or year.
#[derive(Clone, PartialEq, Debug)]
pub struct Report {
    pub from: Date,
    pub today: Date,
    pub columns: Vec<Column>,
    /// The column that today is in.
    pub now: usize,
    pub seconds: u64,
    /// Longest first.
    pub games: Vec<Total>,
    /// The longest session that began in this time.
    pub longest: u64,
    /// On how many days anything was played.
    pub days: usize,
    /// Played in the period before, if that was counted from its first day on.
    pub before: Option<u64>,
    /// The first day that was counted, if that is in this period and not at its start.
    pub since: Option<Date>,
    /// Nothing was ever played.
    pub never: bool,
    /// Hours Steam knows of that were not played through onlauncher.
    pub steam: Option<u64>,
}

impl Report {
    pub fn new(history: &History, period: Period, today: Date) -> Self {
        let from = today.start_of(period);
        let mut columns = vec![];
        let (mut at, mut now) = (from, 0);
        while at.start_of(period) == from {
            let next = match period {
                Period::Year => at.plus(31).start_of(Period::Month),
                _ => at.plus(1),
            };
            let coming = at > today;
            let games = if coming { vec![] } else { history.most_played(at, next.plus(-1)) };
            if !coming {
                now = columns.len();
            }
            let seconds = games.iter().map(|total| total.seconds).sum();
            columns.push(Column { from: at, games, seconds, coming });
            at = next;
        }
        let games = history.most_played(from, today);
        let began = |start: u64| (from..=today).contains(&Date::of_play(start));
        let sessions = games.iter().flat_map(|total| history.sessions(&total.id));
        let longest = sessions.filter(|session| began(session.start())).map(|session| session.seconds()).max();
        let passed = (0..366i64).take_while(|ago| today.plus(-*ago) >= from).count();
        let days = history.per(Period::Day, passed, today).iter().filter(|day| day.seconds > 0).count();
        let first = history.first_day();
        let earlier = from.plus(-1).start_of(period);
        let before = first
            .filter(|first| *first <= earlier)
            .map(|_| history.most_played(earlier, from.plus(-1)).iter().map(|total| total.seconds).sum());
        Self {
            from,
            today,
            columns,
            now,
            seconds: games.iter().map(|total| total.seconds).sum(),
            games,
            longest: longest.unwrap_or(0),
            days,
            before,
            since: first.filter(|first| *first > from),
            never: first.is_none(),
            steam: None,
        }
    }

    /// The column with the most play.
    pub fn best(&self) -> Option<usize> {
        let played = self.columns.iter().enumerate().filter(|(_, column)| column.seconds > 0);
        // The first one, should there be two.
        played.min_by_key(|(_, column)| Reverse(column.seconds)).map(|(at, _)| at)
    }
}

/// What an action can change here, to tell which sound it gets.
#[derive(PartialEq)]
pub struct Spot(View, Part, usize, Option<usize>);

#[derive(Default)]
pub struct You {
    pub view: View,
    pub part: Part,
    /// None on shelves.
    pub report: Option<Report>,
    /// The column whose games are listed. None for the whole period.
    pub day: Option<usize>,
    pub items: Vec<Item>,
    pub selected: usize,
    /// The items that are in the library, as indices into `App::games`, and the selected one among them. That is past
    /// the end when the selected game is not in the library. Without any items it is the game that was played last.
    pub shown: Vec<usize>,
    pub place: usize,
    /// How many games are on each shelf, in the order of `View::ALL`.
    pub counts: [usize; 3],
    /// The year that can be looked back on.
    pub year: Option<i32>,
    /// Goes up whenever the screen opens.
    pub visits: u32,
    /// Something was pressed without a pointer.
    pub tap: bool,
    /// Where going back leads: a screen, and the game whose page was open.
    from: Option<(Tab, Option<String>)>,
}

impl You {
    pub fn is_shelf(&self) -> bool {
        self.view.shelf().is_some()
    }

    pub fn item(&self) -> Option<&Item> {
        self.items.get(self.selected)
    }

    pub fn spot(&self) -> Spot {
        Spot(self.view, self.part, self.selected, self.day)
    }

    fn select(&mut self, at: usize) {
        self.selected = at.min(self.items.len().saturating_sub(1));
        self.place = match self.item().map(|item| item.game) {
            Some(game) => self.shown.iter().position(|&at| Some(at) == game).unwrap_or(self.shown.len()),
            None => 0,
        };
    }
}

impl App {
    /// Opens the screen, or goes back to where it was opened.
    pub fn open_you(&mut self) {
        let page = self.game().filter(|_| self.page_open).map(|game| game.id.clone());
        // On a page that was opened from here, the way back is known already.
        if self.tab != Tab::You {
            self.you.from = Some((self.tab, page));
        }
        self.close_friends();
        self.options = None;
        (self.picker, self.review) = (None, None);
        self.settings.leave();
        (self.tab, self.menu, self.page_open, self.viewing) = (Tab::You, false, false, false);
        (self.you.part, self.you.day, self.you.selected) = (Part::Games, None, 0);
        self.you.visits += 1;
        self.you.items.clear();
        self.fill_you();
        self.settle = 0.0;
    }

    fn leave_you(&mut self) {
        let (tab, page) = self.you.from.take().unwrap_or((Tab::Library, None));
        self.tab = tab;
        self.settle = 0.0;
        // Unless that game is gone, or another one is selected by now.
        self.page_open = page.is_some() && self.game().map(|game| &game.id) == page.as_ref();
    }

    /// Counts everything again. The selection stays on its game.
    pub fn fill_you(&mut self) {
        if self.tab != Tab::You {
            return;
        }
        let counts = shelf_counts(&self.games, &self.config);
        let count =
            |view: View| counts.iter().find(|(shelf, _)| Some(*shelf) == view.shelf()).map_or(0, |(_, count)| *count);
        self.you.counts = [View::Playing, View::Backlog, View::Finished].map(count);
        self.you.year = self.year_to_review();
        if self.you.part == Part::Year && self.you.year.is_none() {
            self.you.part = Part::Games;
        }
        self.you.report = self.you.view.period().map(|period| {
            let report = Report::new(&self.history, period, Date::playing());
            Report { steam: self.steam_before(), ..report }
        });
        let columns = self.you.report.as_ref().map_or(0, |report| report.now + 1);
        self.you.day = self.you.day.filter(|day| *day < columns);
        let keep = self.you.item().map(|item| item.id.clone());
        self.list_you(keep);
    }

    /// Whole hours. None without a Steam key, as the total would have gaps then.
    fn steam_before(&self) -> Option<u64> {
        if !owned::steam_ready(&self.config) {
            return None;
        }
        let games = self.games.iter().filter(|game| game.source == Source::Steam);
        let minutes =
            games.map(|game| u64::from(game.playtime.unwrap_or(0)).saturating_sub(self.history.seconds(&game.id) / 60));
        Some(minutes.sum::<u64>() / 60).filter(|hours| *hours > 0)
    }

    /// Decides which games are listed. The selection goes to `keep` if it is among them.
    fn list_you(&mut self, keep: Option<String>) {
        let mut items = match (&self.you.report, self.you.view.shelf()) {
            (Some(report), _) => {
                let totals = match self.you.day.and_then(|day| report.columns.get(day)) {
                    Some(column) => &column.games,
                    None => &report.games,
                };
                totals.iter().map(|total| self.item_of(total)).collect()
            }
            (None, Some(shelf)) => self.on_shelf(shelf),
            (None, None) => vec![],
        };
        let mut place = items.iter().position(|item| Some(&item.id) == keep.as_ref());
        if self.page_open {
            // An open page keeps its game, even when that is on another shelf now.
            let open = self.games.iter().position(|game| Some(&game.id) == keep.as_ref());
            if let (Some(at), None) = (open, place) {
                let spot = self.you.selected.min(items.len());
                items.insert(spot, self.shelved(at, None));
                place = Some(spot);
            }
            self.page_open = open.is_some();
            self.viewing &= self.page_open;
        }
        let shelf = self.you.is_shelf();
        self.you.shown = items.iter().filter_map(|item| item.game).collect();
        if items.is_empty() {
            // Only its art is shown. `select` finds no item, so nothing can be done with it.
            let played = (0..self.games.len()).filter(|&at| self.games[at].last_played.is_some());
            self.you.shown.extend(played.max_by_key(|&at| self.games[at].last_played));
        }
        self.you.items = items;
        // The next game moves up when one leaves its shelf.
        let other = if shelf && keep.is_some() { self.you.selected } else { 0 };
        self.you.select(place.unwrap_or(other));
        if self.you.item().map(|item| &item.id) != keep.as_ref() {
            self.settle = 0.0;
        }
        self.touch();
    }

    fn item_of(&self, total: &Total) -> Item {
        let game = self.games.iter().position(|game| game.id == total.id);
        let title = game.map_or(&total.title, |at| &self.games[at].title);
        // Titles are missing in the oldest lines at most.
        let title = if title.is_empty() { &total.id } else { title };
        Item { id: total.id.clone(), title: title.clone(), game, seconds: total.seconds, finished: None }
    }

    fn shelved(&self, at: usize, finished: Option<Date>) -> Item {
        let game = &self.games[at];
        Item { id: game.id.clone(), title: game.title.clone(), game: Some(at), seconds: 0, finished }
    }

    fn on_shelf(&self, shelf: Shelf) -> Vec<Item> {
        let mut found: Vec<usize> = (0..self.games.len()).filter(|&at| self.shelf(&self.games[at]) == shelf).collect();
        let finished = |game: &Game| self.config.finished_on(&game.id);
        found.sort_by_cached_key(|&at| self.games[at].title.to_lowercase());
        match shelf {
            // What has no date comes last.
            Shelf::Finished => found.sort_by_key(|&at| Reverse(finished(&self.games[at]))),
            Shelf::Playing => found.sort_by_key(|&at| Reverse(self.games[at].last_played)),
            _ => {}
        }
        found.into_iter().map(|at| self.shelved(at, finished(&self.games[at]).map(Date::of))).collect()
    }

    fn show_view(&mut self, view: View) {
        if view != self.you.view {
            (self.you.view, self.you.day, self.you.selected) = (view, None, 0);
            self.you.items.clear();
            if self.you.part == Part::Days {
                self.you.part = Part::Games;
            }
            self.fill_you();
            self.settle = 0.0;
        }
    }

    fn step_view(&mut self, step: isize) {
        let next = self.you.view.place().saturating_add_signed(step).min(View::ALL.len() - 1);
        self.show_view(View::ALL[next]);
    }

    /// Lists the games of one day, or of the whole period.
    fn walk(&mut self, day: Option<usize>) {
        self.you.part = if day.is_some() { Part::Days } else { Part::Games };
        if day != self.you.day {
            self.you.day = day;
            let keep = self.you.item().map(|item| item.id.clone());
            self.list_you(keep);
        }
    }

    pub fn act_you(&mut self, action: Action, worker: &Worker) {
        let last = self.you.items.len().saturating_sub(1);
        let (at, shelf) = (self.you.selected, self.you.is_shelf());
        let now = self.you.report.as_ref().map(|report| report.now);
        let day = self.you.day.or(now).unwrap_or(0);
        let mut to = at;
        match (action, self.you.part) {
            (Action::You, _) => return self.leave_you(),
            (Action::Review, _) | (Action::Accept, Part::Year) => return self.open_review(),
            (Action::Filter(index), _) => {
                if let Some(view) = View::ALL.get(index) {
                    self.show_view(*view);
                }
                return;
            }
            (Action::PageStep(step), _) => return self.step_view(step as isize),
            (Action::Day(index), _) if now.is_some_and(|now| index <= now) => return self.walk(Some(index)),
            (Action::Pick(index), part) if index != at || part != Part::Games => {
                self.you.part = Part::Games;
                to = index;
            }
            (Action::Friends, _) | (Action::Accept, Part::Friends) => {
                self.open_tab(Tab::Library, worker);
                return self.open_friends();
            }
            (Action::Shelf | Action::Play, _) if self.you.item().is_none_or(|item| item.game.is_none()) => {}
            (Action::Shelf, _) => return self.cycle_shelf(),
            (Action::Play, _) if self.game().is_some() => return self.play(worker),

            (Action::Left, Part::Bar) if self.you.view.place() == 0 => self.menu = true,
            (Action::Left, Part::Bar) => return self.step_view(-1),
            (Action::Right, Part::Bar)
                if self.you.view == View::ALL[View::ALL.len() - 1] && self.you.year.is_some() =>
            {
                self.you.part = Part::Year
            }
            (Action::Right, Part::Bar) => return self.step_view(1),
            (Action::Left, Part::Year) => self.you.part = Part::Bar,
            (Action::Down | Action::Back, Part::Year) => self.you.part = Part::Games,
            (Action::Down | Action::Accept | Action::Back, Part::Bar) => self.you.part = Part::Games,

            (Action::Left, Part::Days) if day == 0 => self.menu = true,
            (Action::Left, Part::Days) => return self.walk(Some(day - 1)),
            (Action::Right, Part::Days) => return self.walk(Some(day + 1).filter(|next| Some(*next) <= now)),
            (Action::Back, Part::Days) => return self.walk(None),
            (Action::Up, Part::Days) => self.you.part = Part::Bar,
            (Action::Accept, Part::Days) if !self.you.items.is_empty() => self.you.part = Part::Games,

            (Action::Left | Action::Back, Part::Friends) => self.you.part = Part::Games,

            // From the games of one day back to that day.
            (Action::Back, Part::Games) if self.you.day.is_some() => self.you.part = Part::Days,
            (Action::Back, Part::Games) => return self.leave_you(),
            (Action::Left, Part::Games) if shelf && at == 0 => self.menu = true,
            (Action::Left, Part::Games) if shelf => to = at - 1,
            (Action::Left, Part::Games) => return self.walk(Some(day)),
            (Action::Right, Part::Games) if shelf && at < last => to = at + 1,
            (Action::Right, Part::Games) if self.friends.ready => self.you.part = Part::Friends,
            (Action::Up, Part::Games) if shelf || at == 0 => self.you.part = Part::Bar,
            (Action::Up, Part::Games) => to = at - 1,
            (Action::Down, Part::Games) if !shelf => to = at + 1,
            (Action::Accept | Action::Pick(_), Part::Games) => {
                self.you.tap = action == Action::Accept;
                match self.you.item() {
                    Some(item) if item.game.is_some() => self.open_page(),
                    Some(item) => {
                        let title = crate::words::name(&item.title);
                        self.say(format!("{title} is not in your library any more"));
                    }
                    // The button in the place of an empty shelf.
                    None if shelf => self.open_tab(Tab::Search, worker),
                    None => {}
                }
            }
            _ => {}
        }
        if to.min(last) != at {
            self.you.select(to);
            self.settle = 0.0;
        }
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn month(date: Date) -> &'static str {
    MONTHS[(date.month as usize).clamp(1, 12) - 1]
}

pub fn weekday(date: Date) -> &'static str {
    DAYS[date.weekday() as usize % 7]
}

/// Such as "12 December", with the year when that is not this one.
pub fn day(date: Date, today: Date) -> String {
    let words = format!("{} {}", date.day, month(date));
    if date.year == today.year { words } else { format!("{words} {}", date.year) }
}

/// Such as "3 h 40". Anything played is at least a minute.
pub fn time(seconds: u64) -> String {
    let minutes = if seconds > 0 { (seconds / 60).max(1) } else { 0 };
    match (minutes / 60, minutes % 60) {
        (0, 0) => "0 h".into(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes:02}"),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{friends::tests::people, sound::Cue, worker::Msg};
    use onlauncher_core::{
        Config, LaunchTarget, Rating,
        history::{Part as Stretch, PlaySession},
    };

    pub fn game(id: &str) -> Game {
        Game {
            id: id.into(),
            title: id.to_uppercase(),
            source: Source::Local,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    /// So many days ago, at a time with some hours before and after it on the same day of play, wherever this runs.
    fn noon(ago: u64) -> u64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let same = |time: u64| Date::of_play(time) == Date::of_play(now);
        let mut hours = (0..48).map(|hour| now - 86_400 + hour * 3600);
        hours.find(|&time| same(time - 2 * 3600) && same(time + 5 * 3600)).unwrap() - ago * 86_400
    }

    fn session(id: &str, start: u64, minutes: u64) -> PlaySession {
        PlaySession { id: id.into(), title: id.to_uppercase(), parts: vec![Stretch { start, seconds: minutes * 60 }] }
    }

    /// Two games that were played, one of them no longer there, and three on shelves.
    pub fn app() -> App {
        let mut app = App { config: Config::default(), ..App::default() };
        for (id, shelf, at) in [("c", Shelf::Finished, 400), ("d", Shelf::Finished, 9), ("e", Shelf::Backlog, 1)] {
            app.config.put_on(id, shelf, noon(at));
        }
        app.config.rate("d", Rating::from_halves(9));
        app.receive(Msg::History(History::of([
            session("a", noon(0), 100),
            session("gone", noon(0) + 7200, 30),
            session("a", noon(500), 60),
        ])));
        app.receive(Msg::Library(["a", "b", "c", "d", "e"].map(game).into()));
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        let worker = Worker::default();
        actions.iter().for_each(|&action| app.act(action, &worker));
    }

    fn ids(app: &App) -> Vec<&str> {
        app.you.items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn periods_have_all_their_columns() {
        let date = |year, month, day| Date { year, month, day };
        let report = |period, today| Report::new(&History::default(), period, today);
        let today = date(2028, 2, 10);
        let month = report(Period::Month, today);
        assert_eq!((month.columns.len(), month.now, month.from), (29, 9, date(2028, 2, 1)));
        assert_eq!(month.columns.iter().filter(|column| column.coming).count(), 19);
        let week = report(Period::Week, today);
        assert_eq!((week.columns.len(), week.now, week.from), (7, 3, date(2028, 2, 7)));
        let year = report(Period::Year, today);
        assert_eq!((year.columns.len(), year.now), (12, 1));
        assert_eq!(year.columns[11].from, date(2028, 12, 1));
        assert!(month.never && month.best().is_none() && month.before.is_none() && month.since.is_none());
    }

    #[test]
    fn a_report_adds_up() {
        let start = noon(40);
        let today = Date::of_play(start);
        let month_ago = start - 62 * 86_400;
        let history =
            History::of([session("b", month_ago, 600), session("a", start, 90), session("b", start + 7200, 30)]);
        let report = Report::new(&history, Period::Month, today);
        assert_eq!((report.seconds, report.longest, report.days), (7200, 5400, 1));
        assert_eq!(report.games.iter().map(|total| total.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(report.columns.iter().map(|column| column.seconds).sum::<u64>(), report.seconds);
        let best = &report.columns[report.best().unwrap()];
        assert_eq!((best.from, best.of("a"), best.of("b"), best.of("c")), (today, 5400, 1800, 0));
        assert!(report.before.is_some() && report.since.is_none() && !report.never);

        // Counting began in the middle of this month or on its first day, so there is nothing to compare with.
        let report = Report::new(&History::of([session("a", start, 90)]), Period::Month, today);
        assert_eq!((report.before, report.since), (None, Some(today).filter(|today| today.day > 1)));
    }

    #[test]
    fn only_what_is_there_can_be_opened() {
        let mut app = app();
        go(&mut app, &[Action::You]);
        assert_eq!((app.tab, app.you.view, ids(&app)), (Tab::You, View::Month, vec!["a", "gone"]));
        assert_eq!(app.game().map(|game| game.id.as_str()), Some("a"));
        go(&mut app, &[Action::Accept]);
        assert!(app.page_open);
        go(&mut app, &[Action::Back, Action::Down]);
        assert!(!app.page_open && app.you.selected == 1 && app.game().is_none());
        go(&mut app, &[Action::Accept]);
        assert!(!app.page_open && app.toast.is_some());
    }

    #[test]
    fn going_back_leads_to_where_it_was_opened() {
        let mut app = app();
        go(&mut app, &[Action::AllGames, Action::You, Action::Back]);
        assert_eq!(app.tab, Tab::Search);
        go(&mut app, &[Action::Accept]);
        assert!(app.page_open);
        let open = app.game().map(|game| game.id.clone());
        go(&mut app, &[Action::You]);
        assert!(app.tab == Tab::You && !app.page_open);
        go(&mut app, &[Action::You]);
        assert_eq!((app.tab, app.page_open, app.game().map(|game| game.id.clone())), (Tab::Search, true, open));
        // From the profile at home, and back onto it.
        go(&mut app, &[Action::Open(Tab::Library), Action::Up, Action::Accept]);
        assert_eq!(app.tab, Tab::You);
        go(&mut app, &[Action::Back]);
        assert_eq!((app.tab, app.zone), (Tab::Library, crate::state::Zone::Profile));
        go(&mut app, &[Action::You, Action::TabStep(1)]);
        assert_eq!(app.tab, Tab::Library);
        go(&mut app, &[Action::You, Action::Menu, Action::Accept]);
        assert_eq!((app.tab, app.menu), (Tab::Library, false));
    }

    #[test]
    fn walking_through_days_lists_their_games() {
        let mut app = app();
        go(&mut app, &[Action::You, Action::PageStep(1)]);
        assert_eq!(app.you.view, View::Year);
        let now = app.you.report.as_ref().unwrap().now;
        go(&mut app, &[Action::Left]);
        assert_eq!((app.you.part, app.you.day), (Part::Days, Some(now)));
        // Past the last one is the list again.
        go(&mut app, &[Action::Right]);
        assert_eq!((app.you.part, app.you.day), (Part::Games, None));
        go(&mut app, &[Action::Day(now), Action::Accept, Action::Back]);
        assert_eq!((app.you.part, app.you.day), (Part::Days, Some(now)));
        go(&mut app, &[Action::Back]);
        assert_eq!((app.you.part, app.you.day, app.you.items.len()), (Part::Games, None, 2));
        // Days that are still ahead can't be chosen.
        go(&mut app, &[Action::Day(now + 1)]);
        assert_eq!(app.you.day, None);
        go(&mut app, &[Action::Day(0)]);
        go(&mut app, &[Action::Left]);
        assert!(app.menu);
    }

    #[test]
    fn shelves_are_in_order_and_follow_changes() {
        let mut app = app();
        go(&mut app, &[Action::You, Action::Filter(5)]);
        assert_eq!((ids(&app), app.you.counts), (vec!["d", "c"], [0, 1, 2]));
        assert!(app.you.items.iter().all(|item| item.finished.is_some()));
        go(&mut app, &[Action::Right, Action::Shelf]);
        assert_eq!((ids(&app), app.you.selected, app.you.counts), (vec!["d"], 0, [0, 1, 1]));
        // On its page a game stays, whatever its shelf.
        go(&mut app, &[Action::Accept, Action::Shelf]);
        assert_eq!((app.page_open, app.game().map(|game| game.id.as_str())), (true, Some("d")));
        go(&mut app, &[Action::Back]);
        assert!(app.tab == Tab::You && app.you.items.is_empty());
        go(&mut app, &[Action::Accept]);
        assert_eq!(app.tab, Tab::Search);
    }

    #[test]
    fn a_game_that_is_gone_takes_its_page_along() {
        let mut app = app();
        go(&mut app, &[Action::You, Action::Accept]);
        app.receive(Msg::Library(["b"].map(game).into()));
        assert!(!app.page_open && app.tab == Tab::You);
        assert_eq!((ids(&app), app.game().is_none()), (vec!["a", "gone"], true));
    }

    #[test]
    fn everything_has_a_fitting_sound() {
        let worker = Worker::default();
        let mut app = app();
        app.friends.sync(&people(1, 1, 0), true);
        for (action, cue) in [
            (Action::You, Cue::Tab),
            (Action::Down, Cue::Move),
            (Action::Down, Cue::Edge),
            (Action::Up, Cue::Move),
            (Action::Up, Cue::Move),
            (Action::Right, Cue::Move),
            (Action::Back, Cue::Back),
            (Action::Left, Cue::Move),
            (Action::Back, Cue::Back),
            (Action::Right, Cue::Move),
            (Action::Accept, Cue::Tab),
        ] {
            app.act(action, &worker);
            assert_eq!(app.cue.take(), Some(cue), "{action:?}");
        }
        assert!(app.tab == Tab::Library && app.friends.open);
    }

    #[test]
    fn times_are_short_and_never_round_up() {
        let said = [0, 20, 59 * 60, 3600, 3 * 3600 + 40 * 60 + 59, 26 * 3600 + 300].map(time);
        assert_eq!(said, ["0 h", "1 min", "59 min", "1 h", "3 h 40", "26 h 05"]);
        let date = Date { year: 2026, month: 12, day: 6 };
        assert_eq!((day(date, date), weekday(date)), ("6 December".into(), "Sun"));
        assert_eq!(day(date, Date { year: 2027, ..date }), "6 December 2026");
    }
}
