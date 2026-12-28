//! The rows of a game's options, with their values and texts.
use super::Options;
use crate::{
    state::{App, date},
    words::name,
};
use onlauncher_core::{
    history::Date,
    library::{Cannot, Way, suggest::size},
    saves::Reason,
    *,
};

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

/// The control at the right end of a row.
#[derive(Clone, PartialEq, Debug)]
pub enum Control {
    Nothing,
    Switch(bool),
    /// From 0 to 1, and its text.
    Slider(f32, String),
    /// One of several, changed with left and right.
    Choice(String),
    /// Text that is typed.
    Words(String),
    Button(&'static str),
    /// Asks first. The number is the answer in focus.
    Asked(usize),
}

/// Frames per second. The first one is no limit.
pub(super) const LIMITS: [u32; 14] = [0, 30, 40, 48, 60, 72, 75, 90, 100, 120, 144, 165, 180, 240];

/// The first one is the size of the screen.
pub(super) const SIZES: [(u32, u32); 9] = [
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
pub(super) const REMIND: [u32; 7] = [0, 30, 60, 90, 120, 180, 240];

impl App {
    /// The values of a choice, and which one is selected.
    pub(super) fn picks(&self, row: Row) -> (Vec<String>, usize) {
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

    /// The reason why a row can't be used, in a few words.
    pub fn stopped(&self, row: Row) -> Option<String> {
        let options = self.options.as_ref()?;
        let saves = |need: bool| match &options.saves {
            None => Some("Looking for the saves".to_owned()),
            Some(Err(problem)) if need => Some(problem.clone()),
            _ if self.saving.contains(&options.game.id) => Some("Copying".into()),
            _ => None,
        };
        match row {
            Row::Folder | Row::Copy => return saves(true),
            Row::Args
            | Row::Shortcut
            | Row::Crowd
            | Row::Remind
            | Row::Place
            | Row::Keep
            | Row::Emulator
            | Row::Prefix => return None,
            Row::Restore if saves(false).is_some() => return saves(false),
            // It may still be starting, and then the running programs don't show it yet.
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
            // Only games started by a store have a reason other than anti-cheat.
            _ if abilities.way == Way::Store => return None,
            _ => &abilities.extras,
        };
        able.as_ref().err().map(brief)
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

    /// The small text below the name of a row.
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

    /// Whether the user changed this, so it can be reset.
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
}

impl Options {
    fn way(&self) -> Way {
        library::way(&self.game)
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// Whether only Steam can change this for the games it starts.
    pub(super) fn in_steam(&self, row: Row) -> bool {
        self.way() == Way::Steam && matches!(row, Row::Args | Row::Limit | Row::Size | Row::Performance | Row::Runner)
    }

    pub fn sections(&self) -> Vec<Section> {
        let all = [Section::Start, Section::Picture, Section::Compatibility, Section::Emulator, Section::Saves];
        all.into_iter().filter(|section| !self.rows_of(*section).is_empty()).collect()
    }

    pub fn rows(&self) -> Vec<Row> {
        self.rows_of(self.section)
    }

    pub(super) fn rows_of(&self, section: Section) -> Vec<Row> {
        let (way, linux) = (self.way(), cfg!(target_os = "linux"));
        let emulated = self.game.source == Source::Emulated;
        let windows = self.abilities.as_ref().is_some_and(|abilities| abilities.windows);
        let rows = [
            (Section::Start, Row::Args, way != Way::Store),
            (Section::Start, Row::Beside, way == Way::Here),
            (Section::Start, Row::Shortcut, linux),
            // Only there can something be shown on top of a game.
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

    /// The row in focus. The chosen one may be gone.
    pub fn row(&self) -> Row {
        let rows = self.rows();
        self.row.filter(|row| rows.contains(row)).or(rows.first().copied()).unwrap_or(Row::Args)
    }
}

/// The readable name of a program.
pub(super) fn shown(program: &str) -> String {
    let plain = program.strip_suffix("-bin").unwrap_or(program);
    let mut letters = plain.chars();
    let first = letters.next().map(|first| first.to_uppercase().collect::<String>()).unwrap_or_default();
    name(&(first + letters.as_str()))
}

/// A reason, short enough for a row.
fn brief(reason: &Cannot) -> String {
    match reason {
        Cannot::Elsewhere => "This only works on Linux so far".into(),
        Cannot::Protected(name) => format!("Left as it is, because it uses {name}"),
        Cannot::Unchecked => "Left as it is, because it could not be checked for anti-cheat".into(),
        Cannot::Missing(tool) => format!("Needs {tool}"),
    }
}

pub(super) fn files(count: usize) -> String {
    format!("{count} file{}", if count == 1 { "" } else { "s" })
}

/// A day in the middle of a sentence.
fn said(when: u64) -> String {
    let today = Date::today();
    match Date::of(when) {
        date if date == today => "today".into(),
        date if date == today.plus(-1) => "yesterday".into(),
        _ => date(when),
    }
}

/// With the time, to tell two copies of one day apart.
fn moment(when: u64) -> String {
    let (hour, minute) = history::time_of_day(when);
    format!("{}, {hour:02}:{minute:02}", date(when))
}
