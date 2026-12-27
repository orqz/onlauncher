//! The kid lock. It locks onlauncher and nothing else on the PC, and says so.
use crate::{
    sheet::Page,
    sound::Cue,
    state::{Action, App, Tab},
};
use onlauncher_core::{Game, pad::Place};

/// How many buttons open it.
pub const CODE: usize = 4;

/// Choosing and going back do their own job on that page, so a code has none of them.
pub fn place(action: Action) -> Option<Place> {
    Some(match action {
        Action::Shelf => Place::Left,
        Action::Trailer => Place::Top,
        Action::TabStep(step) if step < 0 => Place::LeftShoulder,
        Action::TabStep(_) => Place::RightShoulder,
        Action::PageStep(step) if step < 0 => Place::LeftTrigger,
        Action::PageStep(_) => Place::RightTrigger,
        _ => return None,
    })
}

impl App {
    pub fn is_locked(&self) -> bool {
        let comfort = &self.config.comfort;
        comfort.locked && comfort.lock.len() == CODE
    }

    /// Asks for the code when a screen is only for whoever knows it.
    pub fn keeps_from(&mut self, tab: Tab) -> bool {
        matches!(tab, Tab::Deals | Tab::Add | Tab::Settings) && self.asks_code()
    }

    /// The same for starting or installing a game. Favourites are always fine.
    pub fn keeps_from_playing(&mut self, game: &Game) -> bool {
        !self.favourite(game) && self.asks_code()
    }

    pub fn asks_code(&mut self) -> bool {
        let locked = self.is_locked();
        if locked {
            self.open_sheet(Page::Unlock);
            self.cue = Some(Cue::Edge);
        }
        locked
    }

    /// A whole code was pressed.
    pub fn take_code(&mut self, code: Vec<Place>) {
        let comfort = &mut self.config.comfort;
        if comfort.locked && comfort.lock != code {
            self.cue = Some(Cue::Error);
            return;
        }
        comfort.locked = !comfort.locked;
        let locked = comfort.locked;
        comfort.lock = if locked { code } else { vec![] };
        self.save();
        self.close_sheet();
        if locked {
            self.open_at_home();
        }
        self.cue = Some(Cue::Toggle);
        self.say(if locked { "Locked. Favourites can be played" } else { "Unlocked" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Worker;

    #[test]
    fn only_the_code_opens_it_again() {
        let worker = Worker::default();
        let mut app = App { config: Default::default(), ..Default::default() };
        app.open_sheet(Page::Lock);
        let code = [Action::Shelf, Action::TabStep(1), Action::PageStep(-1), Action::Trailer];
        let go = |app: &mut App, actions: &[Action]| actions.iter().for_each(|action| app.act(*action, &worker));
        go(&mut app, &code);
        assert!(app.is_locked() && app.sheet.is_none() && app.tab == Tab::Library);
        go(&mut app, &[Action::Open(Tab::Settings)]);
        assert_eq!((app.tab, app.sheet.as_ref().map(|sheet| sheet.page)), (Tab::Library, Some(Page::Unlock)));
        go(&mut app, &[Action::Shelf, Action::Shelf, Action::Shelf, Action::Shelf]);
        assert!(app.is_locked() && app.sheet.is_some());
        go(&mut app, &[Action::Back, Action::Open(Tab::Search)]);
        assert!(app.sheet.is_none() && app.tab == Tab::Search);
        go(&mut app, &[Action::Open(Tab::Add)]);
        go(&mut app, &code);
        go(&mut app, &[Action::Open(Tab::Add)]);
        assert!(!app.is_locked() && app.tab == Tab::Add);
    }

    #[test]
    fn a_broken_code_locks_nobody_out() {
        let mut app = App { config: Default::default(), ..Default::default() };
        app.config.comfort.locked = true;
        assert!(!app.is_locked());
    }
}
