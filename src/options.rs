//! The options of one game: how it starts, its picture, what runs it, and its saves. No drawing here.
//!
//! They belong to the copy that starts, which is not always the entry in the list. A row that can't do anything here
//! stays and says why; one that means nothing for this game is left out.
use crate::{
    choices::{Job, entry},
    parts::Icon,
    sound::Cue,
    state::{Action, App, Tab, date},
    words::name,
    worker::{Msg, Worker, catch},
    writing::Blank,
};
use onlauncher_core::{
    Gamescope, StartOptions,
    emulators::Candidate,
    history::Date,
    library::{Abilities, Runner, Way, suggest::size},
    play::Crowd,
    saves::{self, Backup, Reason, Saves},
    *,
};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Start,
    Picture,
    Compatibility,
    Emulator,
    Saves,
}

impl Section {
    pub fn name(self) -> &'static str {
        match self {
            Section::Start => "Start",
            Section::Picture => "Picture",
            Section::Compatibility => "Compatibility",
            Section::Emulator => "Emulator",
            Section::Saves => "Saves",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Row {
    Args,
    Beside,
    Shortcut,
    Remind,
    /// Other programs that take much memory.
    Crowd,
    Numbers,
    Limit,
    Size,
    Performance,
    Runner,
    Prefix,
    Env,
    Emulator,
    /// Shows the saves.
    Folder,
    /// Asks for their folder.
    Place,
    Keep,
    Copy,
    Restore,
}

impl Row {
    pub fn name(self) -> &'static str {
        match self {
            Row::Args => "Start options",
            Row::Beside => "Second program",
            Row::Shortcut => "On the desktop",
            Row::Remind => "Remind me of the time",
            Row::Crowd => "Close other programs",
            Row::Numbers => "Numbers while playing",
            Row::Limit => "Frame limit",
            Row::Size => "Own picture size",
            Row::Performance => "Performance mode",
            Row::Runner => "Proton or Wine",
            Row::Prefix => "Windows of its own",
            Row::Env => "Own settings",
            Row::Emulator => "Emulator",
            Row::Folder => "Save folder",
            Row::Place => "Choose the folder",
            Row::Keep => "Copy before playing",
            Row::Copy => "Copy the saves now",
            Row::Restore => "Bring back a copy",
        }
    }
}

/// What stands at the right end of a row.
#[derive(Clone, PartialEq, Debug)]
pub enum Control {
    Nothing,
    Switch(bool),
    /// From 0 to 1, and what it says.
    Slider(f32, String),
    /// One of several, with left and right.
    Choice(String),
    /// Words that are written on the keyboard.
    Words(String),
    Button(&'static str),
    /// Asks first. The number says which of the two answers is in focus.
    Asked(usize),
}

/// What can be clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Section(Section),
    Row(Row),
    /// The arrows of a choice or the answers to a question, from left to right.
    Part(Row, usize),
    /// The slider, in hundredths of its length.
    Slide(u32),
}

/// What came of the work in the background.
pub enum News {
    Known {
        abilities: Abilities,
        runners: Vec<Runner>,
        emulators: Vec<Candidate>,
        shortcut: bool,
    },
    Saves(Result<Saves, String>, Vec<Backup>),
    Copied(Result<Option<Backup>, String>),
    /// And whether damage would have been noticed.
    Restored(Result<Option<Backup>, String>, bool),
    Shortcut(bool, Result<(), String>),
    Crowd(Option<Crowd>),
    /// A program could not be closed.
    Stayed(String),
}

pub struct Options {
    /// The copy that starts.
    pub game: Game,
    /// The entry in the list.
    entry: String,
    section: Section,
    /// The focus is in the panel, not on the cards.
    pub inside: bool,
    row: Option<Row>,
    /// None while it is found out.
    abilities: Option<Abilities>,
    runners: Vec<Runner>,
    emulators: Vec<Candidate>,
    shortcut: bool,
    crowd: Option<Crowd>,
    saves: Option<Result<Saves, String>>,
    /// The saves were asked for, which may take a while.
    looked: bool,
    backups: Vec<Backup>,
    /// The one to bring back.
    backup: usize,
    asked: Option<usize>,
    /// Pressed without a pointer, so that it can give way.
    pub tap: bool,
}

/// Frames per second. The first one is no limit.
const LIMITS: [u32; 14] = [0, 30, 40, 48, 60, 72, 75, 90, 100, 120, 144, 165, 180, 240];
/// The first one is the size of the screen.
const SIZES: [(u32, u32); 9] = [
    (0, 0),
    (1280, 720),
    (1280, 800),
    (1600, 900),
    (1920, 1080),
    (2560, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];
/// Minutes. The first one is never.
const REMIND: [u32; 7] = [0, 30, 60, 90, 120, 180, 240];
const SORRY: &str = "Something went wrong. Try again.";
const LONGEST: usize = 400;

impl App {
    /// The copy of a game that starts, whose options count.
    fn to_start<'a>(&'a self, game: &'a Game) -> &'a Game {
        self.stock.entries.to_start(game, &self.config)
    }

    pub(crate) fn open_options(&mut self, worker: &Worker) {
        // They can start other programs and bring back old saves.
        if self.asks_code() {
            return;
        }
        let Some(entry) = self.game() else { return };
        let (id, game) = (entry.id.clone(), self.to_start(entry).clone());
        if matches!(game.source, Source::BattleNet | Source::Minecraft) {
            let launcher = if game.source == Source::Minecraft { "Prism Launcher" } else { "Battle.net" };
            return self.fail(format!("{launcher} starts this game, so its options are there"));
        }
        let (asked, config) = (game.clone(), self.config.clone());
        worker.run(move || {
            let runners = if cfg!(target_os = "linux") { library::runners() } else { vec![] };
            let emulators = emulators::candidates(&asked, &config).into_iter().filter(|one| one.installed).collect();
            let shortcut = library::has_shortcut(&asked);
            Msg::Options(
                asked.id.clone(),
                News::Known { abilities: library::abilities(&asked), runners, emulators, shortcut },
            )
        });
        let (id_of_copy, desk) = (game.id.clone(), self.quick.desk.clone());
        worker.run(move || Msg::Options(id_of_copy, News::Crowd(desk.crowd())));
        self.options = Some(Options {
            game,
            entry: id,
            section: Section::Start,
            inside: false,
            row: None,
            abilities: None,
            runners: vec![],
            emulators: vec![],
            shortcut: false,
            crowd: None,
            saves: None,
            looked: false,
            backups: vec![],
            backup: 0,
            asked: None,
            tap: false,
        });
        if let Some(options) = &mut self.options {
            options.section = options.sections()[0];
        }
        self.cue = Some(Cue::Open);
    }

    /// The game may have left the library.
    pub(crate) fn keep_options(&mut self) {
        let here = self.game().map(|game| &game.id);
        if self.options.as_ref().is_some_and(|options| here != Some(&options.entry)) {
            self.options = None;
        }
    }

    pub(crate) fn hear_options(&mut self, id: &str, news: News) {
        let mut say = None;
        let mut fail = None;
        let again = matches!(news, News::Copied(_) | News::Restored(..));
        if again {
            self.saving.retain(|other| other != id);
        }
        match &news {
            News::Copied(Ok(Some(copy))) => say = Some(format!("Copied {}", files(copy.files))),
            News::Copied(Ok(None)) => say = Some("Nothing changed since the last copy".into()),
            News::Restored(Ok(_), false) => {
                say = Some("The copy is back, but it is too old to be checked for damage. The saves from before were copied too".into());
            }
            News::Restored(Ok(_), true) => say = Some("The copy is back. The saves from before were copied too".into()),
            News::Copied(Err(problem))
            | News::Restored(Err(problem), _)
            | News::Shortcut(_, Err(problem))
            | News::Stayed(problem) => fail = Some(problem.clone()),
            _ => {}
        }
        if let Some(options) = self.options.as_mut().filter(|options| options.game.id == id) {
            match news {
                News::Known { abilities, runners, emulators, shortcut } => {
                    (options.abilities, options.runners) = (Some(abilities), runners);
                    (options.emulators, options.shortcut) = (emulators, shortcut);
                }
                News::Saves(saves, backups) => {
                    options.saves = Some(saves);
                    options.backup = options.backup.min(backups.len().saturating_sub(1));
                    options.backups = backups;
                }
                News::Shortcut(there, Ok(())) => options.shortcut = there,
                News::Crowd(crowd) => options.crowd = crowd,
                _ => {}
            }
            if again {
                (options.looked, options.backup) = (false, 0);
            }
        }
        if let Some(problem) = fail {
            self.fail(problem);
        } else if let Some(words) = say {
            self.say(words);
        }
    }

    /// Looks for the saves once somebody wants to see them, as that can mean a download.
    pub(crate) fn fetch_options(&mut self, worker: &Worker) {
        let config = &self.config;
        let Some(options) =
            self.options.as_mut().filter(|options| options.section == Section::Saves && !options.looked)
        else {
            return;
        };
        options.looked = true;
        let (game, config) = (options.game.clone(), config.clone());
        worker.run(move || {
            Msg::Options(game.id.clone(), News::Saves(saves::find(&game, &config), saves::backups(&game)))
        });
    }

    /// What the user chose for the game whose options are open.
    pub fn chosen(&self) -> StartOptions {
        self.options.as_ref().map(|options| self.config.start(&options.game.id)).unwrap_or_default()
    }

    fn set_option(&mut self, change: impl FnOnce(&mut StartOptions)) {
        let Some(id) = self.options.as_ref().map(|options| options.game.id.clone()) else { return };
        let mut chosen = self.config.start(&id);
        change(&mut chosen);
        // Nothing is left of a Gamescope without a size and a limit.
        chosen.gamescope = chosen.gamescope.filter(|scope| *scope != Gamescope::default());
        self.config.set_start(&id, chosen);
        self.cue = Some(Cue::Toggle);
        self.save();
        self.touch();
    }

    pub(crate) fn act_options(&mut self, action: Action, worker: &Worker) {
        let row = self.options.as_ref().map_or(Row::Args, Options::row);
        let usable = self.stopped(row).is_none();
        let Some(options) = &mut self.options else { return };
        let (sections, rows) = (options.sections(), options.rows());
        let inside = options.inside;
        if let Some(answer) = options.asked {
            match action {
                Action::Left | Action::Right => {
                    options.asked = Some((action == Action::Right) as usize);
                    self.cue = Some(Cue::Move);
                    return;
                }
                Action::Accept => return self.answer(answer, worker),
                Action::Option(Spot::Part(Row::Restore, answer)) => return self.answer(answer, worker),
                _ => options.asked = None,
            }
            if action == Action::Back {
                self.cue = Some(Cue::Back);
                return;
            }
        }
        match action {
            Action::Back if inside => {
                options.inside = false;
                self.cue = Some(Cue::Back);
            }
            Action::Back | Action::Options => {
                self.options = None;
                self.cue = Some(Cue::Back);
            }
            Action::Play => {
                let id = options.game.id.clone();
                if self.keeps_saves(&id) {
                    return;
                }
                self.options = None;
                self.start(worker);
            }
            Action::Up | Action::Down | Action::PageStep(_) => {
                let step = match action {
                    Action::Up => -1,
                    Action::Down => 1,
                    Action::PageStep(step) => step as isize * 3,
                    _ => 0,
                };
                let count = if inside { rows.len() } else { sections.len() };
                let at = if inside {
                    rows.iter().position(|other| *other == row)
                } else {
                    sections.iter().position(|section| *section == options.section)
                };
                let at = at.unwrap_or(0);
                let next = at.saturating_add_signed(step).min(count.saturating_sub(1));
                if inside {
                    options.row = rows.get(next).copied();
                } else {
                    (options.section, options.row) = (sections[next], None);
                }
                self.cue = Some(if next == at { Cue::Edge } else { Cue::Move });
            }
            Action::Accept | Action::Right if !inside => {
                (options.inside, options.tap) = (true, action == Action::Accept);
                self.cue = Some(Cue::Move);
            }
            Action::Accept => {
                options.tap = true;
                self.use_row(row, worker);
            }
            Action::Left | Action::Right if inside && usable => {
                let on = action == Action::Right;
                match self.control(row) {
                    Control::Choice(_) | Control::Slider(..) => self.turn_row(row, on),
                    Control::Switch(now) if on != now => self.use_row(row, worker),
                    _ if on => self.cue = Some(Cue::Edge),
                    _ => self.leave_panel(),
                }
            }
            Action::Left if inside => self.leave_panel(),
            Action::Shelf if inside => {
                let cue = if self.is_set(row) { Cue::Toggle } else { Cue::Edge };
                self.reset(row);
                self.cue = Some(cue);
            }
            Action::Option(Spot::Section(section)) => {
                (options.section, options.inside, options.row) = (section, false, None);
                self.cue = Some(Cue::Move);
            }
            Action::Option(Spot::Row(row)) => {
                (options.inside, options.row) = (true, Some(row));
                self.use_row(row, worker);
            }
            Action::Option(Spot::Part(row, part)) => {
                (options.inside, options.row) = (true, Some(row));
                self.turn_row(row, part == 1);
            }
            Action::Option(Spot::Slide(part)) => {
                (options.inside, options.row) = (true, Some(Row::Limit));
                let at = (part as f32 / 100.0 * (LIMITS.len() - 1) as f32).round() as usize;
                self.limit(LIMITS[at.min(LIMITS.len() - 1)]);
            }
            _ => {}
        }
    }

    fn leave_panel(&mut self) {
        if let Some(options) = &mut self.options {
            options.inside = false;
        }
        self.cue = Some(Cue::Back);
    }

    fn limit(&mut self, fps: u32) {
        if self.stopped(Row::Limit).is_none() && self.chosen().gamescope.unwrap_or_default().fps != fps {
            self.set_option(|chosen| chosen.gamescope.get_or_insert_default().fps = fps);
        }
    }

    /// The things to choose from, and which one is chosen.
    fn picks(&self, row: Row) -> (Vec<String>, usize) {
        let Some(options) = &self.options else { return (vec![], 0) };
        let chosen = self.chosen();
        let usual = || vec!["As usual".to_owned()];
        match row {
            Row::Limit => {
                let fps = chosen.gamescope.unwrap_or_default().fps;
                let at = LIMITS.iter().position(|limit| *limit >= fps).unwrap_or(LIMITS.len() - 1);
                (LIMITS.iter().map(|limit| if *limit == 0 { "Off".into() } else { limit.to_string() }).collect(), at)
            }
            Row::Size => {
                let size = chosen.gamescope.unwrap_or_default();
                let at = SIZES.iter().position(|(width, height)| (*width, *height) == (size.width, size.height));
                (
                    SIZES.iter().map(|(w, h)| if *w == 0 { "Off".into() } else { format!("{w} × {h}") }).collect(),
                    at.unwrap_or(0),
                )
            }
            Row::Remind => {
                let after = chosen.remind.unwrap_or(0);
                let at = REMIND.iter().position(|minutes| *minutes >= after).unwrap_or(REMIND.len() - 1);
                let name = |minutes: &u32| match minutes {
                    0 => "Off".into(),
                    minutes => {
                        format!("After {}", play::spoken(std::time::Duration::from_secs(u64::from(*minutes) * 60)))
                    }
                };
                (REMIND.iter().map(name).collect(), at)
            }
            Row::Runner => {
                let at = options.runners.iter().position(|runner| Some(&runner.path) == chosen.runner.as_ref());
                let names = options.runners.iter().map(|runner| name(&runner.name));
                (usual().into_iter().chain(names).collect(), at.map_or(0, |at| at + 1))
            }
            Row::Emulator => {
                let at = options.emulators.iter().position(|one| Some(one.id) == chosen.emulator.as_deref());
                let names = options.emulators.iter().map(|one| name(one.name));
                (usual().into_iter().chain(names).collect(), at.map_or(0, |at| at + 1))
            }
            Row::Restore => (options.backups.iter().map(|copy| moment(copy.at)).collect(), options.backup),
            _ => (vec![], 0),
        }
    }

    fn turn_row(&mut self, row: Row, on: bool) {
        let (choices, at) = self.picks(row);
        let next = if on { (at + 1).min(choices.len().saturating_sub(1)) } else { at.saturating_sub(1) };
        if next == at || self.stopped(row).is_some() {
            self.cue = Some(Cue::Edge);
            return;
        }
        self.choose_from(row, next);
    }

    fn choose_from(&mut self, row: Row, at: usize) {
        let Some(options) = &mut self.options else { return };
        match row {
            Row::Limit => self.limit(LIMITS[at.min(LIMITS.len() - 1)]),
            Row::Size => {
                let (width, height) = SIZES[at.min(SIZES.len() - 1)];
                self.set_option(|chosen| {
                    let scope = chosen.gamescope.get_or_insert_default();
                    (scope.width, scope.height) = (width, height);
                });
            }
            Row::Remind => {
                self.set_option(|chosen| chosen.remind = REMIND.get(at).copied().filter(|minutes| *minutes > 0))
            }
            Row::Runner => {
                let runner = at.checked_sub(1).and_then(|at| options.runners.get(at)).map(|runner| runner.path.clone());
                self.set_option(|chosen| chosen.runner = runner);
            }
            Row::Emulator => {
                let emulator = at.checked_sub(1).and_then(|at| options.emulators.get(at)).map(|one| one.id.to_owned());
                self.set_option(|chosen| chosen.emulator = emulator);
            }
            Row::Restore => {
                options.backup = at;
                self.cue = Some(Cue::Move);
            }
            _ => {}
        }
    }

    /// Does what the row is for.
    fn use_row(&mut self, row: Row, worker: &Worker) {
        if self.stopped(row).is_some() {
            self.cue = Some(Cue::Error);
            return;
        }
        let chosen = self.chosen();
        let usual = self.config.overlay.on;
        let Some(options) = &mut self.options else { return };
        if options.in_steam(row) {
            match library::open_steam_options(&options.game) {
                Ok(()) => self.cue = Some(Cue::Choose),
                Err(problem) => self.fail(problem),
            }
            return;
        }
        match row {
            Row::Args => self.write_row(row, library::join_args(&chosen.args), |app, text| {
                let args = library::split_args(&text)?;
                app.set_option(|chosen| chosen.args = args);
                Ok(())
            }),
            Row::Env => self.write_row(row, library::join_env(&chosen.env), |app, text| {
                let env = library::split_env(&text)?;
                app.set_option(|chosen| chosen.env = env);
                Ok(())
            }),
            Row::Beside => self.write_row(row, path_words(&chosen.beside), |app, text| {
                let path = file(&text)?;
                app.set_option(|chosen| chosen.beside = path);
                Ok(())
            }),
            Row::Place => {
                let found = options.saves.as_ref().and_then(|saves| saves.as_ref().ok()?.folder().map(PathBuf::from));
                self.write_row(row, path_words(&chosen.save_folder.or(found)), |app, text| {
                    let folder = match text.is_empty() {
                        true => None,
                        false => Some(saves::check_folder(&full(&text))?),
                    };
                    app.set_option(|chosen| chosen.save_folder = folder);
                    app.look_again();
                    Ok(())
                });
            }
            Row::Shortcut => {
                let (game, there) = (options.game.clone(), !options.shortcut);
                self.cue = Some(Cue::Toggle);
                worker.run(move || {
                    let done = if there { library::add_shortcut(&game) } else { library::remove_shortcut(&game) };
                    Msg::Options(game.id, News::Shortcut(there, done))
                });
            }
            Row::Numbers => {
                let on = !chosen.overlay.unwrap_or(usual);
                self.set_option(|chosen| chosen.overlay = Some(on).filter(|on| *on != usual));
            }
            Row::Performance => self.set_option(|chosen| chosen.gamemode = !chosen.gamemode),
            Row::Prefix => {
                let own = library::own_prefix(&options.game);
                self.set_option(|chosen| chosen.prefix = if chosen.prefix.is_some() { None } else { Some(own) });
            }
            Row::Keep => self.set_option(|chosen| chosen.backup = !chosen.backup),
            Row::Folder => {
                let folder = options.saves.as_ref().and_then(|saves| saves.as_ref().ok()?.folder().map(PathBuf::from));
                match folder.map(|folder| library::open_folder(&folder)) {
                    Some(Err(problem)) => self.fail(problem),
                    _ => self.cue = Some(Cue::Choose),
                }
            }
            Row::Copy => {
                let (game, config) = (options.game.clone(), self.config.clone());
                self.saving.push(game.id.clone());
                self.cue = Some(Cue::Choose);
                worker.run(move || {
                    // The game waits for this answer, so it has to come.
                    let done =
                        catch(|| saves::back_up(&game, &config, Reason::Asked)).unwrap_or_else(|| Err(SORRY.into()));
                    Msg::Options(game.id, News::Copied(done))
                });
            }
            Row::Restore => {
                // The answer that changes nothing comes first.
                options.asked = Some(0);
                self.cue = Some(Cue::Open);
            }
            Row::Crowd => self.offer_programs(),
            Row::Limit | Row::Size | Row::Runner | Row::Emulator | Row::Remind => {
                let (choices, at) = self.picks(row);
                self.choose_from(row, (at + 1) % choices.len().max(1));
            }
        }
    }

    fn answer(&mut self, answer: usize, worker: &Worker) {
        let config = self.config.clone();
        let stopped = self.stopped(Row::Restore).is_some();
        let Some(options) = &mut self.options else { return };
        options.asked = None;
        let copy = options.backups.get(options.backup).cloned();
        let Some(copy) = copy.filter(|_| answer == 1 && !stopped) else {
            self.cue = Some(Cue::Back);
            return;
        };
        let game = options.game.clone();
        self.saving.push(game.id.clone());
        self.cue = Some(Cue::Choose);
        worker.run(move || {
            let done = catch(|| saves::restore(&game, &config, &copy)).unwrap_or_else(|| Err(SORRY.into()));
            Msg::Options(game.id, News::Restored(done, copy.checked))
        });
    }

    /// The programs that take much memory. Only a suggestion.
    fn offer_programs(&mut self) {
        let Some(crowd) = self.options.as_ref().and_then(|options| options.crowd.clone()) else { return };
        let entries = crowd.programs.into_iter().map(|program| {
            entry(
                format!("{}, {}", shown(&program.name), size(program.memory)),
                Icon::Program,
                Job::Close(program.name, false),
            )
        });
        self.open_choices("Programs that use much memory".into(), entries.collect(), vec![]);
    }

    /// Asks first, as a program may lose what was not saved in it.
    pub(crate) fn close_program(&mut self, program: String, sure: bool, worker: &Worker) {
        let name = shown(&program);
        if !sure {
            let entries = vec![
                entry("Leave it open", Icon::Again, Job::Nothing),
                entry("Close it", Icon::Close, Job::Close(program, true)),
            ];
            return self.open_choices(format!("Save your work in {name} first"), entries, vec![]);
        }
        let Some(id) = self.options.as_ref().map(|options| options.game.id.clone()) else { return };
        let desk = self.quick.desk.clone();
        self.say(format!("{name} was asked to close"));
        let mut turn = 0;
        worker.keep_running(move || {
            turn += 1;
            let news = match turn {
                1 => match desk.close(&program) {
                    Ok(()) => return Some(Msg::Options(id.clone(), News::Crowd(None))),
                    Err(problem) => News::Stayed(problem),
                },
                2 => {
                    // It takes a moment until the memory is free.
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    News::Crowd(desk.crowd())
                }
                _ => return None,
            };
            Some(Msg::Options(id.clone(), news))
        });
    }

    fn look_again(&mut self) {
        if let Some(options) = &mut self.options {
            (options.saves, options.looked) = (None, false);
        }
    }

    /// Lets the user write what a row holds. What can't be used is not kept.
    fn write_row(
        &mut self,
        row: Row,
        text: String,
        keep: impl FnOnce(&mut App, String) -> Result<(), String> + Send + Sync + 'static,
    ) {
        let blank = Blank { longest: LONGEST.max(text.chars().count()), text, ..Blank::new(row.name()) };
        self.write_text(blank, move |app, text| {
            if let Err(problem) = keep(app, text) {
                app.fail(problem);
            }
        });
    }

    fn reset(&mut self, row: Row) {
        if !self.is_set(row) {
            return;
        }
        self.set_option(|chosen| match row {
            Row::Args => chosen.args.clear(),
            Row::Beside => chosen.beside = None,
            Row::Remind => chosen.remind = None,
            Row::Numbers => chosen.overlay = None,
            Row::Limit => chosen.gamescope.get_or_insert_default().fps = 0,
            Row::Size => {
                let scope = chosen.gamescope.get_or_insert_default();
                (scope.width, scope.height) = (0, 0);
            }
            Row::Performance => chosen.gamemode = false,
            Row::Runner => chosen.runner = None,
            Row::Prefix => chosen.prefix = None,
            Row::Env => chosen.env.clear(),
            Row::Emulator => chosen.emulator = None,
            Row::Place => chosen.save_folder = None,
            Row::Keep => chosen.backup = false,
            Row::Shortcut | Row::Crowd | Row::Folder | Row::Copy | Row::Restore => {}
        });
        if row == Row::Place {
            self.look_again();
        }
    }

    /// The user chose something here, so there is something to put back.
    pub fn is_set(&self, row: Row) -> bool {
        let chosen = self.chosen();
        let scope = chosen.gamescope.unwrap_or_default();
        match row {
            Row::Args => !chosen.args.is_empty(),
            Row::Beside => chosen.beside.is_some(),
            Row::Remind => chosen.remind.is_some(),
            Row::Numbers => chosen.overlay.is_some(),
            Row::Limit => scope.fps > 0,
            Row::Size => scope.width > 0,
            Row::Performance => chosen.gamemode,
            Row::Runner => chosen.runner.is_some(),
            Row::Prefix => chosen.prefix.is_some(),
            Row::Env => !chosen.env.is_empty(),
            Row::Emulator => chosen.emulator.is_some(),
            Row::Place => chosen.save_folder.is_some(),
            Row::Keep => chosen.backup,
            Row::Shortcut | Row::Crowd | Row::Folder | Row::Copy | Row::Restore => false,
        }
    }

    /// Why a row can do nothing, in a few words.
    pub fn stopped(&self, row: Row) -> Option<String> {
        let options = self.options.as_ref()?;
        let saves = |need: bool| match &options.saves {
            None => Some("Looking for the saves".to_owned()),
            Some(Err(problem)) if need => Some(problem.clone()),
            _ if self.saving.contains(&options.game.id) => Some("Copying".into()),
            _ => None,
        };
        match row {
            Row::Folder => return saves(true),
            Row::Copy => return saves(true),
            Row::Args
            | Row::Shortcut
            | Row::Crowd
            | Row::Remind
            | Row::Place
            | Row::Keep
            | Row::Emulator
            | Row::Prefix => return None,
            Row::Restore if saves(false).is_some() => return saves(false),
            // It may still be starting, and then nobody else can tell.
            Row::Restore if self.playing.as_ref() == Some(&options.game.id) => {
                return Some(format!("Close {} first.", crate::words::name(&options.game.title)));
            }
            Row::Runner if options.way() == Way::Steam => return None,
            Row::Runner if options.runners.is_empty() && options.abilities.is_some() => {
                return Some("No other one was found".into());
            }
            _ => {}
        }
        let Some(abilities) = &options.abilities else { return Some("One moment".into()) };
        let able = match row {
            Row::Performance => &abilities.gamemode,
            Row::Limit | Row::Size => &abilities.gamescope,
            Row::Runner => return None,
            // Only the store's own games say no for another reason than anti-cheat.
            _ if abilities.way == Way::Store => return None,
            _ => &abilities.extras,
        };
        able.as_ref().err().map(|reason| brief(reason))
    }

    pub fn control(&self, row: Row) -> Control {
        let Some(options) = &self.options else { return Control::Nothing };
        if options.in_steam(row) {
            return if self.stopped(row).is_some() { Control::Nothing } else { Control::Button("Set in Steam") };
        }
        let chosen = self.chosen();
        let (choices, at) = self.picks(row);
        let choice = |at: usize| choices.get(at).cloned().unwrap_or_default();
        let words = |words: String| Control::Words(if words.is_empty() { "None".into() } else { name(&words) });
        match row {
            Row::Args => words(library::join_args(&chosen.args)),
            Row::Env => words(library::join_env(&chosen.env)),
            Row::Beside => words(chosen.beside.as_deref().map(crate::state::name_of).unwrap_or_default()),
            Row::Place => Control::Words(match &chosen.save_folder {
                Some(folder) => name(&crate::state::name_of(folder)),
                None => "Found by itself".into(),
            }),
            Row::Shortcut => Control::Switch(options.shortcut),
            Row::Numbers => {
                Control::Switch(chosen.overlay.unwrap_or(self.config.overlay.on) && self.stopped(row).is_none())
            }
            Row::Performance => Control::Switch(chosen.gamemode),
            Row::Prefix => Control::Switch(chosen.prefix.is_some()),
            Row::Keep => Control::Switch(chosen.backup),
            Row::Limit => Control::Slider(at as f32 / (LIMITS.len() - 1) as f32, choice(at)),
            Row::Runner if options.runners.is_empty() => Control::Nothing,
            Row::Size | Row::Runner | Row::Emulator | Row::Remind => Control::Choice(choice(at)),
            Row::Folder | Row::Copy if self.stopped(row).is_some() => Control::Nothing,
            Row::Crowd => Control::Button("Choose"),
            Row::Folder => Control::Button("Open"),
            Row::Copy => Control::Button("Copy"),
            Row::Restore => match options.asked {
                Some(answer) => Control::Asked(answer),
                None => Control::Choice(choice(at)),
            },
        }
    }

    /// The small words below the name of a row.
    pub fn words(&self, row: Row) -> String {
        let Some(options) = &self.options else { return String::new() };
        if let Some(reason) = self.stopped(row) {
            return reason;
        }
        let copy = options.backups.get(options.backup);
        match row {
            _ if options.in_steam(row) => "Steam starts this game".into(),
            Row::Args => "Added to the command of the game".into(),
            Row::Beside => "Starts together with the game".into(),
            Row::Shortcut => "A shortcut that starts this game".into(),
            Row::Remind if self.chosen().remind.is_some() => "Then every two hours, for a break".into(),
            Row::Remind => "A short message over the game".into(),
            Row::Crowd => options
                .crowd
                .as_ref()
                .map(|crowd| format!("Only {} of memory is free", size(crowd.free)))
                .unwrap_or_default(),
            Row::Numbers => "Frames per second and more, as in Settings".into(),
            Row::Limit | Row::Size => "Runs in Gamescope".into(),
            Row::Performance => "Uses GameMode".into(),
            Row::Runner => "What runs this Windows game".into(),
            Row::Prefix => "Keeps this game apart from the others".into(),
            Row::Env => "Such as NAME=value".into(),
            Row::Emulator => "What plays this game".into(),
            Row::Folder => match &options.saves {
                Some(Ok(saves)) => {
                    let changed = saves.changed.map(|when| format!("Last changed {}", said(when)));
                    changed.unwrap_or_else(|| "Shows the saves".into())
                }
                _ => String::new(),
            },
            Row::Place => "Where this game keeps its saves".into(),
            Row::Keep => "Up to ten copies are kept".into(),
            Row::Copy => match options.backups.first() {
                Some(copy) => format!("Last copy {}, {}", said(copy.at), files(copy.files)),
                None => "There is no copy yet".into(),
            },
            Row::Restore if options.asked.is_some() && copy.is_some_and(|copy| !copy.checked) => {
                "Older copy, can't be checked for damage".into()
            }
            Row::Restore if options.asked.is_some() => "The saves of now are copied first".into(),
            Row::Restore => copy
                .map(|copy| {
                    let reason = match copy.reason {
                        Reason::Asked => "copied by you",
                        Reason::Start => "from before playing",
                        Reason::Restore => "from before another copy came back",
                    };
                    format!("{}, {reason}", files(copy.files))
                })
                .unwrap_or_default(),
        }
    }
}

impl Options {
    fn way(&self) -> Way {
        library::way(&self.game)
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// Only Steam can change this for the games it starts.
    fn in_steam(&self, row: Row) -> bool {
        self.way() == Way::Steam && matches!(row, Row::Args | Row::Limit | Row::Size | Row::Performance | Row::Runner)
    }

    pub fn sections(&self) -> Vec<Section> {
        let all = [Section::Start, Section::Picture, Section::Compatibility, Section::Emulator, Section::Saves];
        all.into_iter().filter(|section| !self.rows_of(*section).is_empty()).collect()
    }

    pub fn rows(&self) -> Vec<Row> {
        self.rows_of(self.section)
    }

    fn rows_of(&self, section: Section) -> Vec<Row> {
        let (way, linux) = (self.way(), cfg!(target_os = "linux"));
        let emulated = self.game.source == Source::Emulated;
        let windows = self.abilities.as_ref().is_some_and(|abilities| abilities.windows);
        let rows = [
            (Section::Start, Row::Args, way != Way::Store),
            (Section::Start, Row::Beside, way == Way::Here),
            (Section::Start, Row::Shortcut, linux),
            // Only there can something be shown over a game.
            (Section::Start, Row::Remind, linux),
            (Section::Start, Row::Crowd, self.crowd.is_some()),
            (Section::Picture, Row::Numbers, true),
            (Section::Picture, Row::Limit, linux && way != Way::Store),
            (Section::Picture, Row::Size, linux && way != Way::Store),
            (Section::Picture, Row::Performance, linux && way != Way::Store),
            (Section::Compatibility, Row::Runner, linux && !emulated && (windows || way == Way::Steam)),
            (Section::Compatibility, Row::Prefix, windows),
            (Section::Compatibility, Row::Env, way == Way::Here && !emulated),
            (Section::Emulator, Row::Emulator, emulated),
            (Section::Emulator, Row::Env, emulated),
            (Section::Saves, Row::Folder, true),
            (Section::Saves, Row::Place, true),
            (Section::Saves, Row::Keep, true),
            (Section::Saves, Row::Copy, true),
            (Section::Saves, Row::Restore, !self.backups.is_empty()),
        ];
        rows.into_iter().filter(|(of, _, here)| *of == section && *here).map(|(_, row, _)| row).collect()
    }

    /// The row in focus. It may have gone since it was chosen.
    pub fn row(&self) -> Row {
        let rows = self.rows();
        self.row.filter(|row| rows.contains(row)).or(rows.first().copied()).unwrap_or(Row::Args)
    }
}

/// The name of a program, as people write it.
fn shown(program: &str) -> String {
    let plain = program.strip_suffix("-bin").unwrap_or(program);
    let mut letters = plain.chars();
    let first = letters.next().map(|first| first.to_uppercase().collect::<String>()).unwrap_or_default();
    name(&(first + letters.as_str()))
}

/// A reason in as few words as fit in a row.
fn brief(reason: &str) -> String {
    if let Some(tool) = reason.strip_suffix(" is not installed.") {
        return format!("Needs {tool}");
    }
    match reason.split_once(", because it ") {
        Some((_, because)) => format!("Left as it is, because it {}", because.trim_end_matches('.')),
        None => reason.trim_end_matches('.').to_owned(),
    }
}

fn files(count: usize) -> String {
    format!("{count} file{}", if count == 1 { "" } else { "s" })
}

/// A day inside of a sentence.
fn said(when: u64) -> String {
    let today = Date::today();
    match Date::of(when) {
        date if date == today => "today".into(),
        date if date == today.plus(-1) => "yesterday".into(),
        _ => date(when),
    }
}

/// Two copies of one day have to be told apart.
fn moment(when: u64) -> String {
    let (hour, minute) = history::time_of_day(when);
    format!("{}, {hour:02}:{minute:02}", date(when))
}

fn path_words(path: &Option<PathBuf>) -> String {
    path.as_ref().map(|path| path.display().to_string()).unwrap_or_default()
}

/// People write `~` for their own folder.
fn full(text: &str) -> PathBuf {
    match text.strip_prefix("~/") {
        Some(rest) => crate::state::home().join(rest),
        None => text.into(),
    }
}

fn file(text: &str) -> Result<Option<PathBuf>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    let path = full(text);
    if path.is_absolute() && path.is_file() {
        Ok(Some(path))
    } else {
        Err("There is no such program. Write its full path.".into())
    }
}

/// On these screens a game can be in focus.
pub fn fits(tab: Tab) -> bool {
    matches!(tab, Tab::Library | Tab::Search | Tab::You)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::state::yours_tests;
    use onlauncher_core::achievements::Achievements;

    /// The options of a game, once it is known what works for it.
    pub fn open(launch: LaunchTarget, source: Source, no: Option<&str>) -> App {
        let mut app = yours_tests::page(Achievements::None, 0);
        let mut game = app.games[0].clone();
        (game.launch, game.source) = (launch, source);
        app.receive(Msg::Library(vec![game.clone()]));
        app.open_options(&Worker::default());
        let able = || no.map_or(Ok(()), |no| Err(no.to_owned()));
        let abilities = Abilities {
            way: library::way(&game),
            extras: able(),
            gamemode: able(),
            gamescope: able(),
            windows: matches!(game.launch, LaunchTarget::Exe { .. }),
        };
        let runners = vec![Runner { name: "GE-Proton10-1".into(), path: "/none/ge".into() }];
        app.receive(Msg::Options(game.id, News::Known { abilities, runners, emulators: vec![], shortcut: false }));
        app
    }

    pub fn own() -> App {
        open(LaunchTarget::Exe { path: "/none/cake.exe".into(), args: vec![] }, Source::Local, None)
    }

    fn go(app: &mut App, actions: &[Action]) {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
    }

    fn at(app: &App) -> (Section, bool, Row) {
        let options = app.options.as_ref().unwrap();
        (options.section, options.inside, options.row())
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_time_is_only_said_when_somebody_wants_that() {
        let mut app = own();
        let id = app.options.as_ref().unwrap().game.id.clone();
        assert_eq!(app.control(Row::Remind), Control::Choice("Off".into()));
        app.act(Action::Option(Spot::Part(Row::Remind, 1)), &Worker::default());
        app.act(Action::Option(Spot::Part(Row::Remind, 1)), &Worker::default());
        assert_eq!(app.control(Row::Remind), Control::Choice("After 1 hour".into()));
        assert_eq!(app.config.start(&id).remind, Some(60));
        go(&mut app, &[Action::Shelf]);
        assert!(app.config.start(&id).is_usual());
    }

    #[test]
    fn a_program_has_everything_and_x_puts_it_back() {
        use Action::{Accept, Back, Down, Left, Right, Shelf};
        let mut app = own();
        go(&mut app, &[Down, Right, Down]);
        assert_eq!(at(&app), (Section::Picture, true, Row::Limit));
        go(&mut app, &[Right, Right, Down, Right, Down, Accept]);
        let id = app.options.as_ref().unwrap().game.id.clone();
        let chosen = app.config.start(&id);
        assert_eq!(chosen.gamescope, Some(Gamescope { width: 1280, height: 720, fps: 40 }));
        assert!(chosen.gamemode && app.is_set(Row::Performance));
        go(&mut app, &[Shelf, Action::Up, Shelf, Action::Up, Shelf]);
        assert!(app.config.start(&id).is_usual());
        // Left of the slider's end is its end, and back leaves the panel, then the options.
        go(&mut app, &[Left]);
        assert_eq!(at(&app), (Section::Picture, true, Row::Limit));
        go(&mut app, &[Back]);
        assert!(!at(&app).1);
        go(&mut app, &[Down, Right, Right]);
        assert_eq!(app.config.start(&id).runner, Some("/none/ge".into()));
        go(&mut app, &[Back, Back]);
        assert!(app.options.is_none() && app.page_open);
    }

    #[test]
    fn words_are_written_and_checked() {
        let mut app = own();
        go(&mut app, &[Action::Accept, Action::Accept]);
        app.typed("-windowed \"two words\"");
        go(&mut app, &[Action::Play]);
        assert_eq!(app.chosen().args, ["-windowed", "two words"]);
        go(&mut app, &[Action::Down, Action::Accept]);
        app.typed("/none/there");
        go(&mut app, &[Action::Play]);
        assert!(app.chosen().beside.is_none() && app.toast.is_some());
    }

    #[test]
    fn stores_and_anticheat_have_their_limits() {
        let steam = LaunchTarget::Uri("steam://rungameid/7".into());
        let mut app = open(steam.clone(), Source::Steam, None);
        assert_eq!(app.control(Row::Args), Control::Button("Set in Steam"));
        go(&mut app, &[Action::Down, Action::Right, Action::Down, Action::Right]);
        assert!(app.chosen().is_usual());
        let reason = "onlauncher leaves this game as it is, because it uses BattlEye.";
        let mut app = open(steam, Source::Steam, Some(reason));
        assert_eq!(app.stopped(Row::Numbers).as_deref(), Some("Left as it is, because it uses BattlEye"));
        go(&mut app, &[Action::Down, Action::Accept, Action::Accept]);
        assert!(app.chosen().is_usual());
        let app = open(LaunchTarget::Uri("epic://cake".into()), Source::Epic, None);
        assert_eq!(app.options.as_ref().unwrap().rows_of(Section::Picture), [Row::Numbers]);
        assert_eq!(brief("Gamescope is not installed."), "Needs Gamescope");
        let app = open(LaunchTarget::Uri(String::new()), Source::Minecraft, None);
        assert!(app.options.is_none());
    }

    #[test]
    fn nobody_plays_while_the_saves_are_put_back() {
        let mut app = own();
        let id = app.options.as_ref().unwrap().game.id.clone();
        app.saving = vec![id.clone()];
        go(&mut app, &[Action::Play]);
        assert!(app.options.is_some() && !app.launching && app.playing.is_none());
        assert!(app.toast.as_ref().is_some_and(|(words, _)| words.contains("being copied")));
        // Closing the options and opening them again changes nothing about that.
        go(&mut app, &[Action::Back]);
        app.open_options(&Worker::default());
        app.options.as_mut().unwrap().saves = Some(Err("No.".into()));
        assert_eq!(app.stopped(Row::Restore).as_deref(), Some("Copying"));
        go(&mut app, &[Action::Play]);
        assert!(!app.launching);
        app.receive(Msg::Options(id.clone(), News::Restored(Ok(None), false)));
        assert!(
            app.saving.is_empty()
                && app.toast.as_ref().is_some_and(|(words, _)| words.contains("too old to be checked"))
        );
        // And the other way around.
        app.playing = Some(id);
        assert!(app.stopped(Row::Restore).is_some_and(|words| words.starts_with("Close")));
        app.playing = None;
        go(&mut app, &[Action::Play]);
        assert!(app.launching);
    }

    #[test]
    fn a_program_closes_only_after_two_presses() {
        let mut app = own();
        let id = app.options.as_ref().unwrap().game.id.clone();
        assert!(
            !app.options.as_ref().unwrap().rows_of(Section::Start).contains(&Row::Crowd),
            "not while there is room"
        );
        let desk = app.quick.desk.clone();
        app.receive(Msg::Options(id, News::Crowd(desk.crowd())));
        assert_eq!(app.words(Row::Crowd), "Only 3.2 GB of memory is free");
        let options = app.options.as_mut().unwrap();
        (options.section, options.inside, options.row) = (Section::Start, true, Some(Row::Crowd));
        let running = || desk.crowd().unwrap().programs.len();
        // The first answer to the question changes nothing.
        go(&mut app, &[Action::Accept, Action::Accept, Action::Accept]);
        assert!(app.choices.is_none() && app.toast.is_none());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(running(), 2);
        go(&mut app, &[Action::Accept, Action::Accept, Action::Down, Action::Accept]);
        assert!(app.toast.as_ref().is_some_and(|(words, _)| crate::words::say(words) == "Firefox was asked to close"));
        let since = std::time::Instant::now();
        while running() > 1 && since.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(desk.crowd().unwrap().programs[0].name, "blender");
        assert!(app.options.is_some());
    }

    #[test]
    fn a_copy_comes_back_only_after_a_question() {
        let mut app = own();
        let id = app.options.as_ref().unwrap().game.id.clone();
        let saves = Saves { places: vec!["/none/saves".into()], changed: None };
        let copy =
            |at| Backup { folder: "/none/copy".into(), at, reason: Reason::Asked, files: 2, bytes: 9, checked: true };
        app.receive(Msg::Options(id, News::Saves(Ok(saves), vec![copy(1_800_000_000), copy(1_700_000_000)])));
        let options = app.options.as_mut().unwrap();
        (options.section, options.inside, options.row, options.looked) =
            (Section::Saves, true, Some(Row::Restore), true);
        go(&mut app, &[Action::Right, Action::Accept]);
        assert_eq!(app.control(Row::Restore), Control::Asked(0));
        // The first answer changes nothing, and so does going back.
        go(&mut app, &[Action::Accept]);
        assert!(app.saving.is_empty());
        go(&mut app, &[Action::Accept, Action::Right, Action::Back]);
        assert!(app.saving.is_empty() && app.options.as_ref().unwrap().asked.is_none());
        assert_eq!(app.options.as_ref().unwrap().backup, 1);
        go(&mut app, &[Action::TabStep(1), Action::Left]);
        assert_eq!((app.options.is_some(), app.options.as_ref().unwrap().backup), (true, 0));
    }
}
