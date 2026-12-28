//! The actions of the app and their sounds.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Library,
    Search,
    Deals,
    Add,
    Settings,
    /// Opens from the profile, so it is not in the menu.
    You,
}

impl Tab {
    /// In menu order, from top to bottom.
    pub const ALL: [Tab; 5] = [Tab::Library, Tab::Search, Tab::Deals, Tab::Add, Tab::Settings];
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Accept,
    Back,
    Play,
    Shelf,
    Trailer,
    TabStep(i32),
    /// A jump through a long list.
    PageStep(i32),
    Quit,
    Open(Tab),
    Favourite,
    AllGames,
    /// Opens the search in All games.
    Search,
    /// A filter or a letter in All games was clicked.
    Filter(usize),
    Key(usize),
    /// Repeats an earlier search.
    Past(usize),
    /// Clicks in the filter panel, on a collection, on the list on top of everything, and in "What should I play?".
    Sift(sift::Spot),
    Tile(usize),
    Choose(usize),
    Ask(usize),
    Connect,
    /// Opens or closes the friends panel.
    Friends,
    /// A friend in the panel was clicked.
    Friend(usize),
    Pick(usize),
    /// An item further down the game page was clicked.
    PickOn(Strip, usize),
    Market(market::Press),
    /// Opens all prices of the game on the open page.
    Prices,
    /// A click in its third part, the user's own rating and note.
    Yours(Spot),
    Piece(Piece),
    /// A button next to the list of folders was clicked.
    Side(usize),
    Set(settings::Spot),
    /// Opens You, or goes back from there.
    You,
    Review,
    Turn(usize),
    Day(usize),
    View,
    /// Shows the shelves and collections for a game.
    PutOn,
    /// Opens "What should I play?".
    Picker,
    Options,
    /// Opens or closes the quick menu.
    Quick,
    /// Clicks in the options.
    Option(options::Spot),
    QuickAt(quick::Spot),
    Row(usize),
    Help,
    /// A key of the keyboard on screen was clicked, by row and column.
    Letter(usize, usize),
}

/// Every part of the current position that an action can change, to choose its sound.
struct Place {
    tab: Tab,
    searching: bool,
    depth: Depth,
    focus: Focus,
    question: Option<Question>,
    folder: Option<PathBuf>,
    /// Whether the folder that is being read is a step deeper.
    opening: Option<bool>,
    quit: bool,
}

/// The layers on top of each other. More of them is further in.
#[derive(PartialEq, PartialOrd)]
struct Depth {
    grid: usize,
    friends: bool,
    page: bool,
    prices: bool,
    /// A screenshot, a trailer or a text.
    whole: bool,
}

#[derive(PartialEq)]
struct Focus {
    menu: bool,
    zone: Zone,
    selected: usize,
    strip: Strip,
    piece: usize,
    deal: (usize, bool),
    row: usize,
    answer: usize,
    settings: settings::Focus,
    friend: usize,
    grid: grid::Spot,
    you: you::Spot,
    shop: Option<(prices::Part, usize, usize, usize, bool)>,
    market: market::Spot,
    yours: yours::Place,
    side: Option<usize>,
}

impl Place {
    /// The sound for the change from this place to `now`, for actions without a sound of their own.
    fn cue(&self, now: &Place, action: Action) -> Option<Cue> {
        // The app closes before a sound could end.
        if now.quit {
            return None;
        }
        let back = action == Action::Back;
        if now.tab != self.tab {
            return Some(match action {
                Action::Back => Cue::Back,
                Action::AllGames => Cue::Open,
                _ => Cue::Tab,
            });
        }
        let deeper = now.depth > self.depth
            || now.searching && !self.searching
            || now.question.is_some() && now.question != self.question
            || now.opening == Some(true) && self.opening.is_none();
        if deeper && !back {
            return Some(Cue::Open);
        }
        let left = now.depth != self.depth
            || now.searching != self.searching
            || now.question != self.question
            || now.folder != self.folder
            || now.opening != self.opening;
        if left {
            return Some(Cue::Back);
        }
        if now.focus != self.focus {
            return Some(if back { Cue::Back } else { Cue::Move });
        }
        matches!(action, Action::Left | Action::Right | Action::Up | Action::Down | Action::Back).then_some(Cue::Edge)
    }
}

impl App {
    /// The action of holding a button here, if there is one. The names are the places on an Xbox controller.
    pub fn held(&self, place: pad::Place) -> Option<Action> {
        match place {
            _ if self.launching || self.writing.is_some() => None,
            pad::Place::SmallLeft => {
                (!self.quick.open && self.sheet.is_none() && self.choices.is_none()).then_some(Action::Quick)
            }
            _ if self.quick.open || self.sheet.is_some() || self.choices.is_some() || self.shop.sheet.is_some() => None,
            // There it removes the rating.
            pad::Place::Left if self.page_open && self.spot() == Some(Spot::Rating) => None,
            pad::Place::Left | pad::Place::Top
                if self.grid.marks.is_some() && self.tab == Tab::Search && !self.page_open =>
            {
                None
            }
            pad::Place::Left if self.on_game() => Some(Action::PutOn),
            pad::Place::SmallRight if self.on_game() => Some(Action::Options),
            pad::Place::Top
                if self.tab == Tab::Search && self.on_game() && !self.page_open && self.picker.is_none() =>
            {
                Some(Action::Picker)
            }
            _ => None,
        }
    }

    /// Letter keys are typed and trigger no actions.
    pub fn typing(&self) -> bool {
        self.writing.is_some() || !self.quick.open && self.sheet.is_none() && (self.searching() || self.filling())
    }

    pub fn typed(&mut self, text: &str) {
        if self.writing.is_some() {
            self.write_in(text);
        } else if self.filling() {
            self.fill_in(text);
        } else {
            self.spell(text);
        }
    }

    /// Deletes a letter, or everything in a field.
    pub fn erase(&mut self, all: bool) {
        if self.writing.is_some() {
            self.rub_out(all);
        } else if self.filling() {
            self.wipe(all);
        } else {
            self.unspell();
        }
    }

    pub fn act(&mut self, action: Action, worker: &Worker) {
        if self.launching && action != Action::Quit {
            // Everything else is hidden for the game.
            if action == Action::Back {
                self.close_start_screen();
                self.stop = None;
                self.cue = Some(Cue::Back);
                if let Some(words) = self.waits.clone() {
                    self.hold(words);
                } else if let Some(title) = self.game().map(|game| crate::words::name(&game.title)) {
                    self.hold(format!("Still starting {title}"));
                }
            } else if action == Action::Shelf && self.waits.is_some() && self.store {
                self.shows_store = true;
                self.cue = Some(Cue::Choose);
            } else if action == Action::Trailer
                && let Some(stop) = self.stop
            {
                self.stops = stop != Stop::Ask;
                self.stop = (!self.stops).then_some(Stop::Sure);
                self.cue = Some(Cue::Choose);
            } else if action == Action::Play && self.desktop {
                self.shows_desktop = true;
                self.cue = Some(Cue::Choose);
            }
            return;
        }
        // The PC is shutting down.
        if self.quick.ending.is_some() && action != Action::Quit {
            return;
        }
        let before = self.place();
        let earlier = self.cue.take();
        self.perform(action, worker);
        self.cue = self.cue.or_else(|| before.cue(&self.place(), action)).or(earlier);
    }

    fn place(&self) -> Place {
        Place {
            tab: self.tab,
            searching: self.grid.search.is_some(),
            depth: Depth {
                grid: self.grid.depth(),
                friends: self.friends.open,
                page: self.page_open,
                prices: self.shop.sheet.is_some(),
                whole: self.viewing || self.trailer.is_some() || self.listing() || self.is_reading(),
            },
            focus: Focus {
                menu: self.menu,
                zone: self.zone,
                selected: self.selected,
                strip: self.strip,
                piece: self.focus,
                deal: (self.deal, self.deal_button),
                row: self.row,
                answer: self.answer,
                settings: self.settings.focus(),
                friend: self.friends.at,
                grid: self.grid.spot(),
                you: self.you.spot(),
                shop: self.shop.sheet.as_ref().map(|s| (s.part, s.button, s.row, s.point, s.wished.is_some())),
                market: self.market.spot(),
                yours: self.page.yours.place(),
                side: self.browse.button,
            },
            question: self.question.clone(),
            folder: self.folder.clone(),
            opening: self.opening.as_ref().map(|opening| opening.deeper),
            quit: self.quit,
        }
    }

    fn perform(&mut self, action: Action, worker: &Worker) {
        self.touch();
        match action {
            Action::Quit => {
                self.quit = true;
                return;
            }
            _ if self.writing.is_some() => return self.act_writing(action),
            _ if self.quick.open => return self.act_quick(action, worker),
            _ if self.sheet.is_some() => return self.act_sheet(action),
            Action::Help => return self.open_sheet(crate::sheet::Page::Keys),
            Action::Quick => return self.toggle_quick(),
            _ if self.choices.is_some() => return self.act_choices(action, worker),
            _ if self.review.is_some() && !matches!(action, Action::Open(_)) => return self.act_review(action),
            Action::PutOn if self.on_game() => return self.offer_lists(),
            Action::Picker if self.shop.sheet.is_none() => return self.open_picker(),
            _ if self.picker.is_some()
                && !self.menu
                && !matches!(action, Action::Open(_) | Action::TabStep(_) | Action::Search) =>
            {
                return self.act_picker(action, worker);
            }
            // Moves between the filters and their results.
            Action::TabStep(_)
                if self.tab == Tab::Search && self.grid.sift.is_some() && !self.page_open && !self.menu =>
            {
                return self.act_grid(action, worker);
            }
            Action::TabStep(_) if self.is_reading() || self.options.is_some() => return,
            Action::Open(tab) => return self.open_tab(tab, worker),
            Action::TabStep(_) if self.market_holds_tabs() => {}
            Action::TabStep(step) => {
                // You comes before the first screen in the menu, and after the last.
                let at = Tab::ALL
                    .iter()
                    .position(|tab| *tab == self.tab)
                    .map_or(if step > 0 { -1 } else { 0 }, |at| at as i32);
                let next = (at + step).rem_euclid(Tab::ALL.len() as i32) as usize;
                return self.open_tab(Tab::ALL[next], worker);
            }
            Action::You if self.tab != Tab::You || self.page_open || self.options.is_some() => return self.open_you(),
            Action::Search if self.tab != Tab::Search || self.page_open || self.options.is_some() => {
                self.open_tab(Tab::Search, worker)
            }
            _ if self.options.is_some() => return self.act_options(action, worker),
            Action::Options if options::fits(self.tab) && self.on_game() => return self.open_options(worker),
            _ if self.menu => return self.act_menu(action, worker),
            _ => {}
        }
        match self.tab {
            _ if self.trailer.is_some() => self.act_trailer(action, worker),
            _ if self.shop.sheet.is_some() => self.act_prices(action),
            Tab::Library | Tab::Search | Tab::You if self.page_open => {
                self.act_page(action, worker);
                if !self.page_open {
                    // Its shelf may have changed.
                    self.fill_you();
                }
            }
            Tab::You => self.act_you(action, worker),
            Tab::Library => self.act_library(action, worker),
            Tab::Deals => self.act_deals(action, worker),
            Tab::Add => self.act_add(action, worker),
            Tab::Settings => self.act_settings(action),
            Tab::Search => self.act_grid(action, worker),
        }
    }

    pub fn open_tab(&mut self, tab: Tab, worker: &Worker) {
        if self.blocks_tab(tab) {
            return;
        }
        self.close_friends();
        self.options = None;
        self.leave_yours();
        (self.picker, self.review) = (None, None);
        self.close_prices();
        self.tab = tab;
        self.page_open = false;
        self.menu = false;
        self.settings.leave();
        if tab == Tab::Deals {
            self.read_wishes(worker);
            if !matches!(self.deals, Some(Ok(_))) {
                self.load_deals(worker);
            }
            self.sort_market(false);
        }
    }

    /// The menu on the left. Moving in it changes the screen at once.
    fn act_menu(&mut self, action: Action, worker: &Worker) {
        let step = match action {
            Action::Up => -1,
            Action::Down => 1,
            // The focus is on the first screen while You is open.
            Action::Accept if self.tab == Tab::You => return self.open_tab(Tab::Library, worker),
            Action::Right | Action::Accept | Action::Back => {
                self.menu = false;
                return;
            }
            _ => return,
        };
        let at = Tab::ALL.iter().position(|tab| *tab == self.tab).unwrap_or(0) as i32;
        let next = Tab::ALL[(at + step).clamp(0, Tab::ALL.len() as i32 - 1) as usize];
        if next != self.tab {
            self.open_tab(next, worker);
            self.menu = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::*, *};

    #[test]
    fn holding_a_button_is_for_games() {
        let mut app = App { config: default(), ..default() };
        assert_eq!(app.held(pad::Place::Left), None);
        assert!(app.at_root());
        app.receive(Msg::Library(vec![game("a", 0, 0)]));
        assert_eq!(app.held(pad::Place::Left), Some(Action::PutOn));
        assert_eq!(app.held(pad::Place::SmallRight), Some(Action::Options));
        assert_eq!((app.held(pad::Place::Top), app.held(pad::Place::Bottom)), (None, None));
        app.zone = Zone::All;
        assert_eq!(app.held(pad::Place::Left), None);
        (app.tab, app.zone) = (Tab::Search, Zone::List);
        app.open_grid();
        assert_eq!(app.held(pad::Place::Top), Some(Action::Picker));
        app.menu = true;
        assert_eq!((app.held(pad::Place::Top), app.held(pad::Place::SmallLeft)), (None, Some(Action::Quick)));
        app.launching = true;
        assert_eq!(app.held(pad::Place::SmallLeft), None);
    }

    #[test]
    fn the_menu_changes_screens() {
        let worker = Worker::default();
        let mut app = App { deals: Some(Ok(vec![])), ..default() };
        app.menu = true;
        go(&mut app, &worker, &[Action::Down, Action::Down, Action::Down]);
        assert_eq!((app.tab, app.menu), (Tab::Add, true));
        go(&mut app, &worker, &[Action::Right]);
        assert!(!app.menu && app.tab == Tab::Add);
        // The buttons on the left come before the menu.
        go(&mut app, &worker, &[Action::Left]);
        assert!(!app.menu);
        go(&mut app, &worker, &[Action::Left, Action::Up]);
        assert_eq!(app.tab, Tab::Deals);
    }

    #[test]
    fn actions_have_the_right_sound() {
        let worker = Worker::default();
        let check_sounds = |app: &mut App, steps: &[(Action, Option<Cue>)]| {
            for (step, (action, cue)) in steps.iter().enumerate() {
                app.act(*action, &worker);
                assert_eq!(app.cue.take(), *cue, "step {step}, {action:?}");
            }
        };
        // The deals are there already, so nothing is looked up.
        let mut app = App { config: default(), deals: Some(Ok(vec![])), ..default() };
        app.receive(Msg::Library((0..9).map(|n| game(&n.to_string(), 0, n)).collect()));
        assert_eq!(app.cue, None);
        check_sounds(
            &mut app,
            &[
                // The profile is above the list.
                (Action::Up, Some(Cue::Move)),
                (Action::Up, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Move)),
                (Action::Down, Some(Cue::Move)),
                (Action::Left, Some(Cue::Move)),
                (Action::Back, Some(Cue::Back)),
                (Action::Right, Some(Cue::Edge)),
                (Action::AllGames, Some(Cue::Open)),
                (Action::Right, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Move)),
                (Action::Search, Some(Cue::Open)),
                (Action::Right, Some(Cue::Move)),
                (Action::Accept, Some(Cue::Move)),
                (Action::Back, Some(Cue::Back)),
                (Action::Back, Some(Cue::Back)),
                (Action::Accept, Some(Cue::Open)),
                (Action::Right, Some(Cue::Move)),
                (Action::Trailer, Some(Cue::Error)),
                (Action::Back, Some(Cue::Back)),
            ],
        );
        // The menu, and the screens it leads to.
        app.menu = true;
        check_sounds(
            &mut app,
            &[
                (Action::Up, Some(Cue::Edge)),
                (Action::Down, Some(Cue::Tab)),
                (Action::Right, Some(Cue::Move)),
                (Action::Left, Some(Cue::Move)),
                (Action::Back, Some(Cue::Back)),
                (Action::TabStep(1), Some(Cue::Tab)),
                (Action::Open(Tab::Deals), None),
                (Action::Back, Some(Cue::Back)),
            ],
        );
        // Asking whether to quit is as far back as it goes. Friends are connected in the settings.
        check_sounds(
            &mut app,
            &[
                (Action::Back, Some(Cue::Edge)),
                (Action::Connect, Some(Cue::Open)),
                (Action::Open(Tab::Library), Some(Cue::Tab)),
            ],
        );
        app.launching = true;
        app.receive(Msg::Launched(game("0", 0, 0), Err(Refused::Failed("no".into()))));
        assert_eq!(app.cue.take(), Some(Cue::Error));
        assert!(!app.launching);

        // While a game starts, the only action is to look away from it.
        app.launching = true;
        let selected = app.selected;
        check_sounds(&mut app, &[(Action::Down, None), (Action::Accept, None), (Action::Back, Some(Cue::Back))]);
        assert!(!app.launching && app.selected == selected);
        // Except when Steam has something to show.
        (app.launching, app.store) = (true, true);
        check_sounds(&mut app, &[(Action::Shelf, None)]);
        app.show_wait(Some("Starting Steam".into()));
        assert!(app.toast.is_none() && !app.shows_store);
        check_sounds(&mut app, &[(Action::Shelf, Some(Cue::Choose)), (Action::Back, Some(Cue::Back))]);
        assert!(app.shows_store && app.toast.as_ref().is_some_and(|(words, _)| words == "Starting Steam"));
        app.show_wait(None);
        assert!(app.toast.is_none());
        // Ending it takes two presses, and the desktop has to be offered first.
        app.launching = true;
        check_sounds(&mut app, &[(Action::Trailer, None), (Action::Play, None)]);
        (app.stop, app.desktop) = (Some(Stop::Ask), true);
        check_sounds(&mut app, &[(Action::Trailer, Some(Cue::Choose))]);
        assert!(app.stop == Some(Stop::Sure) && !app.stops);
        check_sounds(
            &mut app,
            &[(Action::Trailer, Some(Cue::Choose)), (Action::Play, Some(Cue::Choose)), (Action::Back, Some(Cue::Back))],
        );
        assert!(app.stop.is_none() && app.stops && app.shows_desktop);
        app.toast = None;

        // A game that was started from its page leads back there.
        app.open_page();
        // It runs already, so nothing is started here.
        app.playing = app.game().map(|game| game.id.clone());
        app.play(&worker);
        assert!(app.launching && !app.page_open);
        app.close_start_screen();
        assert!(!app.launching && app.page_open);
        (app.page_open, app.playing, app.resume, app.cue) = (false, None, false, None);

        app.tab = Tab::Add;
        app.ask(Question::GameOrEmulator("cake".into()), 1);
        check_sounds(
            &mut app,
            &[(Action::Accept, Some(Cue::Open)), (Action::Down, Some(Cue::Move)), (Action::Back, Some(Cue::Back))],
        );
        app.question = None;
        (app.tab, app.settings) = (Tab::Settings, default());
        check_sounds(
            &mut app,
            &[(Action::Down, Some(Cue::Move)), (Action::Accept, Some(Cue::Move)), (Action::Back, Some(Cue::Back))],
        );
    }

    #[test]
    fn deals_can_always_be_left() {
        let worker = Worker::default();
        for deals in [None, Some(Err(String::new())), Some(Ok(vec![]))] {
            let mut app = App { tab: Tab::Deals, deals, ..default() };
            go(&mut app, &worker, &[Action::Down, Action::Back]);
            assert!(app.tab == Tab::Library);
        }
    }

    #[test]
    fn deals_are_one_row_below_a_button() {
        let worker = Worker::default();
        let deal = Deal { title: "Cake".into(), steam_appid: Some(7), ..default() };
        let mut app = App { tab: Tab::Deals, config: default(), deals: Some(Ok(vec![deal; 9])), ..default() };
        let steps = [
            (Action::Left, (0, false, true), Some(Cue::Move)),
            (Action::Right, (0, false, false), Some(Cue::Move)),
            (Action::Right, (1, false, false), Some(Cue::Move)),
            (Action::Pick(8), (8, false, false), Some(Cue::Move)),
            (Action::Right, (8, false, false), Some(Cue::Edge)),
            (Action::Up, (8, true, false), Some(Cue::Move)),
            // The second button, and then nothing.
            (Action::Right, (8, true, false), Some(Cue::Move)),
            (Action::Right, (8, true, false), Some(Cue::Edge)),
            (Action::Back, (8, false, false), Some(Cue::Back)),
            (Action::Pick(3), (3, false, false), Some(Cue::Move)),
        ];
        for (action, place, cue) in steps {
            app.settle = 1.0;
            app.act(action, &worker);
            assert_eq!(((app.deal, app.deal_button, app.menu), app.cue.take()), (place, cue), "{action:?}");
        }
        // New art waits until the selection rests.
        assert_eq!(app.settle, 0.0);
        app.receive(Msg::Scores(7, (Some(90), None)));
        assert_eq!((app.sale()[3].metacritic, app.sale()[3].steam_positive), (Some(90), None));
        app.act(Action::Back, &worker);
        assert!(app.tab == Tab::Library);
    }
}
