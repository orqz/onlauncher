//! Other languages. The code has all texts in English, and [`say`] translates them just before they are drawn. The
//! table is in `assets/words`, one line for each text. Missing texts stay English.
//!
//! `cargo test words_left -- --ignored --nocapture` lists the texts that still have to be translated.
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

/// In bytes. Descriptions of games are longer, and have no translation.
const LONGEST: usize = 420;
/// The same for lists, such as the languages of a game.
const LONGEST_LIST: usize = 2000;
/// The number of attempts for one text. One that needs more is not from this app and stays as it is.
const MOST_TRIES: u32 = 500;

/// Around names of games and people. They are never translated, and these marks are never drawn.
const OPEN: char = '\u{2068}';
const SHUT: char = '\u{2069}';

/// The column of the language in the table. 0 is English.
static SPOKEN: AtomicUsize = AtomicUsize::new(0);
static TABLE: LazyLock<Table> = LazyLock::new(|| Table::read(&FILES));

/// Texts that were translated before, as some screens ask for the same ones in every frame.
static SAID: Mutex<Option<(usize, HashMap<String, String>)>> = Mutex::new(None);

/// Returns whether the language changed.
pub fn speak(language: Language) -> bool {
    let at = language.or_system().map_or(0, Language::column);
    SPOKEN.swap(at, Ordering::Relaxed) != at
}

/// Translates a text into the chosen language.
pub fn say(words: &str) -> String {
    match SPOKEN.load(Ordering::Relaxed) {
        0 => bare(words),
        at => again(words, at),
    }
}

/// The same for the language of a column, as tests share the chosen one.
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

/// Marks a name so that it is not translated, even when a game is called "Settings".
pub fn name(name: &str) -> String {
    format!("{OPEN}{name}{SHUT}")
}

pub fn is_name(words: &str) -> bool {
    words.starts_with(OPEN) && words.ends_with(SHUT)
}

/// The number of letters after translation, to estimate its width.
pub fn count(words: &str) -> usize {
    say(words).chars().count()
}

/// A number and its noun, such as "1 game" and "2 games".
pub fn many(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

pub fn games(count: usize) -> String {
    many(count, "game", "games")
}

pub fn days(count: usize) -> String {
    many(count, "day", "days")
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
    /// `{w}`: a text that can be translated itself.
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
    /// Those with holes, the longest first because they are the most specific.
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

    /// The lines that can begin like this text, the longest first.
    fn like(&self, words: &str) -> impl Iterator<Item = &Line> {
        let begun = words.bytes().next().and_then(|first| self.begin.get(usize::from(first)));
        begun.into_iter().flatten().filter_map(|&at| self.lines.get(at))
    }

    /// A list such as "English, French, Klingon", where most of the parts are known.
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

/// The separator between facts on one line.
const FACTS: &str = "  ·  ";

/// Translates one text. It remembers every part of it and gives up after a number of attempts, so no text takes long.
struct Search<'a> {
    table: &'a Table,
    at: usize,
    tries: u32,
    /// Parts that were translated already: their position and length, and the result.
    seen: HashMap<(usize, usize), Option<String>>,
}

impl Search<'_> {
    /// None when no line of the table matches.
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
        // Always several facts. Matching all of them with one line would use up the attempts.
        let whole = if words.contains(FACTS) { None } else { self.line(words).or_else(|| number(words, self.at)) };
        whole.or_else(|| {
            // Several sentences or facts that were joined. The end belongs to the first one.
            for (between, end) in [(FACTS, ""), (" › ", ""), (". ", "."), (", ", "")] {
                let Some(first) = words.find(between).map(|at| at + end.len()) else { continue };
                let (gap, end) = (&between[end.len()..], first + between.len() - end.len());
                let (first, rest) = (&words[..first], &words[end..]);
                let pieces = (self.known(first), self.known(rest));
                // With a comma it may also be a name or a title.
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

    /// Finds the content of the holes. The same text may be part of a name, so every position is tried.
    fn fill(&mut self, words: &str, holes: &[Hole], after: &[String], found: &mut Vec<(Hole, String)>) -> bool {
        let (Some(&hole), Some(next)) = (holes.first(), after.first()) else { return words.is_empty() };
        let mut from = 0;
        loop {
            // The last one extends to the end.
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
            // These would be two texts, and lists are handled separately.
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
        // Spanish writes "12 de diciembre de 2026", which matches its day without a year.
        let day = self.line(day)?;
        let gap = if day.contains(" de ") { " de " } else { " " };
        Some(format!("{day}{gap}{year}"))
    }
}

/// Currencies before an amount in English. The other languages have them after it, except Dutch.
const MONEY: [&str; 18] =
    ["CLP$", "COL$", "CA$", "HK$", "MX$", "NZ$", "NT$", "CN¥", "A$", "R$", "S$", "€", "$", "£", "₪", "₱", "¥", "₹"];
/// Units after a number.
const UNITS: [&str; 16] = ["", "%", "%+", "+", "h", "m", "min", "ms", "MB", "GB", "TB", "FPS", "kr", "zł", "₽", "₴"];

/// "€1,234.50" in the format of another language. None when it is not a number.
fn number(words: &str, at: usize) -> Option<String> {
    let (before, rest) = match words.strip_prefix(['−', '-', '<', '~']) {
        Some(rest) => (&words[..words.len() - rest.len()], rest),
        None => ("", words),
    };
    // Durations and "5:24 AM" are the same in all languages.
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
    // Such as a version number.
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

/// Letters that English does not have, which are drawn while the app starts.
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
