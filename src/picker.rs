//! "What should I play?": three answers, then one game. Drawn by `views::picker`.
//!
//! The game is chosen before anything moves. The drawing says when the covers have come to rest.
use crate::{
    sound::Cue,
    state::{Action, App},
    stock::now,
    worker::Worker,
};
use onlauncher_core::{
    Company, Game, Mood, SpareTime,
    library::suggest::{pick, wheel},
};
use std::time::{SystemTime, UNIX_EPOCH};

/// Lines of the question, and then the button.
pub const LINES: usize = 3;
/// Covers that lie next to the question.
pub const FAN: usize = 5;
/// Covers that go by until the winner, and those that follow it so that the row never ends.
const STOPS: usize = 26;
const AFTER: usize = 5;
/// Other games to choose from in the end.
const OTHERS: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Ask,
    Spin,
    Result,
}

pub struct Picker {
    pub step: Step,
    /// The line in focus, or the button.
    pub line: usize,
    /// Games that fit the answers, as indices into `App::games`, and how likely each is.
    chances: Vec<(usize, u32)>,
    /// The first of them, for the fan.
    pub fan: Vec<usize>,
    /// The row that goes by. It starts with the fan.
    pub row: Vec<usize>,
    /// The place in it where the winner is.
    pub stop: usize,
    /// The winner once it is known to the user, so that everything else can treat it like a selected game.
    won: Vec<usize>,
    pub others: Vec<usize>,
    /// Shown before, so they do not come again.
    before: Vec<usize>,
    /// What is in focus on the result: the two buttons, then the other games.
    pub at: usize,
    /// The user does not want to wait.
    pub hurry: bool,
    /// How many times it was asked, to tell one spin from the next.
    pub round: u32,
    /// The answers as they were for this result.
    pub tag: String,
    /// Up to two sentences on why this game.
    pub reasons: Vec<String>,
}

/// What a [`Picker`] was about by id, while the games around it change.
pub struct Names {
    won: Option<String>,
    others: Vec<String>,
    before: Vec<String>,
    /// Every place of the row, also those of games that are gone.
    row: Vec<String>,
}

impl Picker {
    pub fn count(&self) -> usize {
        self.chances.len()
    }

    /// The game of the result.
    pub fn won(&self) -> &[usize] {
        if self.step == Step::Result { &self.won } else { &[] }
    }

    pub fn names(&self, games: &[Game]) -> Names {
        let names = |list: &[usize]| list.iter().filter_map(|&at| Some(games.get(at)?.id.clone())).collect::<Vec<_>>();
        let row = self.row.iter().map(|&at| games.get(at).map(|game| game.id.clone()).unwrap_or_default()).collect();
        Names { won: names(self.won()).pop(), others: names(&self.others), before: names(&self.before), row }
    }
}

fn seed() -> u64 {
    // A script has to see the same thing every time.
    if onlauncher_core::desk::is_scripted() || cfg!(test) {
        return 7;
    }
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |time| time.as_nanos() as u64)
}

fn next<T: Copy + PartialEq>(all: &[T], now: T, step: isize) -> T {
    let at = all.iter().position(|one| *one == now).unwrap_or(0) as isize;
    all[(at + step).rem_euclid(all.len() as isize) as usize]
}

impl App {
    pub fn open_picker(&mut self) {
        if self.picker.is_some() || self.launching || self.games.is_empty() {
            return;
        }
        self.close_friends();
        self.menu = false;
        self.picker = Some(Picker {
            step: Step::Ask,
            line: 0,
            chances: vec![],
            fan: vec![],
            row: vec![],
            stop: 0,
            won: vec![],
            others: vec![],
            before: vec![],
            at: 0,
            hurry: false,
            round: 0,
            tag: String::new(),
            reasons: vec![],
        });
        self.count_chances();
        self.cue = Some(Cue::Open);
    }

    pub fn answer_words(&self) -> [&'static str; LINES] {
        let ask = &self.config.library.ask;
        [ask.time.label(), ask.company.label(), ask.mood.label()]
    }

    /// Looks up which games fit the answers.
    pub fn count_chances(&mut self) {
        if self.picker.is_none() {
            return;
        }
        let mut chances = self.all().answers(&self.config.library.ask, &self.history, now());
        chances.sort_by_key(|(_, chance)| std::cmp::Reverse(*chance));
        // Those with a cover make the better fan.
        let mut fan: Vec<usize> = chances.iter().map(|(at, _)| *at).collect();
        fan.sort_by_key(|&at| self.cover(&self.games[at]).is_none());
        fan.truncate(FAN);
        let Some(picker) = &mut self.picker else { return };
        picker.fan = fan;
        // The likeliest lies on top, in the middle.
        for (from, to) in [(0, 2), (1, 3)] {
            if to < picker.fan.len() {
                picker.fan.swap(from, to);
            }
        }
        picker.chances = chances;
        self.touch();
    }

    /// The list of games was made anew.
    pub fn refill_picker(&mut self, names: Names) {
        let find = |id: &String| self.games.iter().position(|game| game.id == *id);
        let all = |ids: &[String]| ids.iter().filter_map(find).collect::<Vec<_>>();
        let (won, others, before) = (names.won.as_ref().and_then(find), all(&names.others), all(&names.before));
        // The winner stands in for games that are gone, so that all others keep their places.
        let row = won.map(|won| names.row.iter().map(|id| find(id).unwrap_or(won)).collect::<Vec<_>>());
        let Some(picker) = &mut self.picker else { return };
        (picker.others, picker.before) = (others, before);
        picker.at = picker.at.min(1 + picker.others.len());
        match won.zip(row) {
            Some((won, row)) if picker.step == Step::Result => (picker.won, picker.row) = (vec![won], row),
            // Nothing in the row is where it was.
            _ => (picker.step, picker.row, picker.stop) = (Step::Ask, vec![], 0),
        }
        self.count_chances();
    }

    pub fn act_picker(&mut self, action: Action, worker: &Worker) {
        let Some(picker) = &mut self.picker else { return };
        let before = (picker.line, picker.at);
        match (picker.step, action) {
            (Step::Ask, Action::Back) => {
                self.picker = None;
                self.cue = Some(Cue::Back);
                return;
            }
            (Step::Ask, Action::Up) => picker.line = picker.line.saturating_sub(1),
            (Step::Ask, Action::Down) => picker.line = (picker.line + 1).min(LINES),
            (Step::Ask, Action::Left) if picker.line == LINES => {
                self.menu = true;
                self.cue = Some(Cue::Move);
                return;
            }
            (Step::Ask, Action::Left | Action::Right | Action::Accept) if picker.line < LINES => {
                let line = picker.line;
                return self.change_answer(line, if action == Action::Left { -1 } else { 1 });
            }
            (Step::Ask, Action::Ask(line)) if line < LINES => {
                picker.line = line;
                return self.change_answer(line, 1);
            }
            (Step::Ask, Action::Accept | Action::Play | Action::Ask(_)) => return self.spin(),

            (Step::Spin, Action::Accept) => picker.hurry = true,
            (Step::Spin | Step::Result, Action::Back) => {
                picker.step = Step::Ask;
                picker.line = LINES;
                self.cue = Some(Cue::Back);
                return self.touch();
            }

            (Step::Result, Action::Trailer) => return self.spin(),
            (Step::Result, Action::Play) => return self.play(worker),
            (Step::Result, Action::Shelf) => return self.cycle_shelf(),
            (Step::Result, Action::Favourite) => return self.toggle_favourite(),
            (Step::Result, Action::Ask(at)) => {
                picker.at = at;
                return self.press_result(worker);
            }
            (Step::Result, Action::Accept) => return self.press_result(worker),
            (Step::Result, Action::Left) if picker.at == 0 => {
                self.menu = true;
                self.cue = Some(Cue::Move);
                return;
            }
            (Step::Result, Action::Left) => picker.at -= 1,
            (Step::Result, Action::Right) => picker.at = (picker.at + 1).min(1 + picker.others.len()),
            _ => return,
        }
        let moved = (picker.line, picker.at) != before;
        if picker.step != Step::Spin {
            self.cue = Some(if moved { Cue::Move } else { Cue::Edge });
        }
    }

    fn change_answer(&mut self, line: usize, step: isize) {
        let ask = &mut self.config.library.ask;
        match line {
            0 => ask.time = next(&SpareTime::ALL, ask.time, step),
            1 => ask.company = next(&Company::ALL, ask.company, step),
            _ => ask.mood = next(&Mood::ALL, ask.mood, step),
        }
        if let Some(picker) = &mut self.picker {
            picker.before.clear();
        }
        self.cue = Some(Cue::Toggle);
        self.save();
        self.count_chances();
    }

    fn spin(&mut self) {
        let Some(picker) = &mut self.picker else { return };
        let seed = seed().wrapping_add(u64::from(picker.round) * 1013);
        // Once all were shown it starts over.
        if picker.before.len() >= picker.chances.len() {
            picker.before.clear();
        }
        let Some(winner) = pick(&picker.chances, &picker.before, seed) else {
            self.cue = Some(Cue::Edge);
            return;
        };
        // It goes on from the cover that is in the middle.
        let mut row = match picker.step {
            Step::Result => picker.won.clone(),
            _ => picker.fan.clone(),
        };
        let more = wheel(&picker.chances, winner, STOPS, seed);
        row.extend(more.iter().skip((more.first() == row.last() && more.len() > 1) as usize));
        picker.stop = row.len() - 1;
        let mut after = wheel(&picker.chances, winner, AFTER + 1, seed ^ 0x55);
        after.pop();
        // The one next to the winner is another game, if there is any.
        after.reverse();
        row.extend(after);
        let left: Vec<(usize, u32)> = picker.chances.iter().copied().filter(|(at, _)| *at != winner).collect();
        let mut others: Vec<usize> = vec![];
        while others.len() < OTHERS.min(left.len()) {
            let Some(other) = pick(&left, &others, seed.wrapping_add(others.len() as u64 + 1)) else { break };
            if others.contains(&other) {
                break;
            }
            others.push(other);
        }
        (picker.row, picker.won, picker.others) = (row, vec![winner], others);
        picker.before.push(winner);
        picker.round += 1;
        (picker.step, picker.hurry, picker.at) = (Step::Spin, false, 0);
        self.cue = Some(Cue::Choose);
        self.touch();
    }

    /// The covers have come to rest.
    pub fn land_picker(&mut self) {
        let [time, company, mood] = self.answer_words();
        let Some(won) = self.picker.as_ref().and_then(|picker| picker.won.first().copied()) else { return };
        let reasons = self.games.get(won).map(|game| self.all().reasons(game, &self.history, now()));
        let Some(picker) = &mut self.picker else { return };
        picker.step = Step::Result;
        picker.tag = format!("{}{}, {company}, {mood}", time[..1].to_uppercase(), &time[1..]);
        picker.reasons = reasons.into_iter().flatten().map(|reason| reason.sentence()).collect();
        self.settle = 0.0;
        self.touch();
    }

    fn press_result(&mut self, worker: &Worker) {
        let Some(picker) = &mut self.picker else { return };
        match picker.at {
            0 => self.play(worker),
            1 => self.spin(),
            at => {
                // It takes the place of the winner.
                let Some(other) = picker.others.get_mut(at - 2) else { return };
                std::mem::swap(other, &mut picker.won[0]);
                picker.at = 0;
                self.land_picker();
                self.cue = Some(Cue::Open);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::{Tab, tests::game},
        worker::Msg,
    };
    use onlauncher_core::Config;

    fn app(count: u64) -> App {
        let mut app = App { config: Config::default(), ..App::default() };
        app.receive(Msg::Library((0..count).map(|n| game(&n.to_string(), n as u32 * 60, n)).collect()));
        app.act(Action::Picker, &Worker::default());
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        actions.iter().for_each(|&action| app.act(action, &Worker::default()));
    }

    fn picker(app: &App) -> &Picker {
        app.picker.as_ref().expect("it is open")
    }

    #[test]
    fn answers_count_at_once_and_are_kept() {
        let mut app = app(9);
        assert_eq!((picker(&app).count(), picker(&app).fan.len()), (9, FAN));
        go(&mut app, &[Action::Down, Action::Down, Action::Right]);
        assert_eq!((app.answer_words()[2], picker(&app).count()), ("something new", 0));
        // Nothing fits, so nothing happens.
        go(&mut app, &[Action::Down, Action::Accept]);
        assert!(picker(&app).step == Step::Ask);
        go(&mut app, &[Action::Up, Action::Right, Action::Back, Action::Picker]);
        assert_eq!((app.answer_words()[2], app.config.library.ask.mood), ("to go on", Mood::GoOn));
    }

    #[test]
    fn it_stops_at_the_winner_and_never_repeats_one() {
        let mut app = app(4);
        let mut seen = vec![];
        go(&mut app, &[Action::Play]);
        for _ in 0..4 {
            let one = picker(&app);
            assert!(one.step == Step::Spin && one.won().is_empty() && one.row.len() > one.stop + 2);
            assert!(one.row.windows(2).skip(FAN).all(|two| two[0] != two[1]), "{:?}", one.row);
            let winner = one.row[one.stop];
            app.land_picker();
            assert_eq!(picker(&app).won(), [winner]);
            assert!(app.game().is_some_and(|game| game.id == app.games[winner].id));
            assert!(picker(&app).others.len() == 2 && !picker(&app).others.contains(&winner));
            assert!(!seen.contains(&winner));
            seen.push(winner);
            go(&mut app, &[Action::Trailer]);
        }
    }

    #[test]
    fn a_single_game_can_win_too() {
        let mut app = app(1);
        go(&mut app, &[Action::Play]);
        assert!(picker(&app).row.iter().all(|at| *at == 0) && picker(&app).stop < picker(&app).row.len());
        app.land_picker();
        assert_eq!((picker(&app).won(), picker(&app).tag.as_str()), (&[0][..], "An evening, alone, anything"));
        // The list may change while it is open.
        app.receive(Msg::Library(vec![game("new", 0, 0), game("0", 0, 0)]));
        assert_eq!(app.game().map(|game| game.id.as_str()), Some("0"));
        go(&mut app, &[Action::Back, Action::Back]);
        assert!(app.picker.is_none() && app.tab == Tab::Library);
    }

    #[test]
    fn a_result_survives_games_that_go() {
        let mut app = app(9);
        go(&mut app, &[Action::Play]);
        app.land_picker();
        let id = |app: &App, at: usize| app.games[at].id.clone();
        let (won, other) = (id(&app, picker(&app).won()[0]), id(&app, picker(&app).others[1]));
        go(&mut app, &[Action::Right, Action::Right, Action::Right]);
        assert_eq!(picker(&app).at, 3);
        app.receive(Msg::Library([&other, &won].map(|id| game(id, 0, 0)).into()));
        let now = picker(&app);
        assert!(now.step == Step::Result && now.row.iter().all(|at| *at < app.games.len()));
        assert_eq!((id(&app, now.row[now.stop]), id(&app, now.won()[0])), (won.clone(), won));
        assert_eq!((now.others.iter().map(|&at| id(&app, at)).collect::<Vec<_>>(), now.at), (vec![other], 2));
        // Without the winner it asks again.
        app.receive(Msg::Library(vec![game("new", 0, 0)]));
        assert!(picker(&app).step == Step::Ask && picker(&app).row.is_empty() && picker(&app).fan == [0]);
    }

    #[test]
    fn another_game_can_take_the_place_of_the_winner() {
        let mut app = app(9);
        go(&mut app, &[Action::Play]);
        app.land_picker();
        let other = picker(&app).others[1];
        go(&mut app, &[Action::Right, Action::Right, Action::Right, Action::Right, Action::Accept]);
        assert_eq!((picker(&app).won(), picker(&app).at), (&[other][..], 0));
    }
}
