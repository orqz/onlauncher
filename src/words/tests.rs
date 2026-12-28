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
    assert_eq!(all(DE, "12 games"), "12 Spiele");
    assert_eq!(all(DE, "You have been playing for 1 hour and 20 minutes."), "Du spielst seit 1 Stunde und 20 Minuten.");
    assert_eq!(all(DE, "Something nobody translated"), "Something nobody translated");
}

#[test]
fn names_stay_as_they_are() {
    assert_eq!(all(DE, &name("Home")), "Home");
    assert_eq!(all(DE, &format!("{} is still open", name("Up to 5 h"))), "Up to 5 h ist noch offen");
    assert_eq!(bare(&name("Home")), "Home");
    // None of these is a line of the table with a filled hole.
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
        all(DE, "Coffee Stain  ·  Action, Indie, Simulation  ·  95% on Steam"),
        "Coffee Stain  ·  Action, Indie, Simulation  ·  95% auf Steam"
    );
    let keys = "Lowest key price seen here since 18 December €5.88  ·  Key prices from AllKeyShop, just now";
    assert_eq!(
        all(DE, keys).replace('\u{a0}', " "),
        "Niedrigster hier gesehener Key-Preis seit 18. Dezember: 5,88 €  ·  Key-Preise von AllKeyShop, gerade eben"
    );
    assert_eq!(
        all(DE, &format!("This computer › {} › {}", name("Games"), name("Home"))),
        "Dieser Computer › Games › Home"
    );
}

#[test]
fn prices_and_wishes() {
    let german = |words: &str| all(DE, words).replace('\u{a0}', " ");
    assert_eq!(
        german(&format!("2 games for “{}” that fit your filters", name("free games"))),
        "2 Spiele für „free games“ mit deinen Filtern"
    );
    assert_eq!(
        german(&format!("{} is off your wishlist. The same button brings it back", name("Clear"))),
        "Clear ist nicht mehr auf deiner Wunschliste. Dieselbe Taste holt es zurück"
    );
    assert_eq!(german("€12.50 and €3.00"), "12,50 € und 3,00 €");
    assert_eq!(german("In a bundle, 3 new to you, until 4 January"), "In einem Bundle, 3 neu für dich, bis 4. Januar");
}

#[test]
fn lists_and_what_a_game_needs() {
    assert_eq!(
        all(DE, "Spoken and written: English, French, German, Klingon"),
        "Gesprochen und geschrieben: Englisch, Französisch, Deutsch, Klingon"
    );
    let many = "Written: English, French, Italian, German, Spanish - Spain, Polish";
    assert_eq!(all(DE, many), "Geschrieben: Englisch, Französisch, Italienisch, Deutsch, Spanisch (Spanien), Polnisch");
    assert_eq!(
        all(DE, &format!("You played Cake for {}", "1 hour and 20 minutes")),
        "Du hast 1 Stunde und 20 Minuten Cake gespielt"
    );
    // A long list with nothing known in it is given up quickly.
    let long = "Something, ".repeat(35);
    assert_eq!(all(DE, &long), long);
}

#[test]
fn from_one_time_to_another() {
    for (at, times, dates) in [
        (1, "5:24 AM tot 7:51 AM", "12 december t/m 5 januari"),
        (2, "5:24 AM bis 7:51 AM", "12. Dezember bis 5. Januar"),
        (3, "de 5:24 AM à 7:51 AM", "Du 12 décembre au 5 janvier"),
        (4, "de 5:24 AM a 7:51 AM", "Del 12 de diciembre al 5 de enero"),
        (5, "5:24 AM έως 7:51 AM", "12 Δεκεμβρίου έως 5 Ιανουαρίου"),
    ] {
        assert_eq!(all(at, "5:24 AM to 7:51 AM"), times);
        assert_eq!(
            all(at, "05:24 to 07:51"),
            times.replace(" AM", "").replace("5:24", "05:24").replace("7:51", "07:51")
        );
        assert_eq!(all(at, "12 December to 5 January"), dates);
    }
}

/// A text of the table as the app would show it, with something in every hole.
fn filled(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\\\", "\\").replace("{}", "Cake").replace("{n}", "12").replace("{w}", "today")
}

#[test]
fn every_line_is_found() {
    let lines = || FILES.iter().flat_map(|file| file.lines()).filter(|line| !line.is_empty() && !line.starts_with('#'));
    for at in 1..Language::ALL.len() {
        for line in lines() {
            let english = filled(line.split(" | ").next().unwrap());
            assert!(search(at, &english).is_some(), "{english}");
            // Between other facts, as on many screens.
            let many = format!("Coffee Stain  ·  {english}  ·  Installed");
            assert!(search(at, &many).is_some(), "{many}");
        }
        // Without holes there is only one form.
        for line in lines().filter(|line| !line.contains('{')) {
            let texts: Vec<_> = line.split(" | ").map(filled).collect();
            assert_eq!(all(at, &texts[0]), texts[at]);
        }
    }
}

/// None when it would stay English.
fn search(at: usize, words: &str) -> Option<String> {
    Search { table: &TABLE, at, tries: MOST_TRIES, seen: HashMap::new() }.known(words)
}

/// The texts in these are never shown.
const OURS: [&str; 2] = ["src/words.rs", "desk/pretend.rs"];

/// Every text in the source that looks like it is for the user, with its holes as `{}`.
fn texts_in(folder: &Path, found: &mut BTreeSet<(String, String)>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            texts_in(&path, found);
        }
        if !name.ends_with(".rs") || name == "tests.rs" || OURS.iter().any(|ours| path.ends_with(ours)) {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let source = source.split("mod tests {").next().unwrap_or_default().replace("'\"'", "");
        for line in source.lines().filter(|line| !line.trim_start().starts_with("//")) {
            let line = line.replace("\\\"", "\u{1}");
            for text in line.split('"').skip(1).step_by(2) {
                found.insert((simple(&text.replace('\u{1}', "\"").replace("\\n", "\n")), name.clone()));
            }
        }
    }
}

/// Every hole becomes `{}`, whatever is in it.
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

/// Not a check, but a list to work through after adding a screen. Below every file name are lines in the format of
/// `texts.txt`, with the translations to fill in, or of `same.txt`, without them.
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
    let files: BTreeSet<_> = left.iter().map(|(_, file)| file).collect();
    for file in files {
        println!("# {file}");
        left.iter().filter(|(_, from)| from == file).for_each(|(text, _)| println!("{}", text.replace('\n', "\\n")));
    }
    println!("{} texts are not translated", left.len());
}
