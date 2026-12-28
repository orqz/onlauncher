//! Add games: opening folders, the questions about some files, and the actions for each entry.
use super::{Action, App, Entry, Opening, Question, Row, Tab, home, moved, name_of, scout::Scout};
use crate::{
    sound::Cue,
    worker::{Msg, Worker},
};
use bevy::platform::collections::HashMap;
use onlauncher_core::{
    library::{self, Added, Kind, Peek},
    *,
};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// Rows above and below the selected one that are scanned.
const AROUND: usize = 5;
/// Seconds the selection has to rest before anything is scanned.
const REST: f32 = 0.12;

#[derive(Default)]
pub struct Browse {
    /// The button in focus. None is the list.
    pub button: Option<usize>,
    /// The part that was just pressed without a pointer: a button, or None for the list.
    pub tap: Option<Option<usize>>,
    /// The last thing that was added.
    pub joined: Option<Joined>,
    /// The scan results, with their round.
    looks: HashMap<PathBuf, (u64, Peek)>,
    /// Goes up when something is added or removed, since that can change the results.
    round: u64,
    scout: Scout,
}

pub struct Joined {
    pub path: PathBuf,
    pub at: Instant,
}

impl Browse {
    pub fn look(&self, path: &Path) -> Option<&Peek> {
        self.looks.get(path).map(|(_, look)| look)
    }

    pub fn receive(&mut self, path: PathBuf, round: u64, look: Peek) {
        if round == self.round + 1 {
            self.looks.insert(path, (round, look));
        }
    }

    /// An old result stays until there is a newer one.
    fn outdated(&self, path: &Path) -> bool {
        self.looks.get(path).is_none_or(|(round, _)| *round != self.round + 1)
    }
}

/// The action of a button next to the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    /// Adds a folder with this many games.
    AddAll(usize),
    AddFolder,
    Add,
    /// Already in the library as part of a folder.
    Included,
    Open,
    Up,
    Remove,
    /// Answers the question.
    Answer,
    Cancel,
}

/// Why something is in the library.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Known {
    No,
    Added,
    /// A parent folder was added.
    Within,
}

impl App {
    /// The folder or file that the left side describes.
    pub fn subject(&self) -> Option<&Path> {
        match &self.question {
            Some(Question::GameOrEmulator(path) | Question::EmulatorConsole(path) | Question::RomConsole(path)) => {
                return Some(path);
            }
            None => {}
        }
        match self.rows.get(self.row)? {
            Row::Up => self.folder.as_deref(),
            Row::Entry(entry) => Some(&entry.path),
        }
    }

    pub fn known(&self, path: &Path) -> Known {
        let config = &self.config;
        let mut single = config.rom_dirs.iter().chain(&config.local_games).chain(config.emulators.values());
        if single.any(|added| added == path) {
            return Known::Added;
        }
        let program = self.browse.look(path).and_then(|look| look.program.as_ref());
        if program.is_some_and(|program| config.local_games.contains(program)) {
            return Known::Added;
        }
        // A folder of ROMs does not include its programs.
        let game = self.browse.look(path).is_some_and(|look| match look.kind {
            Kind::Folder => look.games > 0 && look.program.is_none(),
            Kind::Game | Kind::Disc => true,
            _ => false,
        });
        if game && config.rom_dirs.iter().any(|dir| path.starts_with(dir)) { Known::Within } else { Known::No }
    }

    /// The buttons for what is selected, the main one first.
    pub fn choices(&self) -> Vec<Choice> {
        if self.question.is_some() {
            return vec![Choice::Answer, Choice::Cancel];
        }
        let Some(path) = self.subject() else { return vec![] };
        let (up, folder) = match self.rows.get(self.row) {
            Some(Row::Entry(entry)) => (false, entry.folder),
            _ => (true, true),
        };
        let known = self.known(path);
        if !folder {
            return match known {
                Known::No => vec![Choice::Add],
                Known::Added => vec![Choice::Remove],
                Known::Within => vec![Choice::Included],
            };
        }
        let go = if up { Choice::Up } else { Choice::Open };
        match (known, self.browse.look(path)) {
            (Known::Added, _) => vec![go, Choice::Remove],
            (Known::Within, _) => vec![go],
            (_, Some(look)) if look.games > 0 && !look.more => vec![Choice::AddAll(look.games), go],
            (_, Some(Peek { kind: Kind::Refused(_), .. })) => vec![go],
            // Nothing to add, or the top of a drive.
            _ if up && self.rows.len() == 1 || path.parent().is_none() => vec![go],
            _ => vec![go, Choice::AddFolder],
        }
    }

    /// Scans what is on screen, the selection first. Scans nothing while another screen is open.
    pub(super) fn look_around(&mut self, worker: &Worker) {
        let mut wanted = vec![];
        if self.tab == Tab::Add && self.question.is_none() {
            // Running scans may go on while the selection moves.
            if self.settle < REST {
                return;
            }
            let near = self.row.saturating_sub(AROUND)..(self.row + AROUND + 1).min(self.rows.len());
            let near = self.rows[near].iter().filter_map(|row| match row {
                Row::Up => None,
                Row::Entry(entry) => Some(&*entry.path),
            });
            for path in self.subject().into_iter().chain(near) {
                if self.browse.outdated(path) && !wanted.iter().any(|known| known == path) {
                    wanted.push(path.to_owned());
                }
            }
        }
        // The scout's rounds start at 1.
        self.browse.scout.send(wanted, self.browse.round + 1, &self.config, worker);
    }

    pub(super) fn act_add(&mut self, action: Action, worker: &Worker) {
        let before = (self.row, self.answer);
        self.browse.tap = match action {
            Action::Accept => Some(self.browse.button),
            Action::Play => Some(Some(0)),
            _ => self.browse.tap,
        };
        self.browse_on(action, worker);
        if (self.row, self.answer) != before {
            self.settle = 0.0;
        }
    }

    fn browse_on(&mut self, action: Action, worker: &Worker) {
        let choices = self.choices();
        let focus = self.browse.button.map(|at| at.min(choices.len().saturating_sub(1)));
        let press = match (action, focus) {
            (Action::Left, None) if !choices.is_empty() => {
                self.browse.button = Some(0);
                return;
            }
            (Action::Left, Some(at)) if at > 0 => {
                self.browse.button = Some(at - 1);
                return;
            }
            (Action::Left, _) => {
                self.menu = true;
                return;
            }
            (Action::Right, Some(at)) => {
                self.browse.button = Some(at + 1).filter(|next| *next < choices.len());
                return;
            }
            (Action::Back, Some(_)) => {
                self.browse.button = None;
                return;
            }
            (Action::Accept, Some(at)) | (Action::Side(at), _) => Some(at),
            (Action::Play, _) => Some(0),
            _ => None,
        };
        if let Some(choice) = press {
            if let Some(choice) = choices.get(choice) {
                self.choose_side(*choice, worker);
            }
            return;
        }
        if let Some(question) = self.question.clone() {
            return self.act_question(question, action, worker);
        }
        if let Some(row) = moved(self.row, self.rows.len(), action) {
            self.row = row;
            if matches!(action, Action::Pick(_)) {
                self.browse.button = None;
            }
            return;
        }
        match action {
            Action::Back if self.opening.is_some() => self.opening = None,
            Action::Back => match self.trail.last().cloned() {
                Some(Some(folder)) => self.open_folder(folder, false, worker),
                Some(None) => self.show_places(),
                None => self.tab = Tab::Library,
            },
            Action::Accept | Action::Pick(_) => self.choose_row(worker),
            _ => {}
        }
    }

    fn choose_row(&mut self, worker: &Worker) {
        if self.opening.is_some() {
            return;
        }
        match self.rows.get(self.row) {
            Some(Row::Up) => self.leave_folder(worker),
            Some(Row::Entry(Entry { path, folder: true })) => self.open_folder(path.clone(), true, worker),
            Some(Row::Entry(entry)) => {
                let path = entry.path.clone();
                match self.known(&path) {
                    Known::No => self.add(path, worker),
                    _ => self.say("This is in your library already"),
                }
            }
            None => {}
        }
    }

    fn choose_side(&mut self, choice: Choice, worker: &Worker) {
        let Some(path) = self.subject().map(PathBuf::from) else { return };
        match choice {
            Choice::AddAll(_) | Choice::AddFolder | Choice::Add => self.add(path, worker),
            Choice::Remove => self.remove(&path, worker),
            Choice::Open | Choice::Up | Choice::Included => self.choose_row(worker),
            Choice::Answer => {
                if let Some(question) = self.question.clone() {
                    self.act_question(question, Action::Accept, worker);
                }
            }
            Choice::Cancel => {
                if let Some(question) = self.question.clone() {
                    self.browse.button = None;
                    self.act_question(question, Action::Back, worker);
                }
            }
        }
    }

    /// The number of answers to the open question.
    pub fn answers(&self) -> usize {
        match self.question {
            Some(Question::GameOrEmulator(_)) => 2,
            Some(_) => emulators::consoles().count(),
            None => 0,
        }
    }

    pub(super) fn ask(&mut self, question: Question, answer: usize) {
        self.question = Some(question);
        self.answer = answer;
        self.browse.button = None;
    }

    fn act_question(&mut self, question: Question, action: Action, worker: &Worker) {
        if let Some(answer) = moved(self.answer, self.answers(), action) {
            self.answer = answer;
            self.browse.button = self.browse.button.filter(|_| !matches!(action, Action::Pick(_)));
            return;
        }
        match (action, question) {
            (Action::Back, Question::EmulatorConsole(path)) => self.ask(Question::GameOrEmulator(path), 1),
            (Action::Back, _) => self.question = None,
            (Action::Accept | Action::Pick(_), Question::GameOrEmulator(path)) => {
                if self.answer == 1 {
                    return self.ask(Question::EmulatorConsole(path), 0);
                }
                self.question = None;
                library::add_game(&path, &mut self.config);
                self.added(&path, "Added to your library".into(), worker);
            }
            (Action::Accept | Action::Pick(_), Question::EmulatorConsole(path)) => {
                let Some((id, console)) = emulators::consoles().nth(self.answer) else { return };
                self.question = None;
                match emulators::use_for_console(id, &path, &mut self.config) {
                    Ok(()) => {
                        // It may have been added as a game by mistake.
                        self.config.local_games.retain(|game| *game != path);
                        self.added(
                            &path,
                            format!("{console} games now open with {}", crate::words::name(&name_of(&path))),
                            worker,
                        );
                    }
                    Err(error) => self.fail(error),
                }
            }
            (Action::Accept | Action::Pick(_), Question::RomConsole(path)) => {
                let Some((id, _)) = emulators::consoles().nth(self.answer) else { return };
                self.question = None;
                self.config.rom_systems.insert(path.to_string_lossy().into_owned(), id.into());
                self.add(path, worker);
            }
            _ => {}
        }
    }

    fn open_folder(&mut self, path: PathBuf, deeper: bool, worker: &Worker) {
        self.opening = Some(Opening { path: path.clone(), deeper, since: Instant::now() });
        worker.run(move || {
            let entries = list(&path);
            Msg::Folder(path, entries)
        });
    }

    pub(super) fn show_folder(&mut self, path: PathBuf, entries: Option<Vec<Entry>>) {
        // The answer is for a folder that the user has already left.
        let Some(opening) = self.opening.take_if(|o| o.path == path) else { return };
        let left = self.folder.replace(path);
        self.browse.button = None;
        if opening.deeper {
            self.trail.push(left.clone());
        } else if self.trail.last() == Some(&self.folder) {
            self.trail.pop();
        }
        self.locked = entries.is_none();
        if self.locked {
            self.cue = Some(Cue::Error);
        }
        let entries = entries.unwrap_or_default();
        // Files may have changed since the last time.
        for entry in &entries {
            if let Some((round, _)) = self.browse.looks.get_mut(&entry.path) {
                *round = 0;
            }
        }
        self.rows = std::iter::once(Row::Up).chain(entries.into_iter().map(Row::Entry)).collect();
        self.row =
            if opening.deeper { None } else { self.row_of(left.as_deref()) }.unwrap_or(1).min(self.rows.len() - 1);
        self.settle = 0.0;
    }

    fn show_places(&mut self) {
        let left = self.folder.take();
        self.trail.clear();
        self.locked = false;
        self.rows = places(&self.config);
        self.row = self.row_of(left.as_deref()).unwrap_or(0);
        self.browse.button = None;
        self.settle = 0.0;
    }

    fn row_of(&self, wanted: Option<&Path>) -> Option<usize> {
        self.rows.iter().position(|row| matches!(row, Row::Entry(e) if Some(&*e.path) == wanted))
    }

    fn leave_folder(&mut self, worker: &Worker) {
        match self.folder.as_ref().and_then(|f| f.parent()).map(PathBuf::from) {
            Some(parent) => self.open_folder(parent, false, worker),
            None => self.show_places(),
        }
    }

    fn add(&mut self, path: PathBuf, worker: &Worker) {
        if let Some(program) = self.browse.look(&path).and_then(|look| look.program.clone()) {
            return self.ask(Question::GameOrEmulator(program), 0);
        }
        let message = match library::add_path(&path, &mut self.config) {
            Ok(Added::Game | Added::RomFolder) => "Added to your library".into(),
            Ok(Added::Emulator(emulator)) => format!("{emulator} is ready to use"),
            Ok(Added::GameOrEmulator(path)) => return self.ask(Question::GameOrEmulator(path), 0),
            Ok(Added::WhichConsole(path)) => return self.ask(Question::RomConsole(path), 0),
            Err(error) => return self.fail(error),
        };
        self.added(&path, message, worker);
    }

    fn added(&mut self, path: &Path, message: String, worker: &Worker) {
        self.cue = Some(Cue::Choose);
        self.browse.joined = Some(Joined { path: path.into(), at: Instant::now() });
        self.say(message);
        self.changed_library(worker);
    }

    fn remove(&mut self, path: &Path, worker: &Worker) {
        let program = self.browse.look(path).and_then(|look| look.program.clone());
        let mut forget = |path: &Path| library::forget(path, &mut self.config);
        // Either the folder was added or the game in it.
        if !forget(path) && !program.is_some_and(|program| forget(&program)) {
            return;
        }
        self.cue = Some(Cue::Shelf);
        self.browse.joined = None;
        self.say("Removed. The files are still there.");
        self.changed_library(worker);
    }

    fn changed_library(&mut self, worker: &Worker) {
        self.browse.round += 1;
        if self.folder.is_none() {
            let at = self.subject().map(PathBuf::from);
            self.rows = places(&self.config);
            self.row = self.row_of(at.as_deref()).unwrap_or(self.row.min(self.rows.len().saturating_sub(1)));
        }
        self.browse.button = self.browse.button.filter(|at| *at < self.choices().len());
        self.save();
        self.rescan(worker);
    }
}

/// Starting places: common folders, then drives, then what was added before.
pub fn places(config: &Config) -> Vec<Row> {
    let home = home();
    let common = ["Games", "Downloads", "Desktop", "Documents"].map(|folder| home.join(folder));
    let mut places = vec![home];
    places.extend(common);
    #[cfg(windows)]
    places.extend((b'C'..=b'Z').map(|d| PathBuf::from(format!("{}:\\", d as char))));
    #[cfg(not(windows))]
    places.extend(["/", "/mnt", "/media", "/run/media", "/Volumes", "/Applications"].map(PathBuf::from));
    places.retain(|path| path.is_dir());
    // Even when they are gone, so that they can still be removed.
    for path in config.rom_dirs.iter().chain(&config.local_games).chain(config.emulators.values()) {
        if !places.contains(path) {
            places.push(path.clone());
        }
    }
    places.into_iter().map(|path| Row::Entry(entry(path))).collect()
}

fn entry(path: PathBuf) -> Entry {
    // A Mac program is a folder, but is picked like a file.
    let folder = path.is_dir() && path.extension().is_none_or(|e| e != "app");
    Entry { path, folder }
}

/// Folders first, then files. Leaves out hidden files and those that are never games.
fn list(path: &Path) -> Option<Vec<Entry>> {
    const SKIP: [&str; 16] = [
        "dll", "txt", "ini", "log", "dat", "json", "xml", "png", "jpg", "ico", "pdf", "html", "sys", "msi", "url",
        "lnk",
    ];
    let mut entries: Vec<_> = std::fs::read_dir(path)
        .ok()?
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with(['.', '$']))
        .map(|e| entry(e.path()))
        .filter(|e| {
            let kind = e.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            e.folder || !SKIP.contains(&kind.as_str())
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.folder, e.path.to_string_lossy().to_lowercase()));
    Some(entries)
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;
    use super::*;
    use bevy::prelude::default;

    fn selected(app: &App) -> String {
        match app.rows.get(app.row) {
            Some(Row::Entry(entry)) => name_of(&entry.path),
            Some(Row::Up) => "up".into(),
            None => "nothing".into(),
        }
    }

    #[test]
    fn browsing_keeps_the_place() {
        let root = std::env::temp_dir().join(format!("onlauncher-browse-{}", std::process::id()));
        for folder in ["a", "b/inner", "c"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::fs::write(root.join("b/readme.txt"), "").unwrap();
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, ..default() };
        app.rows = vec![Row::Entry(Entry { path: root.clone(), folder: true })];

        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.rows.len()), ("a", 4));
        go(&mut app, &worker, &[Action::Down, Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.rows.len()), ("inner", 2));
        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.rows.len(), app.locked), ("up", 1, false));
        go(&mut app, &worker, &[Action::Back]);
        assert_eq!(selected(&app), "inner");
        // The row for going up has the same result as going back.
        go(&mut app, &worker, &[Action::Up, Action::Accept]);
        assert_eq!((selected(&app).as_str(), app.trail.len()), ("b", 1));
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.folder.is_none() && app.trail.is_empty());
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.tab == Tab::Library);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Waits until the selection was scanned.
    fn wait_for_look(app: &mut App, worker: &Worker) {
        let start = Instant::now();
        app.settle = 1.0;
        while app.subject().is_some_and(|path| app.browse.look(path).is_none()) && start.elapsed().as_secs() < 5 {
            app.look_around(worker);
            worker.take(4).into_iter().for_each(|msg| app.receive(msg));
        }
    }

    #[test]
    fn a_folder_of_games_is_added_and_removed() {
        let root = std::env::temp_dir().join(format!("onlauncher-add-{}", std::process::id()));
        for name in ["Game Boy Advance/One.gba", "Game Boy Advance/Two.gba", "Saves/One.sav"] {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, config: default(), ..default() };
        app.rows = vec![Row::Entry(Entry { path: root.clone(), folder: true })];
        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!(app.choices(), [Choice::Open, Choice::AddFolder]);
        wait_for_look(&mut app, &worker);
        assert_eq!(app.choices(), [Choice::AddAll(2), Choice::Open]);

        go(&mut app, &worker, &[Action::Left, Action::Accept]);
        let folder = root.join("Game Boy Advance");
        assert_eq!((app.config.rom_dirs.clone(), app.known(&folder)), (vec![folder.clone()], Known::Added));
        assert_eq!(app.choices(), [Choice::Open, Choice::Remove]);
        // Games inside belong to the folder and can't be removed one by one.
        go(&mut app, &worker, &[Action::Accept]);
        assert_eq!(selected(&app), "One.gba");
        wait_for_look(&mut app, &worker);
        assert_eq!(app.choices(), [Choice::Included]);
        go(&mut app, &worker, &[Action::Back]);
        assert_eq!((selected(&app).as_str(), app.browse.button), ("Game Boy Advance", None));
        go(&mut app, &worker, &[Action::Left, Action::Right, Action::Accept]);
        assert!(app.config.rom_dirs.is_empty() && folder.join("One.gba").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_focus_goes_through_the_buttons_to_the_menu() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, config: default(), ..default() };
        app.rows = vec![Row::Entry(Entry { path: "/cakes/old".into(), folder: true })];
        go(&mut app, &worker, &[Action::Left, Action::Right]);
        assert_eq!(app.browse.button, Some(1));
        go(&mut app, &worker, &[Action::Right]);
        assert_eq!(app.browse.button, None);
        go(&mut app, &worker, &[Action::Left, Action::Back]);
        assert!(app.browse.button.is_none() && app.tab == Tab::Add);
        go(&mut app, &worker, &[Action::Left, Action::Left]);
        assert!(app.menu);
    }

    #[test]
    fn missing_folders_and_late_answers() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, ..default() };
        app.open_folder("/no/such/folder".into(), true, &worker);
        app.receive(Msg::Folder("/other".into(), Some(vec![])));
        assert!(app.folder.is_none());
        app.receive(Msg::Folder("/no/such/folder".into(), list(Path::new("/no/such/folder"))));
        assert!(app.locked && app.rows.len() == 1);
    }

    #[test]
    fn questions_go_back_one_step() {
        let worker = Worker::default();
        let mut app = App { tab: Tab::Add, ..default() };
        app.ask(Question::GameOrEmulator("cake".into()), 0);
        go(&mut app, &worker, &[Action::Down, Action::Down, Action::Accept]);
        assert_eq!(app.question, Some(Question::EmulatorConsole("cake".into())));
        go(&mut app, &worker, &[Action::PageStep(1), Action::Back]);
        assert_eq!((app.question.clone(), app.answer), (Some(Question::GameOrEmulator("cake".into())), 1));
        go(&mut app, &worker, &[Action::Back]);
        assert!(app.question.is_none() && app.tab == Tab::Add);
    }
}
