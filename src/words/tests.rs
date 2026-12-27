use super::*;
use std::{collections::BTreeSet, fs, path::Path};

const DE: usize = 2;
const EL: usize = 5;

fn all(at: usize, words: &str) -> String {
    TABLE.say(words, at)
}

#[test]
fn every_line_has_every_language() {
    let mut seen = BTreeSet::new();
    for line in FILES.iter().flat_map(|file| file.lines()).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let texts: Vec<_> = line.split(" | ").collect();
        assert_eq!(texts.len(), Language::ALL.len(), "{line}");
        assert!(seen.insert(texts[0]), "twice: {line}");
        let count = |text: &str| {
            let mut kinds: Vec<_> = holes(text).1.into_iter().map(|hole| hole as u8).collect();
            kinds.sort_unstable();
            kinds
        };
        for text in &texts {
            assert!(!text.trim().is_empty() && !text.contains('|'), "{line}");
            assert_eq!(count(text), count(texts[0]), "other holes: {line}");
        }
    }
}

#[test]
fn whole_and_filled_in() {
    assert_eq!(
        all(DE, "Settings, Controller gives them other jobs"),
        "Unter Einstellungen, Controller lassen sie sich ändern"
    );
    assert_eq!(all(DE, "12 games"), "12 Spiele");
    assert_eq!(all(DE, "Opening Steam to install Cake"), "Steam öffnet sich, um Cake zu installieren");
    assert_eq!(all(DE, "Last played 3 days ago"), "Zuletzt gespielt: vor 3 Tagen");
    assert_eq!(all(DE, "You have been playing for 1 hour and 20 minutes."), "Du spielst seit 1 Stunde und 20 Minuten.");
    assert_eq!(all(DE, "Something nobody translated"), "Something nobody translated");
}

#[test]
fn names_stay_as_they_are() {
    assert_eq!(all(DE, &name("Home")), "Home");
    assert_eq!(all(DE, &format!("{} is still open", name("Up to 5 h"))), "Up to 5 h ist noch offen");
    assert_eq!(bare(&name("Home")), "Home");
    // Not one of these is a line of the table with something in it.
    for title in
        ["World of Goo", "Call of Duty 4", "1.21.11", "Me, Myself and I", "Left 4 Dead 2", "Free Fire", "Portal 2"]
    {
        assert_eq!(all(DE, title), title);
    }
}

#[test]
fn numbers_and_money() {
    let write = |at, words| all(at, words).replace(['\u{a0}', '\u{202f}'], " ");
    assert_eq!(write(DE, "€1,234.50"), "1.234,50 €");
    assert_eq!(write(1, "€8.99"), "€ 8,99");
    assert_eq!(write(3, "1,234 games"), "1 234 jeux");
    assert_eq!(write(DE, "2.5 h"), "2,5 h");
    assert_eq!(write(DE, "3 h 40"), "3 h 40");
    assert_eq!(write(EL, "−35% on Steam"), "−35% στο Steam");
    assert_eq!(write(DE, "21:40"), "21:40");
}

#[test]
fn days() {
    assert_eq!(all(DE, "until 4 January"), "bis 4. Januar");
    assert_eq!(all(4, "12 December 2026"), "12 de diciembre de 2026");
    assert_eq!(all(EL, "Since 5 May"), "Από 5 Μαΐου");
    assert_eq!(all(DE, "18 Nov, 2024"), "18. Nov. 2024");
}

#[test]
fn put_together() {
    assert_eq!(
        all(DE, "Lowest seen here since 4 January €6.12.").replace('\u{a0}', " "),
        "Tiefster Preis hier seit 4. Januar: 6,12 €."
    );
    assert_eq!(all(DE, "It was never cheaper in US stores."), "Es war in US-Shops nie günstiger.");
    assert_eq!(
        all(DE, "Coffee Stain  ·  Action, Indie, Simulation  ·  95% on Steam"),
        "Coffee Stain  ·  Action, Indie, Simulation  ·  95% auf Steam"
    );
    assert_eq!(
        all(DE, "Prices are from 3 hours ago. US prices come from CheapShark."),
        "Stand der Preise: vor 3 Stunden. US-Preise kommen von CheapShark."
    );
    assert_eq!(
        all(DE, &format!("This computer › {} › {}", name("Games"), name("Home"))),
        "Dieser Computer › Games › Home"
    );
    assert_eq!(all(DE, "An evening, with friends, anything"), "Einen Abend, mit Freunden, irgendwas");
}

/// Every text in the source that looks like words for the user, with its holes as `{}`.
fn texts_in(folder: &Path, found: &mut BTreeSet<(String, String)>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            texts_in(&path, found);
        }
        if !name.ends_with(".rs") || matches!(&*name, "tests.rs" | "shots.rs" | "frames.rs" | "words.rs" | "pretend.rs")
        {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let source = source.split("#[cfg(test)]\nmod ").next().unwrap_or_default().replace("'\"'", "");
        for line in source.lines().filter(|line| !line.trim_start().starts_with("//")) {
            let line = line.replace("\\\"", "\u{1}");
            for text in line.split('"').skip(1).step_by(2) {
                found.insert((simple(&text.replace('\u{1}', "\"").replace("\\n", "\n")), name.clone()));
            }
        }
    }
}

/// With every hole as `{}`, whatever is in it.
fn simple(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for letter in text.chars() {
        match letter {
            '{' => (inside, _) = (true, out.push_str("{}")),
            '}' => inside = false,
            _ if !inside => out.push(letter),
            _ => {}
        }
    }
    out
}

/// Not a check, but a list to work through after adding a screen.
#[test]
#[ignore = "lists texts without a translation"]
fn words_left() {
    let mut found = BTreeSet::new();
    texts_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    texts_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("core/src"), &mut found);
    let known: BTreeSet<String> = FILES
        .iter()
        .flat_map(|file| file.lines())
        .filter_map(|line| line.split(" | ").next())
        .map(|text| simple(&text.replace("\\n", "\n").replace("\\\\", "\\")))
        .collect();
    let same: BTreeSet<String> =
        include_str!("../../assets/words/same.txt").lines().map(|text| text.replace("\\n", "\n")).collect();
    let words = |text: &str| {
        let capital = text.starts_with(|first: char| first.is_uppercase());
        let plain = !text.contains(['/', '\\', '=', '_', '<', '\u{1}', '['])
            && text.chars().filter(|letter| letter.is_lowercase()).count() > 1;
        let camel = !text.contains(' ') && text.chars().skip(1).any(char::is_uppercase);
        plain && !camel && (capital || text.contains(' '))
    };
    let left: Vec<_> =
        found.iter().filter(|(text, _)| words(text) && !known.contains(text) && !same.contains(text)).collect();
    left.iter().for_each(|(text, file)| println!("{file}: {text}"));
    println!("{} texts are not translated", left.len());
}
