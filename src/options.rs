//! The options of one game: how it starts, its picture, its runner, and its saves.
//!
//! They belong to the copy that starts, which is not always the entry in the list. A row that can't be used here stays
//! and shows the reason. One that makes no sense for this game is left out.
use crate::{
    choices::{Job, entry},
    parts::Icon,
    sound::Cue,
    state::{Action, App, Tab},
    worker::{Msg, PANICKED, Worker, catch},
    writing::Blank,
};
use onlauncher_core::{
    Gamescope, StartOptions,
    emulators::Candidate,
    library::{Abilities, Runner, suggest::size},
    play::Crowd,
    saves::{self, Backup, Reason, Saves},
    *,
};
use std::path::PathBuf;

mod rows;
#[cfg(test)]
pub mod tests;

pub use rows::{Control, Row, Section};
use rows::{LIMITS, REMIND, SIZES, files, shown};

/// A part of the screen that can be clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Section(Section),
    Row(Row),
    /// The arrows of a choice or the answers to a question, from left to right.
    Part(Row, usize),
    /// The slider, in hundredths of its length.
    Slide(u32),
}

/// Results of the work in the background.
pub enum News {
    Known {
        abilities: Abilities,
        runners: Vec<Runner>,
        emulators: Vec<Candidate>,
        shortcut: bool,
    },
    Saves(Result<Saves, String>, Vec<Backup>),
    Copied(Result<Option<Backup>, String>),
    /// The second value is whether damage would have been detected.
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
    /// None until it is known.
    abilities: Option<Abilities>,
    runners: Vec<Runner>,
    emulators: Vec<Candidate>,
    shortcut: bool,
    crowd: Option<Crowd>,
    saves: Option<Result<Saves, String>>,
    /// The search for the saves has started, which may take a while.
    looked: bool,
    backups: Vec<Backup>,
    /// The selected backup.
    backup: usize,
    asked: Option<usize>,
    /// Pressed without a pointer, so that the button still moves.
    pub tap: bool,
}

const LONGEST: usize = 400;

impl App {
    /// The copy of a game that starts and whose options count.
    fn to_start<'a>(&'a self, game: &'a Game) -> &'a Game {
        self.stock.entries.to_start(game, &self.config)
    }

    pub(crate) fn open_options(&mut self, worker: &Worker) {
        // They can start other programs and restore old saves.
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

    pub(crate) fn receive_options(&mut self, id: &str, news: News) {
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

    /// Looks for the saves only when somebody opens them, as that can mean a download.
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

    /// The options of the game that are open.
    pub fn chosen(&self) -> StartOptions {
        self.options.as_ref().map(|options| self.config.start(&options.game.id)).unwrap_or_default()
    }

    fn set_option(&mut self, change: impl FnOnce(&mut StartOptions)) {
        let Some(id) = self.options.as_ref().map(|options| options.game.id.clone()) else { return };
        let mut chosen = self.config.start(&id);
        change(&mut chosen);
        // A Gamescope without a size and a limit does nothing.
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

    /// Runs the action of the row.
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
                        catch(|| saves::back_up(&game, &config, Reason::Asked)).unwrap_or_else(|| Err(PANICKED.into()));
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
            let done = catch(|| saves::restore(&game, &config, &copy)).unwrap_or_else(|| Err(PANICKED.into()));
            Msg::Options(game.id, News::Restored(done, copy.checked))
        });
    }

    /// Lists the programs that take much memory.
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

    /// Asks first, as a program may lose unsaved work.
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
        worker.stream(move |send| {
            if let Err(problem) = desk.close(&program) {
                return send(Msg::Options(id, News::Stayed(problem)));
            }
            send(Msg::Options(id.clone(), News::Crowd(None)));
            // It takes a moment until the memory is free.
            std::thread::sleep(std::time::Duration::from_secs(3));
            send(Msg::Options(id, News::Crowd(desk.crowd())));
        });
    }

    fn look_again(&mut self) {
        if let Some(options) = &mut self.options {
            (options.saves, options.looked) = (None, false);
        }
    }

    /// Lets the user type the value of a row. Invalid values are not saved.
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
}

fn path_words(path: &Option<PathBuf>) -> String {
    path.as_ref().map(|path| path.display().to_string()).unwrap_or_default()
}

/// `~` stands for the home folder.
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

/// Whether a game can be in focus on this screen.
pub fn fits(tab: Tab) -> bool {
    matches!(tab, Tab::Library | Tab::Search | Tab::You)
}
