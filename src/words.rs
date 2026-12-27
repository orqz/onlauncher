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

const FILES: [&str; 3] = [
    include_str!("../assets/words/texts.txt"),
    include_str!("../assets/words/problems.txt"),
    include_str!("../assets/words/countries.txt"),
];

/// Descriptions of games are longer, and nobody translated those.
const LONGEST: usize = 420;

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
        Self { whole, lines }
    }

    fn say(&self, words: &str, at: usize) -> String {
        self.known(words, at).unwrap_or_else(|| bare(words))
    }

    /// None when nothing in the table is like it.
    fn known(&self, words: &str, at: usize) -> Option<String> {
        if words.is_empty() || words.len() > LONGEST || is_name(words) && !words[OPEN.len_utf8()..].contains(OPEN) {
            return None;
        }
        self.line(words, at).or_else(|| number(words, at)).or_else(|| {
            // Several sentences or facts that were put together.
            for (between, end) in [("  ·  ", ""), (" › ", ""), (". ", "."), (", ", "")] {
                let Some((first, rest)) = words.split_once(between) else { continue };
                let first = format!("{first}{end}");
                let pieces = (self.known(&first, at), self.known(rest, at));
                // With a comma it may as well be a name or a title.
                if pieces.0.is_some() && pieces.1.is_some() || between != ", " && pieces != (None, None) {
                    let gap = &between[end.len()..];
                    return Some(format!(
                        "{}{gap}{}",
                        pieces.0.unwrap_or_else(|| bare(&first)),
                        pieces.1.unwrap_or_else(|| bare(rest))
                    ));
                }
            }
            let sentence = self.line(words.strip_suffix('.')?, at)?;
            Some(if sentence.ends_with('.') { sentence } else { sentence + "." })
        })
    }

    fn line(&self, words: &str, at: usize) -> Option<String> {
        if let Some(texts) = self.whole.get(words) {
            return texts.get(at).cloned();
        }
        if let Some(date) = self.date(words, at) {
            return Some(date);
        }
        self.lines.iter().find_map(|line| {
            let first = line.around.first()?;
            if !words.starts_with(first.as_str()) || !words.ends_with(line.around.last()?.as_str()) {
                return None;
            }
            let mut found = vec![];
            if !self.fill(&words[first.len()..], &line.holes, &line.around[1..], at, &mut found) {
                return None;
            }
            // The holes of a kind have the same order in every language.
            let (around, holes) = holes(line.texts.get(at)?);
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
    fn fill(&self, words: &str, holes: &[Hole], after: &[String], at: usize, found: &mut Vec<(Hole, String)>) -> bool {
        let (Some(&hole), Some(next)) = (holes.first(), after.first()) else { return words.is_empty() };
        let last = holes.len() == 1;
        let ends: Vec<usize> = match last {
            true => words.strip_suffix(next.as_str()).map(str::len).into_iter().collect(),
            false => words.match_indices(next.as_str()).map(|(end, _)| end).collect(),
        };
        ends.into_iter().any(|end| {
            let inside = &words[..end];
            let text = match hole {
                _ if inside.is_empty() => None,
                Hole::Name => Some(bare(inside)),
                Hole::Number => number(inside, at),
                Hole::Words if is_name(inside) => Some(bare(inside)),
                Hole::Words if inside.contains(". ") => None,
                Hole::Words => self.known(inside, at),
            };
            let Some(text) = text else { return false };
            found.push((hole, text));
            let fits = self.fill(&words[end + next.len()..], &holes[1..], &after[1..], at, found);
            if !fits {
                found.pop();
            }
            fits
        })
    }

    /// "12 December 2026" and "5 Dec, 2026". Without a year they are lines of the table.
    fn date(&self, words: &str, at: usize) -> Option<String> {
        let (day, year) = words.rsplit_once(' ')?;
        if year.len() != 4 || !year.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let day = day.trim_end_matches(',');
        let (number, month) = day.split_once(' ')?;
        if number.len() > 2 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        // Spanish says "12 de diciembre de 2026", and so does the day without a year.
        let day = self.line(&format!("{number} {month}"), at)?;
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
    // Lengths of time have no other way to be written.
    if words.contains(':') && words.bytes().all(|byte| byte.is_ascii_digit() || byte == b':') {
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
