//! Other languages. The code says everything in English, and [`say`] looks up what that is in the chosen language just
//! before it is drawn. All texts are in `assets/words`, one line for each. What is missing there stays English.
//!
//! `cargo test words_left -- --ignored --nocapture` lists what still has to be translated.
use onlauncher_core::Language;
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const FILES: [&str; 4] = [
    include_str!("../assets/words/texts.txt"),
    include_str!("../assets/words/problems.txt"),
    include_str!("../assets/words/countries.txt"),
    include_str!("../assets/words/steam.txt"),
];

/// In bytes. Descriptions of games are longer, and nobody translated those.
const LONGEST: usize = 420;
/// The same for lists, such as the languages of a game.
const LONGEST_LIST: usize = 2000;
/// So many places are tried for one text. What needs more is no text of this app and stays as it is.
const MOST_TRIES: u32 = 500;

/// Around names that belong to a game or a person. They are never translated and never seen.
const OPEN: char = '\u{2068}';
const SHUT: char = '\u{2069}';

/// The place of the language in a line of the table. 0 is English.
static SPOKEN: AtomicUsize = AtomicUsize::new(0);
static TABLE: LazyLock<Table> = LazyLock::new(|| Table::read(&FILES));

/// What was asked before, as some screens ask for the same words in every frame.
static SAID: Mutex<Option<(usize, HashMap<String, String>)>> = Mutex::new(None);

/// Returns whether it is another language than before.
pub fn speak(language: Language) -> bool {
    let at = language.or_system().map_or(0, Language::column);
    SPOKEN.swap(at, Ordering::Relaxed) != at
}

/// The words in the chosen language.
pub fn say(words: &str) -> String {
    match SPOKEN.load(Ordering::Relaxed) {
        0 => bare(words),
        at => again(words, at),
    }
}

/// The same in the language of a column, as tests share the chosen one.
#[cfg(test)]
pub fn say_in(words: &str, at: usize) -> String {
    if at == 0 { bare(words) } else { TABLE.say(words, at) }
}

fn again(words: &str, at: usize) -> String {
    const MOST: usize = 2000;
    let Ok(mut said) = SAID.lock() else { return TABLE.say(words, at) };
    if said.as_ref().is_none_or(|(language, all)| *language != at || all.len() >= MOST) {
        *said = Some((at, HashMap::new()));
    }
    let Some((_, all)) = said.as_mut() else { return TABLE.say(words, at) };
    if let Some(known) = all.get(words) {
        return known.clone();
    }
    let text = TABLE.say(words, at);
    all.insert(words.to_owned(), text.clone());
    text
}

/// Keeps a name as it is, even when a game is called "Settings".
pub fn name(name: &str) -> String {
    format!("{OPEN}{name}{SHUT}")
}

pub fn is_name(words: &str) -> bool {
    words.starts_with(OPEN) && words.ends_with(SHUT)
}

/// How many letters there will be, for those who have to guess how wide it gets.
pub fn count(words: &str) -> usize {
    say(words).chars().count()
}

fn bare(words: &str) -> String {
    words.replace([OPEN, SHUT], "")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hole {
    /// `{}`: a name.
    Name,
    /// `{n}`: a number, an amount of money or a length of time.
    Number,
    /// `{w}`: words that can be translated themselves.
    Words,
}

#[derive(Debug)]
struct Line {
    /// The English text around the holes, always one more than there are holes.
    around: Vec<String>,
    holes: Vec<Hole>,
    /// In the order of the languages, English first.
    texts: Vec<String>,
}

struct Table {
    whole: HashMap<String, Vec<String>>,
    /// Those with holes, the longest first because they say the most.
    lines: Vec<Line>,
    /// For every first byte of a text, the lines that can begin with it.
    begin: Vec<Vec<usize>>,
}

fn holes(text: &str) -> (Vec<String>, Vec<Hole>) {
    let (mut around, mut holes) = (vec![String::new()], vec![]);
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let (before, after) = rest.split_at(at);
        if let Some(last) = around.last_mut() {
            last.push_str(before);
        }
        let kinds = [("{}", Hole::Name), ("{n}", Hole::Number), ("{w}", Hole::Words)];
        let Some((sign, hole)) = kinds.into_iter().find(|(sign, _)| after.starts_with(sign)) else { break };
        holes.push(hole);
        around.push(String::new());
        rest = &after[sign.len()..];
    }
    if let Some(last) = around.last_mut() {
        last.push_str(rest);
    }
    (around, holes)
}

impl Table {
    fn read(files: &[&str]) -> Self {
        let (mut whole, mut lines) = (HashMap::new(), vec![]);
        for line in files.iter().flat_map(|file| file.lines()).filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let texts: Vec<String> =
                line.split(" | ").map(|text| text.replace("\\n", "\n").replace("\\\\", "\\")).collect();
            let (around, holes) = holes(&texts[0]);
            if holes.is_empty() {
                whole.insert(texts[0].clone(), texts);
            } else {
                lines.push(Line { around, holes, texts });
            }
        }
        lines.sort_by_key(|line| std::cmp::Reverse(line.around.iter().map(String::len).sum::<usize>()));
        let begins = |byte: u8| {
            let like = lines
                .iter()
                .enumerate()
                .filter(|(_, line): &(usize, &Line)| line.around[0].bytes().next().is_none_or(|first| first == byte));
            like.map(|(at, _)| at).collect()
        };
        let begin = (0..=u8::MAX).map(begins).collect();
        Self { whole, lines, begin }
    }

    fn say(&self, words: &str, at: usize) -> String {
        Search { table: self, at, tries: MOST_TRIES, seen: HashMap::new() }.known(words).unwrap_or_else(|| bare(words))
    }

    /// The lines that can begin with these words, the longest first.
    fn like(&self, words: &str) -> impl Iterator<Item = &Line> {
        let begun = words.bytes().next().and_then(|first| self.begin.get(usize::from(first)));
        begun.into_iter().flatten().filter_map(|&at| self.lines.get(at))
    }

    /// "English, French, Klingon", where most of the parts are known.
    fn list(&self, words: &str, at: usize) -> Option<String> {
        if words.len() > LONGEST_LIST {
            return None;
        }
        let parts: Vec<&str> = words.split(", ").collect();
        let known = parts.iter().filter(|part| self.whole.contains_key(**part)).count();
        if parts.len() < 3 || known * 2 <= parts.len() || parts[0].contains(": ") {
            return None;
        }
        let said = parts
            .iter()
            .map(|part| self.whole.get(*part).and_then(|texts| texts.get(at)).cloned().unwrap_or_else(|| bare(part)));
        Some(said.collect::<Vec<_>>().join(", "))
    }
}

/// Looks up one text. It remembers every piece of it and gives up after so many tries, so no text takes long.
struct Search<'a> {
    table: &'a Table,
    at: usize,
    tries: u32,
    /// Pieces that were looked up already: where they are, how long they are, and what they became.
    seen: HashMap<(usize, usize), Option<String>>,
}

impl Search<'_> {
    /// None when nothing in the table is like it.
    fn known(&mut self, words: &str) -> Option<String> {
        if words.is_empty() || is_name(words) && !words[OPEN.len_utf8()..].contains(OPEN) {
            return None;
        }
        let place = (words.as_ptr() as usize, words.len());
        if let Some(said) = self.seen.get(&place) {
            return said.clone();
        }
        let said = self.list(words).or_else(|| if words.len() > LONGEST { None } else { self.piece(words) });
        self.seen.insert(place, said.clone());
        said
    }

    fn list(&mut self, words: &str) -> Option<String> {
        // Longer ones take longer.
        self.may_try(1 + words.len() as u32 / 32).then(|| self.table.list(words, self.at))?
    }

    fn piece(&mut self, words: &str) -> Option<String> {
        self.line(words).or_else(|| number(words, self.at)).or_else(|| {
            // Several sentences or facts that were put together. The end belongs to the first one.
            for (between, end) in [("  ·  ", ""), (" › ", ""), (". ", "."), (", ", "")] {
                let Some(first) = words.find(between).map(|at| at + end.len()) else { continue };
                let (gap, end) = (&between[end.len()..], first + between.len() - end.len());
                let (first, rest) = (&words[..first], &words[end..]);
                let pieces = (self.known(first), self.known(rest));
                // With a comma it may as well be a name or a title.
                if pieces.0.is_some() && pieces.1.is_some() || between != ", " && pieces != (None, None) {
                    return Some(format!(
                        "{}{gap}{}",
                        pieces.0.unwrap_or_else(|| bare(first)),
                        pieces.1.unwrap_or_else(|| bare(rest))
                    ));
                }
            }
            let sentence = self.line(words.strip_suffix('.')?)?;
            Some(if sentence.ends_with('.') { sentence } else { sentence + "." })
        })
    }

    /// False when it takes too long.
    fn may_try(&mut self, times: u32) -> bool {
        self.tries = self.tries.saturating_sub(times);
        self.tries > 0
    }

    fn line(&mut self, words: &str) -> Option<String> {
        if let Some(texts) = self.table.whole.get(words) {
            return texts.get(self.at).cloned();
        }
        if !self.may_try(1) {
            return None;
        }
        if let Some(date) = self.date(words) {
            return Some(date);
        }
        let table = self.table;
        table.like(words).find_map(|line| {
            let first = line.around.first()?;
            if !words.starts_with(first.as_str()) || !words.ends_with(line.around.last()?.as_str()) {
                return None;
            }
            let mut found = vec![];
            if !self.fill(&words[first.len()..], &line.holes, &line.around[1..], &mut found) {
                return None;
            }
            // The holes of a kind have the same order in every language.
            let (around, holes) = holes(line.texts.get(self.at)?);
            let mut text = around[0].clone();
            for (hole, after) in holes.iter().zip(&around[1..]) {
                let next = found.iter().position(|(kind, _)| kind == hole)?;
                text.push_str(&found.remove(next).1);
                text.push_str(after);
            }
            Some(text)
        })
    }

    /// Finds what is in the holes. The same words may be in a name, so every place gets a try.
    fn fill(&mut self, words: &str, holes: &[Hole], after: &[String], found: &mut Vec<(Hole, String)>) -> bool {
        let (Some(&hole), Some(next)) = (holes.first(), after.first()) else { return words.is_empty() };
        let mut from = 0;
        loop {
            // The last one goes up to the end.
            let end = match holes.len() {
                1 => words.strip_suffix(next.as_str()).map(str::len).filter(|_| from == 0),
                _ => words.get(from..).and_then(|rest| rest.find(next.as_str())).map(|at| from + at),
            };
            let Some(end) = end.filter(|_| self.may_try(1)) else { return false };
            if let Some(text) = self.hole(hole, &words[..end]) {
                found.push((hole, text));
                if self.fill(&words[end + next.len()..], &holes[1..], &after[1..], found) {
                    return true;
                }
                found.pop();
            }
            from = end + next.len().max(1);
        }
    }

    fn hole(&mut self, hole: Hole, inside: &str) -> Option<String> {
        match hole {
            _ if inside.is_empty() => None,
            Hole::Name => Some(bare(inside)),
            Hole::Number => number(inside, self.at),
            Hole::Words if is_name(inside) => Some(bare(inside)),
            // These would be two texts, and lists have a way of their own.
            Hole::Words if inside.contains(". ") || inside.matches(", ").count() > 3 => self.list(inside),
            Hole::Words => self.known(inside),
        }
    }

    /// "12 December 2026" and "5 Dec, 2026". Without a year they are lines of the table.
    fn date(&mut self, words: &str) -> Option<String> {
        let (day, year) = words.rsplit_once(' ')?;
        if year.len() != 4 || !year.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let day = day.trim_end_matches(',');
        let (number, _) = day.split_once(' ')?;
        if number.len() > 2 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        // Spanish says "12 de diciembre de 2026", and so does the day without a year.
        let day = self.line(day)?;
        let gap = if day.contains(" de ") { " de " } else { " " };
        Some(format!("{day}{gap}{year}"))
    }
}

/// What stands before an amount of money in English. The other languages have it behind, except Dutch.
const MONEY: [&str; 18] =
    ["CLP$", "COL$", "CA$", "HK$", "MX$", "NZ$", "NT$", "CN¥", "A$", "R$", "S$", "€", "$", "£", "₪", "₱", "¥", "₹"];
/// And behind it.
const UNITS: [&str; 16] = ["", "%", "%+", "+", "h", "m", "min", "ms", "MB", "GB", "TB", "FPS", "kr", "zł", "₽", "₴"];

/// "€1,234.50" as others write it. None when it is no number.
fn number(words: &str, at: usize) -> Option<String> {
    let (before, rest) = match words.strip_prefix(['−', '-', '<', '~']) {
        Some(rest) => (&words[..words.len() - rest.len()], rest),
        None => ("", words),
    };
    // Lengths of time and "5:24 AM" have no other way to be written.
    let time = words.strip_suffix(" AM").or_else(|| words.strip_suffix(" PM")).unwrap_or(words);
    if time.contains(':') && time.bytes().all(|byte| byte.is_ascii_digit() || byte == b':') {
        return Some(words.to_owned());
    }
    if let Some((hours, minutes)) = words.split_once(" h ")
        && [hours, minutes].iter().all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        let sign = ["h", "u", "h", "h", "h", "ώ."][at.min(5)];
        return Some(format!("{hours} {sign} {minutes}"));
    }
    let money = MONEY.iter().find(|sign| rest.starts_with(**sign));
    let rest = money.map_or(rest, |sign| &rest[sign.len()..]);
    let end =
        rest.find(|letter: char| !letter.is_ascii_digit() && letter != ',' && letter != '.').unwrap_or(rest.len());
    let (digits, unit) = rest.split_at(end);
    if !digits.starts_with(|first: char| first.is_ascii_digit()) || !UNITS.contains(&unit.trim_start()) {
        return None;
    }
    let (units, part) = digits.split_once('.').map_or((digits, None), |(units, part)| (units, Some(part)));
    // Such as the number of a version.
    if part.is_some_and(|part| part.is_empty() || part.contains(['.', ','])) || units.ends_with(',') {
        return None;
    }
    let thousands = if at == Language::French.column() { "\u{202f}" } else { "." };
    let digits = units.replace(',', thousands) + &part.map(|part| format!(",{part}")).unwrap_or_default();
    let unit = match (unit, at) {
        (" h", _) => [" h", " u", " h", " h", " h", " ώ."][at.min(5)],
        (" min", 2) => " Min.",
        (" min", 5) => " λ.",
        _ => unit,
    };
    Some(match money {
        Some(sign) if at == Language::Dutch.column() => format!("{before}{sign}\u{a0}{digits}{unit}"),
        Some(sign) => format!("{before}{digits}\u{a0}{sign}{unit}"),
        None => format!("{before}{digits}{unit}"),
    })
}

/// Letters that English does not have, to be drawn while the app starts.
pub fn letters() -> &'static str {
    match SPOKEN.load(Ordering::Relaxed) {
        1 => "éëïóèê",
        2 => "äöüßÄÖÜ„“",
        3 => "éèêàâçîôùûœÉÀ",
        4 => "áéíóúñü¿¡ÁÉ",
        5 => "αβγδεζηθικλμνξοπρςστυφχψωάέήίόύώϊΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩΆΈΉΊΌΎΏ",
        _ => "éèüöñ",
    }
}

#[cfg(test)]
mod tests;
