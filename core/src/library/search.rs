//! Finds games by what people type: parts of the title, initials, genre, console, store, year, and all of it
//! with a typing mistake.
use super::arrange::Shown;
use crate::model::*;

/// Letters that make no difference: capitals, accents and signs. Words have one space between them.
pub fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let same = match c {
            // Accents can also be signs of their own.
            '.' | '\'' | '’' | '™' | '®' | '©' | '\u{300}'..='\u{36f}' => continue,
            'à'..='å' | 'ā' => 'a',
            'è'..='ë' | 'ē' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ò'..='ö' | 'ø' | 'ō' => 'o',
            'ù'..='ü' | 'ū' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if same != ' ' || !plain.is_empty() && !plain.ends_with(' ') {
            plain.push(same);
        }
    }
    plain.truncate(plain.trim_end().len());
    plain
}

/// What people call consoles, next to their full names.
const NICKNAMES: &[(&str, &[&str])] = &[
    ("Nintendo Entertainment System", &["nes", "famicom"]),
    ("Super Nintendo", &["snes"]),
    ("Nintendo 64", &["n64"]),
    ("GameCube", &["gc", "ngc", "nintendo"]),
    ("Wii", &["nintendo"]),
    ("Wii U", &["wiiu", "nintendo"]),
    ("Switch", &["nintendo"]),
    ("Game Boy", &["gb", "gameboy", "nintendo"]),
    ("Game Boy Color", &["gbc", "gameboy", "nintendo"]),
    ("Game Boy Advance", &["gba", "gameboy", "nintendo"]),
    ("Nintendo DS", &["nds"]),
    ("PlayStation", &["ps1", "psx", "psone"]),
    ("PlayStation 2", &["ps2"]),
    ("PlayStation 3", &["ps3"]),
    ("PlayStation Portable", &["psp"]),
    ("Xbox 360", &["x360"]),
    ("Master System", &["sega", "sms"]),
    ("Mega Drive", &["sega", "genesis"]),
    ("Mega CD", &["sega"]),
    ("Mega Drive 32X", &["sega"]),
    ("Saturn", &["sega"]),
    ("Dreamcast", &["sega"]),
    ("Game Gear", &["sega"]),
];
const GENRE_NICKNAMES: &[(&str, &[&str])] =
    &[("RPG", &["roleplaying", "role"]), ("Massively Multiplayer", &["mmo", "mmorpg"]), ("Free To Play", &["f2p"])];

/// The words of one game, ready to be searched. Make them once and keep them while the library stays the same.
struct Entry {
    title: String,
    /// What a renamed game is really called, which still finds it.
    original: Option<String>,
    words: Vec<Vec<char>>,
    initials: String,
    /// Genre, console, store and year.
    about: Vec<String>,
}

#[derive(Default)]
pub struct Index {
    entries: Vec<Entry>,
}

impl Index {
    pub fn new(shown: &Shown) -> Self {
        let entry = |game: &Game| {
            let title = plain(&game.title);
            let words: Vec<Vec<char>> = title.split(' ').map(|word| numeral(word).chars().collect()).collect();
            let facts = shown.facts.get(&game.id);
            let mut about: Vec<String> = vec![];
            let mut add = |text: &str| about.extend(plain(text).split(' ').map(str::to_owned));
            add(&game.platform);
            add(game.source.label());
            for (name, others) in NICKNAMES.iter().filter(|(name, _)| *name == game.platform) {
                add(name);
                others.iter().for_each(|other| add(other));
            }
            for genre in facts.iter().flat_map(|facts| &facts.genres) {
                add(genre);
                let others = GENRE_NICKNAMES.iter().filter(|(name, _)| name == genre);
                others.flat_map(|(_, others)| *others).for_each(|other| add(other));
            }
            if let Some(facts) = facts {
                facts.coop.then(|| add("coop"));
                facts.couch.then(|| add("couch"));
                facts.year().iter().for_each(|year| add(&year.to_string()));
            }
            about.retain(|word| !matches!(word.as_str(), "on" | "this" | "to" | ""));
            let original = game.original.as_deref().map(plain);
            about.extend(original.iter().flat_map(|title| title.split(' ')).map(str::to_owned));
            // "gta5" and "botw", with the small words as people use them.
            let initials = words.iter().filter_map(|word| match word.first() {
                Some(c) if c.is_ascii_digit() => Some(word.iter().collect::<String>()),
                first => first.map(char::to_string),
            });
            Entry { initials: initials.collect(), title, original, words, about }
        };
        Self { entries: shown.games.iter().map(entry).collect() }
    }

    /// The best first, and equally good ones in the order of `among`. Without any words that is all of them.
    pub fn find(&self, text: &str, among: &[usize]) -> Vec<usize> {
        // People write it both ways, and with a sign it would become two words.
        let text = plain(&text.to_lowercase().replace("co-op", "coop"));
        if text.is_empty() {
            return among.to_vec();
        }
        let words: Vec<Vec<char>> = text.split(' ').map(|word| numeral(word).chars().collect()).collect();
        let found = |sloppy: bool| {
            let entries = among.iter().filter_map(|&at| Some((self.entries.get(at)?, at)));
            let mut found: Vec<_> =
                entries.filter_map(|(entry, at)| Some((entry.rank(&text, &words, sloppy)?, at))).collect();
            found.sort_by_key(|(rank, _)| *rank);
            found.into_iter().map(|(_, at)| at).collect::<Vec<_>>()
        };
        // Guessing is only of use when nothing fits as it is.
        let exact = found(false);
        if exact.is_empty() { found(true) } else { exact }
    }
}

impl Entry {
    /// 0 is best, None is not at all.
    fn rank(&self, text: &str, words: &[Vec<char>], sloppy: bool) -> Option<u32> {
        if self.title.starts_with(text) {
            return Some(0);
        }
        if self.title.contains(&format!(" {text}")) {
            return Some(1);
        }
        if self.original.as_ref().is_some_and(|title| title.starts_with(text)) {
            return Some(1);
        }
        let squeezed: String = words.iter().flatten().collect();
        if squeezed.chars().count() > 1 && self.initials.starts_with(&squeezed) {
            return Some(2);
        }
        let ranks = words.iter().map(|word| self.rank_word(word, sloppy));
        let together = ranks.sum::<Option<u32>>()?;
        Some(3 + together)
    }

    fn rank_word(&self, wanted: &[char], sloppy: bool) -> Option<u32> {
        if self.words.iter().any(|word| word.starts_with(wanted)) {
            return Some(0);
        }
        let text: String = wanted.iter().collect();
        // Two letters are in nearly every title, and one starts nearly every genre.
        if wanted.len() > 2 && self.title.contains(&text) {
            return Some(4);
        }
        let year = wanted.len() == 4 && wanted.iter().all(char::is_ascii_digit);
        let about = |word: &String| {
            if year || wanted.len() < 3 { *word == text } else { word.starts_with(&text) }
        };
        if self.about.iter().any(about) {
            return Some(2);
        }
        if !sloppy {
            return None;
        }
        let allowed = match wanted.len() {
            // A short word with a mistake could be anything, and a wrong number is another game.
            0..4 => return None,
            _ if year => return None,
            4..8 => 1,
            _ => 2,
        };
        let about = self.about.iter().map(|word| word.chars().collect::<Vec<_>>());
        let title = self.words.iter().filter_map(|word| mistakes(wanted, word, allowed)).min();
        let best = title.or_else(|| about.filter_map(|word| mistakes(wanted, &word, allowed)).min())?;
        Some(8 * best as u32)
    }
}

/// "VII" and "7" are the same. Single letters stay, as "X" and "V" are titles too.
fn numeral(word: &str) -> &str {
    const NUMERALS: [&str; 12] = ["ii", "iii", "iv", "vi", "vii", "viii", "ix", "xi", "xii", "xiii", "xiv", "xv"];
    const NUMBERS: [&str; 12] = ["2", "3", "4", "6", "7", "8", "9", "11", "12", "13", "14", "15"];
    // "v" is typed as 5 often enough, and hardly any title starts with it.
    if word == "v" {
        return "5";
    }
    NUMERALS.iter().position(|numeral| *numeral == word).map_or(word, |at| NUMBERS[at])
}

/// Letters that are wrong, missing, too many or swapped when `wanted` is the start of `word`. None if more than
/// `most`.
fn mistakes(wanted: &[char], word: &[char], most: usize) -> Option<usize> {
    if word.len() + most < wanted.len() || wanted.first() != word.first() && most < 2 && wanted.get(1) != word.get(1) {
        return None;
    }
    let word = &word[..word.len().min(wanted.len() + most)];
    let mut before: Vec<usize> = vec![];
    let mut last: Vec<usize> = (0..=word.len()).collect();
    for (row, &a) in wanted.iter().enumerate() {
        let mut now = vec![row + 1; word.len() + 1];
        for (column, &b) in word.iter().enumerate() {
            let mut cost = (last[column] + usize::from(a != b)).min(last[column + 1] + 1).min(now[column] + 1);
            if row > 0 && column > 0 && a == word[column - 1] && b == wanted[row - 1] {
                cost = cost.min(before[column - 1] + 1);
            }
            now[column + 1] = cost;
        }
        before = std::mem::replace(&mut last, now);
    }
    // Whatever follows has simply not been typed yet.
    last.into_iter().min().filter(|mistakes| *mistakes <= most)
}

#[cfg(test)]
mod tests {
    use super::super::facts::{AllFacts, Facts};
    use super::*;
    use crate::history::tests::game;

    const TITLES: [&str; 12] = [
        "Hollow Knight",
        "Tom Clancy's Siege",
        "R.E.P.O.",
        "Super Hot",
        "Echo",
        "Grand Theft Auto V",
        "Pokémon Émeraude",
        "Final Fantasy VII",
        "The Legend of Zelda: Breath of the Wild",
        "Metroid Prime",
        "Portal 2",
        "Hotline Miami",
    ];

    fn search(text: &str) -> Vec<&'static str> {
        let mut games = TITLES.map(|title| Game { title: title.into(), source: Source::Steam, ..game(title) });
        (games[9].platform, games[9].source) = ("GameCube".into(), Source::Emulated);
        (games[6].platform, games[6].source) = ("Game Boy Advance".into(), Source::Emulated);
        let mut facts = AllFacts::new();
        let platformer = Facts { genres: vec!["Adventure".into()], released: Some(1_488_000_000), ..Facts::default() };
        facts.insert(TITLES[0].into(), platformer);
        facts.insert(TITLES[10].into(), Facts { coop: true, released: Some(1_303_000_000), ..Facts::default() });
        let shown = Shown { games: &games, installed: games.len(), config: &Config::default(), facts: &facts };
        let all: Vec<usize> = (0..games.len()).collect();
        Index::new(&shown).find(text, &all).into_iter().map(|at| TITLES[at]).collect()
    }

    #[test]
    fn finds_the_start_of_words_first() {
        assert_eq!(search("ho"), ["Hollow Knight", "Hotline Miami", "Super Hot"]);
        assert_eq!(search("repo"), ["R.E.P.O."]);
        assert_eq!(search("clancys  si"), ["Tom Clancy's Siege"]);
        assert_eq!(search("pokemon"), ["Pokémon Émeraude"]);
        assert_eq!(search("knight hollow"), ["Hollow Knight"]);
        assert_eq!(search("  ").len(), TITLES.len());
    }

    #[test]
    fn knows_initials_and_numbers() {
        assert_eq!(search("gta"), ["Grand Theft Auto V"]);
        assert_eq!(search("gta 5"), ["Grand Theft Auto V"]);
        assert_eq!(search("final fantasy 7"), ["Final Fantasy VII"]);
        assert_eq!(search("ff7"), ["Final Fantasy VII"]);
        assert!(search("tloz").contains(&TITLES[8]));
    }

    #[test]
    fn finds_by_genre_console_and_year() {
        assert_eq!(search("adventure"), ["Hollow Knight"]);
        assert_eq!(search("2017"), ["Hollow Knight"]);
        assert_eq!(search("gamecube"), ["Metroid Prime"]);
        assert_eq!(search("gba"), ["Pokémon Émeraude"]);
        assert_eq!(search("nintendo prime"), ["Metroid Prime"]);
        assert_eq!(search("co-op 2011"), ["Portal 2"]);
    }

    #[test]
    fn forgives_typing_mistakes() {
        for (typed, meant) in [
            ("hollwo", "Hollow Knight"),
            ("holow", "Hollow Knight"),
            ("metriod", "Metroid Prime"),
            ("zleda", "The Legend of Zelda: Breath of the Wild"),
            ("fantesy", "Final Fantasy VII"),
            ("pkoemon emerude", "Pokémon Émeraude"),
        ] {
            assert_eq!(search(typed), [meant], "{typed}");
        }
        assert!(search("xyz").is_empty() && search("qqqqqqqq").is_empty() && search("2018").is_empty());
    }

    #[test]
    fn finds_renamed_games_by_both_names() {
        let mut game = game("a");
        (game.title, game.original) = ("Bird".into(), Some("Quail Quest".into()));
        let (config, facts) = Default::default();
        let index = Index::new(&Shown { games: &[game], installed: 1, config: &config, facts: &facts });
        assert!(["bird", "quail", "quest"].iter().all(|text| index.find(text, &[0]) == [0]));
    }
}
