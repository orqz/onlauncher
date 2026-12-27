//! What this screen says about folders and files. No drawing here.
use crate::{
    parts::Icon,
    state::{App, Choice, Known, Question, Row, home},
    words,
};
use onlauncher_core::{
    emulators,
    library::{Kind, Peek},
};
use std::path::Path;

/// A name for people, not the path.
pub fn label(path: &Path) -> String {
    if path == home() {
        return "Home".into();
    }
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None if path == Path::new("/") => "This computer".into(),
        None => path.display().to_string(),
    }
}

/// Names of folders are never translated, but ours for the two special ones are.
fn shown(label: String) -> String {
    if matches!(&*label, "Home" | "This computer") { label } else { words::name(&label) }
}

/// The same without the file type, for the large title.
fn title(path: &Path, folder: bool) -> String {
    let kind = path.extension().unwrap_or_default().to_string_lossy();
    // Version numbers and the like are not file types.
    let real = (1..=8).contains(&kind.len())
        && kind.chars().all(|c| c.is_ascii_alphanumeric())
        && kind.chars().any(|c| c.is_ascii_alphabetic());
    match path.file_stem() {
        Some(name) if real && !folder => name.to_string_lossy().into_owned(),
        _ => label(path),
    }
}

/// The last few folders of a path, such as "Home › Games › Old".
fn trail(path: &Path) -> String {
    const MOST: usize = 3;
    let home = home();
    let mut names = vec![];
    for folder in path.ancestors() {
        if names.len() == MOST {
            names.push("…".into());
            break;
        }
        names.push(shown(shorten(&label(folder), 22)));
        if folder == home {
            break;
        }
    }
    names.reverse();
    names.join(" › ")
}

fn shorten(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        return name.into();
    }
    name.chars().take(most - 1).collect::<String>().trim_end().to_owned() + "…"
}

/// One row of the list.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub icon: Icon,
    pub name: String,
    /// Only when there is something to say.
    pub tag: Option<String>,
}

pub fn count(app: &App) -> usize {
    if app.question.is_some() { app.answers() } else { app.rows.len() }
}

pub fn selected(app: &App) -> usize {
    let at = if app.question.is_some() { app.answer } else { app.row };
    at.min(count(app).saturating_sub(1))
}

pub fn item(app: &App, index: usize) -> Option<Item> {
    let item = |icon, name: &str, tag: Option<&str>| Item { icon, name: name.into(), tag: tag.map(String::from) };
    match &app.question {
        Some(Question::GameOrEmulator(_)) if index == 0 => return Some(item(Icon::Program, "Game", None)),
        Some(Question::GameOrEmulator(_)) => return Some(item(Icon::Controller, "Emulator", None)),
        Some(question) => {
            let (id, name) = emulators::consoles().nth(index)?;
            let set = matches!(question, Question::EmulatorConsole(_)) && app.config.emulators.contains_key(id);
            return Some(item(Icon::Controller, name, set.then_some("Has an emulator")));
        }
        None => {}
    }
    let entry = match app.rows.get(index)? {
        Row::Up => return Some(item(Icon::Up, "Up one folder", None)),
        Row::Entry(entry) => entry,
    };
    let look = app.browse.look(&entry.path);
    let (icon, found) = match look.map(|look| &look.kind) {
        _ if entry.folder => (Icon::Folder, look.filter(|look| look.games > 0).map(games)),
        Some(Kind::Game) => (Icon::Disc, Some("Game".into())),
        Some(Kind::Disc) => (Icon::Disc, Some("Disc image".into())),
        Some(Kind::Emulator(_)) => (Icon::Controller, Some("Emulator".into())),
        Some(Kind::Program) => (Icon::Program, Some("Program".into())),
        Some(Kind::Shortcut) => (Icon::Program, Some("Shortcut".into())),
        _ => (Icon::Program, None),
    };
    let added = app.known(&entry.path) != Known::No;
    let tag = if added { Some("Added".into()) } else { found };
    Some(Item { icon, name: shown(label(&entry.path)), tag })
}

fn games(look: &Peek) -> String {
    match (look.games, look.more) {
        (1, false) => "1 game".into(),
        (games, false) => format!("{games} games"),
        (games, true) => format!("{games}+ games"),
    }
}

/// Something known about the selection: a word or number, and what it says.
#[derive(Clone, PartialEq, Debug)]
pub enum Fact {
    Count(u32, &'static str),
    Word(String, &'static str),
    Sentence(String),
}

/// What the left side says.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Page {
    /// Tells pages apart, so that the words only move when they are about something else.
    pub about: String,
    pub within: String,
    pub title: String,
    pub facts: Vec<Fact>,
}

pub fn page(app: &App, slow: bool) -> Page {
    let Some(path) = app.subject() else { return Page::default() };
    let say = |words: &str| vec![Fact::Sentence(words.into())];
    if let Some(question) = &app.question {
        let (title, sentence) = match question {
            Question::GameOrEmulator(_) => ("Game or emulator?", "Emulators are set up for one console at a time."),
            Question::EmulatorConsole(_) => ("Which console?", "Its games will open with this emulator."),
            Question::RomConsole(_) => ("Which console?", "More than one console uses files like this."),
        };
        return Page {
            about: format!("{title} {}", path.display()),
            within: shown(shorten(&label(path), 40)),
            title: title.into(),
            facts: say(sentence),
        };
    }
    let (up, folder) = match app.rows.get(app.row) {
        Some(Row::Entry(entry)) => (false, entry.folder),
        _ => (true, true),
    };
    let look = app.browse.look(path);
    let facts = match look {
        _ if app.opening.as_ref().is_some_and(|o| o.since.elapsed().as_millis() > 400) => say("Opening the folder"),
        _ if up && app.locked => say("This folder can't be opened."),
        _ if up && app.rows.len() == 1 => say("There is nothing to add in here."),
        Some(look) => facts(look, folder),
        None if slow => say("Looking inside"),
        None => vec![],
    };
    Page {
        about: path.display().to_string(),
        within: path.parent().map(trail).unwrap_or_default(),
        title: shown(title(path, folder)),
        facts,
    }
}

fn facts(look: &Peek, folder: bool) -> Vec<Fact> {
    let say = |words: &str| vec![Fact::Sentence(words.into())];
    let needs = look.needs.as_ref().map(|(name, ready)| {
        let name = name.strip_suffix(" emulator").unwrap_or(name);
        Fact::Word(name.into(), if *ready { "is ready" } else { "is missing" })
    });
    let mut facts = match &look.kind {
        Kind::Refused(reason) => return say(reason),
        _ if folder && look.games == 0 && look.more => return say("There is too much in here to look through."),
        _ if folder && look.games == 0 => return say("No games found in here."),
        _ if folder && look.more => vec![Fact::Word(format!("{}+", look.games), "games")],
        _ if folder => vec![Fact::Count(look.games as u32, if look.games == 1 { "game" } else { "games" })],
        Kind::Emulator(name) => return vec![Fact::Word(name.clone(), "is an emulator")],
        Kind::Disc => return say("More than one console uses files like this."),
        Kind::Shortcut => return say("A shortcut that starts a program."),
        Kind::Program => vec![Fact::Word("Program".into(), "")],
        Kind::Game | Kind::Folder => {
            look.consoles.iter().take(1).map(|console| Fact::Word(console.clone(), "game")).collect()
        }
    };
    if folder && look.consoles.len() > 1 {
        facts.push(Fact::Count(look.consoles.len() as u32, "consoles"));
    }
    facts.extend(needs);
    facts
}

/// The main button can't do anything for what is selected.
pub fn useless(app: &App) -> bool {
    let refused = |look: &Peek| matches!(look.kind, Kind::Refused(_));
    let look = app.subject().and_then(|path| app.browse.look(path));
    match app.choices().first() {
        Some(Choice::Add) => look.is_some_and(refused),
        Some(Choice::Included) => true,
        _ => false,
    }
}

/// The word and icon on a button.
pub fn button(choice: Choice) -> (String, Icon) {
    let (words, icon) = match choice {
        Choice::AddAll(1) => ("Add 1 game", Icon::Check),
        Choice::AddAll(games) => return (format!("Add all {games}"), Icon::Check),
        Choice::AddFolder => ("Add folder", Icon::Add),
        Choice::Add => ("Add", Icon::Check),
        Choice::Included => ("In your library", Icon::Check),
        Choice::Open => ("Open", Icon::Folder),
        Choice::Up => ("Go up", Icon::Up),
        Choice::Remove => ("Remove", Icon::Minus),
        Choice::Answer => ("Choose", Icon::Check),
        Choice::Cancel => ("Cancel", Icon::Close),
    };
    (words.into(), icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_read_like_places() {
        assert_eq!(words::say(&trail(&home().join("Games/Old"))), "Home › Games › Old");
        assert_eq!(label(&home()), "Home");
        #[cfg(unix)]
        {
            assert_eq!(words::say(&trail(Path::new("/mnt/disk"))), "This computer › mnt › disk");
            assert_eq!(words::say(&trail(Path::new("/a/b/c/d/e/f"))), "… › d › e › f");
        }
    }

    #[test]
    fn titles_leave_out_the_file_type() {
        for (path, folder, wanted) in [
            ("/g/Celeste.exe", false, "Celeste"),
            ("/g/Cake Quest-x86_64.AppImage", false, "Cake Quest-x86_64"),
            ("/g/Cake 1.2", false, "Cake 1.2"),
            ("/g/Cake 1.2b", true, "Cake 1.2b"),
            ("/g/Celeste", false, "Celeste"),
        ] {
            assert_eq!(title(Path::new(path), folder), wanted);
        }
    }

    #[test]
    fn a_folder_says_what_is_in_it() {
        let look = |games, more, consoles: &[&str], needs: Option<(&str, bool)>| Peek {
            kind: Kind::Folder,
            games,
            more,
            covers: vec![],
            consoles: consoles.iter().map(|c| c.to_string()).collect(),
            needs: needs.map(|(name, ready)| (name.into(), ready)),
        };
        assert_eq!(
            facts(&look(34, false, &["PlayStation 2"], Some(("PCSX2 emulator", true))), true),
            [Fact::Count(34, "games"), Fact::Word("PCSX2".into(), "is ready")]
        );
        assert_eq!(facts(&look(5, true, &["A", "B"], None), true).len(), 2);
        assert!(matches!(facts(&look(0, false, &[], None), true)[..], [Fact::Sentence(_)]));
    }
}
