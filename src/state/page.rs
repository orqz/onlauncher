//! What the buttons do on the page of one game.
use super::{Action, App, Zone, more::More, own::Own, yours::Yours};
use crate::{sound::Cue, worker::Worker};
use onlauncher_core::{Deal, Game, Requirement, Source};

/// The buttons of the first part, from left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Play,
    Favourite,
    Shelf,
    Trailer,
    /// For a game without prices on its page.
    Prices,
    /// How this game starts, its picture and its saves.
    Options,
}

/// The rows of things to choose from, from top to bottom. The buttons are the first part of the page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Strip {
    Buttons,
    Screenshots,
    Offers,
    /// The third part. `yours.rs` knows where the focus is in there.
    Yours,
    /// The user's own pictures, and the button for their folder. `own.rs` has them.
    Pictures,
    /// The last part: news, how well it runs and add-ons. `more.rs` knows what each place in it is.
    More,
}

/// The cards below the screenshots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Below {
    /// How long the game takes. Opens a page that says more.
    Beat,
    Offer(usize),
}

pub struct Page {
    /// How many offers there is room for.
    pub offers: usize,
    /// The screenshot to go back to from the cards below.
    shot: usize,
    /// Goes up when the user tries to play and something is missing.
    pub nudge: u32,
    /// What is in focus was pressed without a pointer.
    pub tap: bool,
    pub yours: Yours,
    pub own: Own,
    pub more: More,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            offers: 3,
            shot: 0,
            nudge: 0,
            tap: false,
            yours: Yours::default(),
            own: Own::default(),
            more: More::default(),
        }
    }
}

impl App {
    pub fn buttons(&self) -> Vec<Button> {
        let trailer = self.game().and_then(|game| self.detail(game)).is_some_and(|d| d.trailer_url.is_some());
        let mut buttons = vec![Button::Play, Button::Favourite, Button::Shelf];
        buttons.extend(trailer.then_some(Button::Trailer));
        let priceless = |game: &Game| {
            game.source != Source::Emulated
                // The trailer comes first in the row, so whether there is one has to be known.
                && matches!(self.details.get(&game.id), Some(Some(_)))
                && self.offers(game).is_empty()
                && matches!(self.offers.get(&game.id), Some(Some(_)))
        };
        buttons.extend(self.game().is_some_and(priceless).then_some(Button::Prices));
        // These two start in a launcher of their own, which has the options.
        let ours = |game: &Game| !matches!(game.source, Source::BattleNet | Source::Minecraft);
        buttons.extend((!self.installs() && self.game().is_some_and(ours)).then_some(Button::Options));
        buttons
    }

    /// Changes something that can bring or take away buttons. The focus stays on the one it is on.
    pub(super) fn keep_button(&mut self, change: impl FnOnce(&mut App)) {
        let on = (self.strip == Strip::Buttons).then(|| self.buttons().get(self.focus).copied()).flatten();
        change(self);
        if let Some(at) = on.and_then(|on| self.buttons().iter().position(|button| *button == on)) {
            self.focus = at;
        }
    }

    /// The button in focus on the page, if it is one.
    pub fn button(&self) -> Option<Button> {
        let here = self.page_open && self.strip == Strip::Buttons && !self.menu;
        here.then(|| self.buttons().get(self.focus).copied()).flatten()
    }

    /// The best offers. Empty until they are known.
    pub fn offers(&self, game: &Game) -> &[Deal] {
        match self.offers.get(&game.id) {
            Some(Some(Ok(offers))) => &offers[..offers.len().min(self.page.offers)],
            _ => &[],
        }
    }

    pub fn below(&self, game: &Game) -> Vec<Below> {
        let beat = self.beat(game).map(|_| Below::Beat);
        beat.into_iter().chain((0..self.offers(game).len()).map(Below::Offer)).collect()
    }

    pub fn needs(&self, game: &Game) -> &[Requirement] {
        self.needs.get(&game.id).map_or(&[], |needs| needs)
    }

    /// Something is surely not there, so the game would not start.
    pub fn missing(&self, game: &Game) -> bool {
        !self.installs() && self.needs(game).iter().any(|need| need.ready == Some(false))
    }

    /// How many items each strip has, leaving out empty strips.
    fn strips(&self) -> Vec<(Strip, usize)> {
        let Some(game) = self.game() else { return vec![] };
        let strips = [
            (Strip::Buttons, self.buttons().len()),
            (Strip::Screenshots, self.detail(game).map_or(0, |d| d.screenshots.len())),
            (Strip::Offers, self.below(game).len()),
            (Strip::Yours, 1),
            (Strip::Pictures, self.own_places()),
            (Strip::More, self.pieces().len()),
        ];
        strips.into_iter().filter(|(_, items)| *items > 0).collect()
    }

    pub fn open_page(&mut self) {
        self.page_open = true;
        self.viewing = false;
        self.page.shot = 0;
        self.page.yours.reset();
        self.page.more.reset();
        self.page.own.ask_again();
        self.page.own.at = 0;
        self.go(Strip::Buttons, 0);
        // Being offline earlier shouldn't leave the page empty for good.
        if let Some(id) = self.game().map(|g| g.id.clone()) {
            if matches!(self.details.get(&id), Some(Some(Err(_)))) {
                self.details.remove(&id);
            }
            if let Some((title, appid)) = self.game().map(|g| (g.original_title().to_owned(), g.steam_appid)) {
                self.saw_news(&title, appid);
            }
            if matches!(self.offers.get(&id), Some(Some(Err(_)))) {
                self.offers.remove(&id);
            }
        }
    }

    fn go(&mut self, strip: Strip, focus: usize) {
        if self.strip == Strip::Screenshots {
            self.page.shot = self.focus;
        }
        (self.strip, self.focus) = (strip, focus);
    }

    pub(super) fn act_page(&mut self, action: Action, worker: &Worker) {
        if self.trailer.is_some() {
            return self.act_trailer(action, worker);
        }
        if self.is_reading() {
            return self.act_reading(action);
        }
        let strips = self.strips();
        let Some(at) = strips.iter().position(|(strip, _)| *strip == self.strip) else {
            // A rescan can take away what was in focus.
            self.viewing = false;
            self.go(Strip::Buttons, 0);
            self.page_open &= action != Action::Back;
            return;
        };
        let count = strips[at].1;
        self.focus = self.focus.min(count - 1);
        if self.viewing {
            // The folder of the user's pictures is none itself.
            let count = if self.strip == Strip::Pictures { count - 1 } else { count };
            match action {
                Action::Left => self.focus = self.focus.saturating_sub(1),
                Action::Right => self.focus = (self.focus + 1).min(count - 1),
                Action::Back | Action::Accept | Action::Up | Action::Down | Action::PickOn(..) => self.viewing = false,
                _ => {}
            }
            return;
        }
        if self.strip == Strip::Yours && self.act_yours(action, worker)
            || self.strip == Strip::More && self.act_more(action)
            || self.strip == Strip::Pictures && self.act_pictures(action)
        {
            return;
        }
        let step = match self.strip {
            Strip::Screenshots => step(self.focus, count, action),
            Strip::More | Strip::Pictures => None,
            _ => match action {
                Action::Left => self.focus.checked_sub(1),
                Action::Right => Some(self.focus + 1).filter(|next| *next < count),
                _ => None,
            },
        };
        if let Some(focus) = step {
            self.focus = focus;
            return;
        }
        match action {
            Action::Left => self.menu = true,
            Action::Back if self.strip != Strip::Buttons => self.go(Strip::Buttons, 0),
            Action::Back => self.page_open = false,
            Action::Up if at > 0 => {
                let (strip, items) = strips[at - 1];
                let last = match strip {
                    Strip::Screenshots => self.page.shot.min(items - 1),
                    Strip::Pictures => self.page.own.at,
                    _ => 0,
                };
                self.go(strip, last);
            }
            Action::Down if at + 1 < strips.len() => {
                self.go(strips[at + 1].0, 0);
                if self.strip == Strip::Yours {
                    self.enter_yours();
                }
            }
            Action::Play => {
                self.tap = Some(Zone::Play);
                self.start(worker);
            }
            Action::Favourite => self.toggle_favourite(),
            Action::Shelf => self.cycle_shelf(),
            Action::Prices => self.open_own_prices(worker),
            Action::Trailer if self.strip == Strip::Offers => self.open_own_prices(worker),
            Action::Trailer => self.trailer(),
            Action::Accept => {
                match self.buttons().get(self.focus).filter(|_| self.strip == Strip::Buttons) {
                    Some(Button::Play) => self.tap = Some(Zone::Play),
                    Some(Button::Favourite) => self.tap = Some(Zone::Favourite),
                    _ => self.page.tap = true,
                }
                self.choose(worker);
            }
            Action::Pick(index) => {
                self.go(Strip::Buttons, index);
                self.choose(worker);
            }
            Action::PickOn(strip, index) if strips.iter().any(|(s, items)| *s == strip && index < *items) => {
                self.go(strip, index);
                self.choose(worker);
            }
            _ => {}
        }
    }

    /// Does what the item in focus is for.
    fn choose(&mut self, worker: &Worker) {
        match self.strip {
            Strip::Screenshots => self.viewing = true,
            Strip::Buttons => match self.buttons().get(self.focus) {
                Some(Button::Play) => self.start(worker),
                Some(Button::Favourite) => self.toggle_favourite(),
                Some(Button::Shelf) => self.cycle_shelf(),
                Some(Button::Trailer) => self.trailer(),
                Some(Button::Prices) => self.open_own_prices(worker),
                Some(Button::Options) => self.open_options(worker),
                None => {}
            },
            Strip::Offers => {
                let Some(game) = self.game() else { return };
                match self.below(game).get(self.focus) {
                    Some(Below::Beat) => {
                        if let Some(link) = self.beat(game).map(|beat| beat.link.clone()) {
                            self.open_url(&link);
                        }
                    }
                    // All shops stand there, this one too.
                    Some(Below::Offer(_)) => self.open_own_prices(worker),
                    None => {}
                }
            }
            Strip::Yours => {}
            Strip::Pictures => self.choose_picture(),
            Strip::More => self.choose_more(),
        }
    }

    /// Plays the game, or points at what is missing.
    pub(crate) fn start(&mut self, worker: &Worker) {
        if !self.game().is_some_and(|game| self.missing(game)) {
            return self.play(worker);
        }
        self.go(Strip::Buttons, 0);
        self.page.nudge += 1;
        self.cue = Some(Cue::Error);
    }
}

/// The next screenshot in a direction, or None when there is none. The first one is large, and the others stand
/// next to it in pairs: 1 above 2, 3 above 4, and so on.
pub(super) fn step(at: usize, count: usize, action: Action) -> Option<usize> {
    let above = at % 2 == 1;
    let next = match action {
        Action::Left if at < 3 => (at > 0).then_some(0),
        Action::Left => Some(at - 2),
        Action::Right if at == 0 => Some(1),
        // The last pair may have only its upper half.
        Action::Right if at + 2 == count && !above => Some(at + 1),
        Action::Right => Some(at + 2),
        Action::Up if at > 0 && !above => Some(at - 1),
        Action::Down if above => Some(at + 1),
        _ => None,
    };
    next.filter(|next| *next < count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::{Beat, Msg};
    use onlauncher_core::{Config, Details, LaunchTarget};

    fn page(shots: usize, offers: usize) -> App {
        let game = Game {
            id: "cake".into(),
            title: "Cake".into(),
            source: Source::Emulated,
            platform: "PlayStation 2".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let mut app = App { config: Config::default(), ..Default::default() };
        app.receive(Msg::Library(vec![game]));
        let details = Details { screenshots: vec!["a.jpg".into(); shots], ..Default::default() };
        app.receive(Msg::Details("cake".into(), Ok(details)));
        app.receive(Msg::Offers("cake".into(), Ok(vec![Deal::default(); offers])));
        app.receive(Msg::Beat("cake".into(), Beat { times: None, link: "cake".into() }));
        app.open_page();
        app
    }

    fn go(app: &mut App, actions: &[Action]) -> (Strip, usize) {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
        (app.strip, app.focus)
    }

    #[test]
    fn screenshots_are_a_grid() {
        use Action::*;
        let walk = |count, steps: &[Action]| steps.iter().fold(0, |at, action| step(at, count, *action).unwrap_or(at));
        assert_eq!(walk(7, &[Right, Down, Right, Right]), 6);
        assert_eq!(walk(7, &[Right, Right, Right, Right]), 5);
        assert_eq!(walk(4, &[Right, Down, Right]), 3);
        assert_eq!(walk(7, &[Right, Right, Down, Left, Up]), 1);
        assert_eq!(walk(7, &[Right, Down, Left]), 0);
        assert_eq!(walk(1, &[Right, Down]), 0);
        assert_eq!((step(0, 7, Down), step(1, 7, Up), step(2, 7, Down), step(5, 6, Down)), (None, None, None, None));
    }

    #[test]
    fn the_page_goes_down_and_back_up() {
        use Action::*;
        let mut app = page(7, 9);
        assert_eq!(go(&mut app, &[Down]), (Strip::Screenshots, 0));
        assert_eq!(go(&mut app, &[Right, Down, Down]), (Strip::Offers, 0));
        // The link and three offers.
        assert_eq!(go(&mut app, &[Right, Right, Right, Right]), (Strip::Offers, 3));
        assert_eq!(go(&mut app, &[Up]), (Strip::Screenshots, 2));
        assert_eq!(go(&mut app, &[Back]), (Strip::Buttons, 0));
        assert!(app.page_open);
        go(&mut app, &[Back]);
        assert!(!app.page_open);
        // Without screenshots the cards come next.
        assert_eq!(go(&mut page(0, 0), &[Down]), (Strip::Offers, 0));
    }

    #[test]
    fn left_of_everything_is_the_menu() {
        for start in [vec![], vec![Action::Down], vec![Action::Down, Action::Down]] {
            let mut app = page(3, 1);
            go(&mut app, &start);
            go(&mut app, &[Action::Left]);
            assert!(app.menu);
            let before = (app.strip, app.focus);
            assert_eq!(go(&mut app, &[Action::Right]), before);
            assert!(!app.menu && app.page_open);
        }
    }

    #[test]
    fn looking_at_a_screenshot_ends_on_the_last_one_seen() {
        let mut app = page(3, 0);
        go(&mut app, &[Action::Down, Action::Accept, Action::Right, Action::Right, Action::Right]);
        assert!(app.viewing);
        assert_eq!(go(&mut app, &[Action::Back]), (Strip::Screenshots, 2));
        assert!(!app.viewing && app.page_open);
    }

    #[test]
    fn a_late_answer_leaves_the_focus_alone() {
        let mut app = page(0, 2);
        app.beat.clear();
        assert_eq!(go(&mut app, &[Action::Down, Action::Right]), (Strip::Offers, 1));
        app.receive(Msg::Beat("cake".into(), Beat { times: None, link: "cake".into() }));
        assert_eq!(app.game().map(|game| app.below(game)[app.focus]), Some(Below::Offer(1)));
    }

    #[test]
    fn nothing_starts_while_something_is_missing() {
        let mut app = page(3, 0);
        let need = Requirement { name: "BIOS".into(), ready: Some(false), hint: String::new() };
        app.receive(Msg::Needs("cake".into(), vec![need]));
        go(&mut app, &[Action::Down, Action::Play]);
        assert_eq!((app.page.nudge, app.cue.take(), app.strip), (1, Some(Cue::Error), Strip::Buttons));
        assert!(app.toast.is_none());
        go(&mut app, &[Action::Accept]);
        assert_eq!(app.page.nudge, 2);
    }

    #[test]
    fn a_price_opens_all_prices() {
        let mut app = page(0, 2);
        go(&mut app, &[Action::Down, Action::Right]);
        assert!(app.shop.sheet.is_none());
        go(&mut app, &[Action::Accept]);
        assert!(app.shop.sheet.as_ref().is_some_and(|sheet| sheet.title == app.game().unwrap().title));
        go(&mut app, &[Action::Back]);
        assert!(app.shop.sheet.is_none() && app.page_open);
    }

    #[test]
    fn the_options_have_a_button_that_keeps_the_focus() {
        let mut app = page(0, 0);
        app.games[0].source = Source::Steam;
        let details = app.details.remove(&app.games[0].id).flatten().unwrap();
        let last = app.buttons().len() - 1;
        assert_eq!(app.buttons()[last], Button::Options);
        app.go(Strip::Buttons, last);
        // More buttons come before it.
        app.receive(Msg::Details(app.games[0].id.clone(), details));
        assert!(app.focus > last && app.button() == Some(Button::Options));
        go(&mut app, &[Action::Accept]);
        assert!(app.options.is_some());
        go(&mut app, &[Action::Back]);
        assert!(app.options.is_none() && app.button() == Some(Button::Options));
        app.games[0].source = Source::Minecraft;
        assert!(!app.buttons().contains(&Button::Options));
    }

    #[test]
    fn a_game_without_prices_has_a_button_for_them() {
        let mut app = page(0, 0);
        assert!(!app.buttons().contains(&Button::Prices), "not for a console game");
        app.games[0].source = Source::Steam;
        let at = app.buttons().iter().position(|button| *button == Button::Prices).unwrap();
        app.go(Strip::Buttons, at);
        go(&mut app, &[Action::Accept]);
        assert!(app.shop.sheet.is_some());
        let offers = std::mem::take(&mut app.offers);
        assert!(!app.buttons().contains(&Button::Prices), "not before that is known");
        app.offers = offers;
        app.details.clear();
        assert!(!app.buttons().contains(&Button::Prices), "not before the trailer is known");
    }
}
