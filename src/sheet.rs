//! Pages over any screen: all keys, the buttons of the controller, a test of it, and the first start. No drawing here.
use crate::{
    lock,
    parts::prompt::Prompt,
    settings::Item,
    sound::Cue,
    state::{Action, App},
};
use onlauncher_core::pad::{self, Place};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    /// What every key or button does.
    Keys,
    /// Gives buttons another job.
    Buttons,
    Test,
    /// A new code for the kid lock, and the one that opens it.
    Lock,
    Unlock,
    /// The first start, page by page.
    Tour(usize),
}

pub struct Sheet {
    pub page: Page,
    at: usize,
    /// The next button that is pressed gets the job in focus.
    pub listening: bool,
    /// The code so far.
    pub code: Vec<Place>,
    /// The last code was wrong.
    pub wrong: bool,
}

/// One row of a page.
#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    /// A button or key and what it does. Only to read.
    Tells(Prompt, &'static str),
    /// A job that can go to another button.
    Job(Place, &'static str),
    /// Every button gets its own job back.
    Reset,
    /// Something from the settings.
    Setting(Item),
    Next(&'static str),
}

const TOUR: usize = 3;

const KEYS: [(&str, &str); 16] = [
    ("Arrows", "Move"),
    ("Enter", "Choose"),
    ("Esc", "Go back"),
    ("Space", "Play the game"),
    ("O", "Options of the game"),
    ("X", "Next shelf"),
    ("L", "Shelves and collections"),
    ("F", "Favourite"),
    ("Y", "Trailer, or the third choice"),
    ("Q  E", "Previous and next screen"),
    ("[  ]", "Jump, or change the filter"),
    ("/", "Search"),
    ("P", "Pick a game for me"),
    ("M", "Quick menu"),
    ("F11", "Window or full screen"),
    ("Alt F4", "Quit"),
];

const JOBS: [(Place, &str); Place::ALL.len()] = [
    (Place::Bottom, "Choose"),
    (Place::Right, "Go back"),
    (Place::SmallRight, "Play, hold for options"),
    (Place::SmallLeft, "Filter, hold for the quick menu"),
    (Place::Left, "Next shelf, hold for all"),
    (Place::Top, "Trailer or favourite"),
    (Place::LeftShoulder, "Previous screen"),
    (Place::RightShoulder, "Next screen"),
    (Place::LeftTrigger, "Jump back"),
    (Place::RightTrigger, "Jump on"),
];

impl App {
    pub fn open_sheet(&mut self, page: Page) {
        self.sheet = Some(Sheet { page, at: 0, listening: false, code: vec![], wrong: false });
        self.cue = Some(Cue::Open);
        self.touch();
    }

    pub fn sheet_lines(&self) -> Vec<Line> {
        let Some(sheet) = &self.sheet else { return vec![] };
        let next = |words| vec![Line::Next(words)];
        let tells = |jobs: &[(Place, &'static str)]| {
            jobs.iter().map(|(place, words)| Line::Tells(self.prompt(*place), words)).collect::<Vec<_>>()
        };
        match sheet.page {
            Page::Keys if self.gamepad => tells(&JOBS),
            Page::Keys => KEYS.map(|(key, words)| Line::Tells(Prompt::Key(key), words)).into(),
            Page::Buttons => {
                let reset = (!self.config.comfort.buttons.is_empty()).then_some(Line::Reset);
                JOBS.map(|(place, words)| Line::Job(place, words)).into_iter().chain(reset).collect()
            }
            Page::Test => vec![],
            Page::Lock | Page::Unlock => {
                let names = [
                    (Place::Left, "Button on the left"),
                    (Place::Top, "Button on top"),
                    (Place::LeftShoulder, "Left shoulder"),
                    (Place::RightShoulder, "Right shoulder"),
                    (Place::LeftTrigger, "Left trigger"),
                    (Place::RightTrigger, "Right trigger"),
                ];
                tells(&names)
            }
            Page::Tour(0) => next("Let's go"),
            Page::Tour(1) => [tells(&JOBS[..4]), next("Next")].concat(),
            Page::Tour(_) => {
                let settings = [Item::TextSize, Item::Contrast, Item::Motion, Item::Sounds].map(Line::Setting);
                [settings.to_vec(), next("Start")].concat()
            }
        }
    }

    /// The row in focus, if this page has one.
    pub fn sheet_at(&self) -> Option<usize> {
        let lines = self.sheet_lines();
        let can = |at: &usize| !matches!(lines.get(*at), None | Some(Line::Tells(..)));
        let at = self.sheet.as_ref()?.at;
        Some(at).filter(can).or_else(|| (0..lines.len()).find(can))
    }

    pub fn act_sheet(&mut self, action: Action) {
        let Some(sheet) = &mut self.sheet else { return };
        if std::mem::take(&mut sheet.listening) {
            // Anything but a button of the controller leaves everything as it is.
            self.cue = Some(Cue::Back);
            return;
        }
        let page = sheet.page;
        if matches!(page, Page::Lock | Page::Unlock)
            && let Some(place) = lock::place(action)
        {
            sheet.code.push(place);
            sheet.wrong = false;
            self.cue = Some(Cue::Choose);
            if sheet.code.len() == lock::CODE {
                let code = std::mem::take(&mut sheet.code);
                sheet.wrong = page == Page::Unlock;
                self.take_code(code);
            }
            return;
        }
        let lines = self.sheet_lines();
        let at = self.sheet_at();
        match action {
            Action::Up | Action::Down => {
                let can = |at: &usize| !matches!(lines[*at], Line::Tells(..));
                let to = at.and_then(|at| match action {
                    Action::Up => (0..at).rev().find(can),
                    _ => (at + 1..lines.len()).find(can),
                });
                self.cue = Some(if to.is_some() { Cue::Move } else { Cue::Edge });
                self.focus_line(to);
            }
            Action::Left | Action::Right => {
                if let Some(Line::Setting(item)) = at.map(|at| &lines[at]) {
                    self.flip(*item, action == Action::Right);
                }
            }
            Action::Row(to) if to < lines.len() && !matches!(lines[to], Line::Tells(..)) => {
                self.focus_line(Some(to));
                self.press_line(&lines[to]);
            }
            Action::Accept => {
                if let Some(at) = at {
                    self.press_line(&lines[at]);
                }
            }
            Action::Shelf if matches!(page, Page::Tour(_)) => self.end_tour(),
            Action::Help if page == Page::Keys => self.close_sheet(),
            Action::Back => match page {
                Page::Tour(0) => {}
                Page::Tour(at) => self.open_sheet(Page::Tour(at - 1)),
                _ => self.close_sheet(),
            },
            _ => {}
        }
    }

    fn focus_line(&mut self, to: Option<usize>) {
        if let (Some(to), Some(sheet)) = (to, &mut self.sheet) {
            sheet.at = to;
        }
    }

    pub fn close_sheet(&mut self) {
        self.sheet = None;
        self.cue = Some(Cue::Back);
        self.touch();
    }

    fn end_tour(&mut self) {
        self.config.comfort.welcomed = true;
        self.save();
        self.sheet = None;
        self.cue = Some(Cue::Open);
    }

    fn press_line(&mut self, line: &Line) {
        self.cue = Some(Cue::Choose);
        match line {
            Line::Tells(..) => {}
            Line::Job(..) => {
                if let Some(sheet) = &mut self.sheet {
                    sheet.listening = true;
                }
            }
            Line::Reset => {
                self.config.comfort.buttons.clear();
                self.save();
            }
            Line::Setting(item) => self.flip(*item, true),
            Line::Next(_) => match self.sheet.as_ref().map(|sheet| sheet.page) {
                Some(Page::Tour(at)) if at + 1 < TOUR => self.open_sheet(Page::Tour(at + 1)),
                _ => self.end_tour(),
            },
        }
    }

    /// The button that was pressed gets the job that waits for one.
    pub fn give_button(&mut self, button: Place) {
        let job = self.sheet_at().and_then(|at| match self.sheet_lines().get(at) {
            Some(Line::Job(job, _)) => Some(*job),
            _ => None,
        });
        let Some(sheet) = self.sheet.as_mut().filter(|sheet| sheet.listening) else { return };
        sheet.listening = false;
        if let Some(job) = job {
            let comfort = &mut self.config.comfort;
            pad::give(&mut comfort.buttons, self.brand, comfort.swap, button, job);
            self.cue = Some(Cue::Toggle);
            self.save();
            self.touch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Worker;
    use onlauncher_core::pad::Buttons;

    fn app(page: Page) -> App {
        let mut app = App { config: Default::default(), ..Default::default() };
        app.open_sheet(page);
        app
    }

    fn go(app: &mut App, actions: &[Action]) {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
    }

    #[test]
    fn the_first_start_ends_once() {
        let mut app = app(Page::Tour(0));
        go(&mut app, &[Action::Back, Action::Accept]);
        assert_eq!(app.sheet.as_ref().unwrap().page, Page::Tour(1));
        // Only the last row can have the focus, the others are to read.
        assert_eq!(app.sheet_at(), Some(4));
        go(&mut app, &[Action::Back, Action::Accept, Action::Accept, Action::Accept]);
        assert_eq!(app.config.comfort.text_size, 1);
        go(&mut app, &[Action::Down, Action::Down, Action::Down, Action::Down, Action::Down, Action::Accept]);
        assert!(app.sheet.is_none() && app.config.comfort.welcomed);
    }

    #[test]
    fn a_job_goes_to_the_button_that_is_pressed() {
        let mut app = app(Page::Buttons);
        go(&mut app, &[Action::Down, Action::Down, Action::Accept]);
        assert!(app.sheet.as_ref().unwrap().listening);
        app.give_button(Place::Top);
        let comfort = &app.config.comfort;
        let buttons = Buttons::new(app.brand, comfort.swap, &comfort.buttons);
        assert_eq!((buttons.job(Place::Top), buttons.job(Place::SmallRight)), (Place::SmallRight, Place::Top));
        // Nothing waits any more.
        app.give_button(Place::Left);
        assert_eq!(app.config.comfort.buttons.len(), 2);
        // A key while waiting changes nothing and does nothing else.
        go(&mut app, &[Action::Accept, Action::Back]);
        assert!(app.sheet.as_ref().is_some_and(|sheet| !sheet.listening));
        go(&mut app, &[Action::Row(10)]);
        assert!(app.config.comfort.buttons.is_empty());
    }

    #[test]
    fn every_job_is_listed_once() {
        for place in Place::ALL {
            assert_eq!(JOBS.iter().filter(|(job, _)| *job == place).count(), 1);
        }
    }
}
