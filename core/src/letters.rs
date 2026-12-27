//! The on-screen keyboard: which keys it has, and what each press does to the text. No drawing here.
use std::process::Command;

pub const COLUMNS: usize = 11;
pub const ROWS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Qwerty,
    Qwertz,
    Azerty,
    Spanish,
    Greek,
}

impl Layout {
    /// From the names Linux uses for keyboards, such as `us`, `de` or `gr`. The first one that is known counts.
    pub fn of(names: &str) -> Self {
        let known = names.split(',').find_map(|name| match name.trim().split(['(', '-', '_']).next()? {
            "de" | "at" | "ch" | "li" | "lu" | "cz" | "sk" | "hu" | "si" | "hr" | "ba" => Some(Layout::Qwertz),
            "fr" | "be" => Some(Layout::Azerty),
            "es" | "latam" => Some(Layout::Spanish),
            // People switch between the two, whichever is named first.
            "gr" | "el" => Some(Layout::Greek),
            _ => None,
        });
        known.unwrap_or_default()
    }

    /// The layout of this PC. May take a moment, so call it from a worker.
    pub fn of_system() -> Self {
        if cfg!(any(test, feature = "throwaway-home")) || !cfg!(target_os = "linux") {
            return Layout::default();
        }
        let answer = Command::new("localectl").arg("status").output().map(|out| out.stdout).unwrap_or_default();
        Self::of(layouts(&String::from_utf8_lossy(&answer)))
    }

    /// Letters a to z come first, then the language's own if it needs a page for them, then signs.
    fn pages(self) -> &'static [Page] {
        match self {
            Layout::Qwerty => &[("abc", ["1234567890-", "qwertyuiop", "asdfghjkl'?", "zxcvbnm,.!"]), SIGNS],
            Layout::Qwertz => &[("abc", ["1234567890-", "qwertzuiop", "asdfghjklöä", "yxcvbnmü.!"]), SIGNS],
            Layout::Azerty => &[("abc", ["1234567890-", "azertyuiop", "qsdfghjklm?", "wxcvbn',.!"]), SIGNS],
            Layout::Spanish => &[("abc", ["1234567890-", "qwertyuiop", "asdfghjklñ?", "zxcvbnm,.!"]), SIGNS],
            Layout::Greek => &[
                ("abc", ["1234567890-", "qwertyuiop", "asdfghjkl'?", "zxcvbnm,.!"]),
                ("αβγ", ["1234567890-", "ςερτυθιοπ'", "ασδφγηξκλ:;", "ζχψωβνμ,.!"]),
                SIGNS,
            ],
        }
    }
}

/// Its name on the key that leads to it, and its keys. The second row leaves room for the key that deletes at its
/// end, and the fourth for shift at its start.
type Page = (&'static str, [&'static str; 4]);

const SIGNS: Page = ("#+=", ["1234567890-", "@#€$%&*()/", "+=\"':;_[]|?", "<>~^\\{},.!"]);

fn layouts(status: &str) -> &str {
    status.lines().find_map(|line| line.trim().strip_prefix("X11 Layout:")).unwrap_or_default().trim()
}

/// Other forms of a letter, for a key that is held.
pub fn accents(letter: char) -> &'static str {
    match letter {
        'a' => "áàâäãåæ",
        'c' => "çćč",
        'e' => "éèêëę",
        'i' => "íìîïı",
        'n' => "ñń",
        'o' => "óòôöõøœ",
        's' => "ßśš",
        'u' => "úùûüů",
        'y' => "ýÿ",
        'z' => "žźż",
        'α' => "ά",
        'ε' => "έ",
        'η' => "ή",
        'ι' => "ίϊΐ",
        'ο' => "ό",
        'υ' => "ύϋΰ",
        'ω' => "ώ",
        '.' => ",…:",
        '\'' => "\"`´",
        '?' => "¿",
        '!' => "¡",
        '-' => "–_",
        '€' => "£¥$",
        _ => "",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter(char),
    Delete,
    Shift,
    /// Goes to the next page.
    Page,
    Space,
    Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shift {
    #[default]
    Off,
    /// For one letter.
    Once,
    Locked,
}

/// One key: where it starts, how many columns it takes, and what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cap {
    pub row: usize,
    pub column: usize,
    pub width: usize,
    pub key: Key,
}

pub struct Typist {
    layout: Layout,
    page: usize,
    pub shift: Shift,
    /// The key in focus. The column stays while a wide key is crossed, so that going on ends where it began.
    row: usize,
    column: usize,
    text: Vec<char>,
    /// Before which letter the next one goes.
    cursor: usize,
    longest: usize,
    /// It must not be shown.
    pub secret: bool,
    /// Other forms of the key that is held, and which of them is in focus.
    pub choice: Option<(Vec<char>, usize)>,
}

impl Typist {
    pub fn new(layout: Layout, text: &str, longest: usize, secret: bool) -> Self {
        let text: Vec<char> = text.chars().filter(|c| !c.is_control()).take(longest).collect();
        let shift = if text.is_empty() && !secret { Shift::Once } else { Shift::Off };
        // The middle of the keyboard, near everything.
        Self { layout, page: 0, shift, row: 2, column: 5, cursor: text.len(), text, longest, secret, choice: None }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// The text before and after the cursor, as it may be shown.
    pub fn shown(&self) -> (String, String) {
        let show = |part: &[char]| part.iter().map(|c| if self.secret { '•' } else { *c }).collect();
        (show(&self.text[..self.cursor]), show(&self.text[self.cursor..]))
    }

    /// The letter before the cursor.
    pub fn before(&self) -> Option<char> {
        self.text[..self.cursor].last().copied()
    }

    /// The name of the page that the page key leads to.
    pub fn next_page(&self) -> &'static str {
        let pages = self.layout.pages();
        pages[(self.page + 1) % pages.len()].0
    }

    pub fn caps(&self) -> Vec<Cap> {
        let mut caps = vec![];
        for (row, letters) in self.layout.pages()[self.page].1.iter().enumerate() {
            let start = (row == 3) as usize;
            let letters = letters.chars().enumerate();
            caps.extend(letters.map(|(at, letter)| Cap {
                row,
                column: at + start,
                width: 1,
                key: Key::Letter(self.cased(letter)),
            }));
        }
        caps.push(Cap { row: 1, column: 10, width: 1, key: Key::Delete });
        caps.push(Cap { row: 3, column: 0, width: 1, key: Key::Shift });
        caps.push(Cap { row: 4, column: 0, width: 2, key: Key::Page });
        caps.push(Cap { row: 4, column: 2, width: 6, key: Key::Space });
        caps.push(Cap { row: 4, column: 8, width: 3, key: Key::Done });
        caps
    }

    fn cased(&self, letter: char) -> char {
        // The capital of ß is two letters, and nobody expects one from a sign.
        let mut upper = letter.to_uppercase();
        match (self.shift, upper.next(), upper.next()) {
            (Shift::Once | Shift::Locked, Some(capital), None) => capital,
            _ => letter,
        }
    }

    pub fn focus(&self) -> Cap {
        let here = |cap: &Cap| cap.row == self.row && (cap.column..cap.column + cap.width).contains(&self.column);
        self.caps().into_iter().find(here).unwrap_or(Cap { row: 4, column: 2, width: 6, key: Key::Space })
    }

    /// Goes to a key that was clicked.
    pub fn point(&mut self, row: usize, column: usize) {
        (self.row, self.column) = (row.min(ROWS - 1), column.min(COLUMNS - 1));
        self.choice = None;
    }

    /// Moves by one key, around the edges on both sides. Returns false when there is none that way.
    pub fn step(&mut self, right: i32, down: i32) -> bool {
        if let Some((forms, at)) = &mut self.choice {
            let next = (*at as i32 + right).clamp(0, forms.len() as i32 - 1) as usize;
            return std::mem::replace(at, next) != next;
        }
        let row = self.row as i32 + down;
        if !(0..ROWS as i32).contains(&row) {
            return false;
        }
        self.row = row as usize;
        if right != 0 {
            let cap = self.focus();
            let next = if right > 0 { cap.column + cap.width } else { cap.column + COLUMNS - 1 };
            self.column = next % COLUMNS;
        }
        true
    }

    /// Types a letter, or does what the key is for. Returns true when the text is done.
    pub fn press(&mut self) -> bool {
        if let Some((forms, at)) = self.choice.take() {
            self.put(forms[at]);
            return false;
        }
        match self.focus().key {
            Key::Letter(letter) => self.put(letter),
            Key::Delete => _ = self.delete(),
            Key::Shift => self.shift(),
            Key::Page => self.turn_page(),
            Key::Space => self.put(' '),
            Key::Done => return true,
        }
        false
    }

    /// The key in focus is held after its letter was typed. That letter becomes the first of the forms to choose from.
    pub fn hold(&mut self) -> bool {
        let Key::Letter(letter) = self.focus().key else { return false };
        let typed = self.cursor.checked_sub(1).map(|at| self.text[at]);
        // Shift for one letter is over by now.
        let small = typed.and_then(|typed| typed.to_lowercase().next()).unwrap_or(letter);
        let capital = typed.is_some_and(char::is_uppercase);
        let forms = accents(small).chars().map(|form| {
            let mut upper = form.to_uppercase();
            match (capital, upper.next(), upper.next()) {
                (true, Some(upper), None) => upper,
                _ => form,
            }
        });
        let mut forms: Vec<char> = forms.collect();
        let (false, Some(typed)) = (forms.is_empty(), typed) else { return false };
        self.delete();
        forms.insert(0, typed);
        self.choice = Some((forms, 0));
        true
    }

    pub fn put(&mut self, letter: char) {
        if self.text.len() < self.longest && !letter.is_control() {
            self.text.insert(self.cursor, letter);
            self.cursor += 1;
        }
        if self.shift == Shift::Once {
            self.shift = Shift::Off;
        }
    }

    pub fn delete(&mut self) -> bool {
        self.choice = None;
        let Some(at) = self.cursor.checked_sub(1) else { return false };
        self.text.remove(at);
        self.cursor = at;
        true
    }

    pub fn walk(&mut self, right: bool) -> bool {
        self.choice = None;
        let next = if right { (self.cursor + 1).min(self.text.len()) } else { self.cursor.saturating_sub(1) };
        std::mem::replace(&mut self.cursor, next) != next
    }

    /// Once for one letter, twice for all, a third time for none.
    pub fn shift(&mut self) {
        self.shift = match self.shift {
            Shift::Off => Shift::Once,
            Shift::Once => Shift::Locked,
            Shift::Locked => Shift::Off,
        };
    }

    pub fn turn_page(&mut self) {
        self.page = (self.page + 1) % self.layout.pages().len();
        self.choice = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Layout; 5] = [Layout::Qwerty, Layout::Qwertz, Layout::Azerty, Layout::Spanish, Layout::Greek];

    #[test]
    fn every_page_fills_the_keyboard() {
        for layout in ALL {
            let mut typist = Typist::new(layout, "x", 10, false);
            for page in 0..layout.pages().len() {
                let mut taken = [[0; COLUMNS]; ROWS];
                for cap in typist.caps() {
                    (cap.column..cap.column + cap.width).for_each(|column| taken[cap.row][column] += 1);
                }
                assert_eq!(taken, [[1; COLUMNS]; ROWS], "{layout:?} {page}");
                typist.turn_page();
            }
        }
    }

    #[test]
    fn every_layout_has_what_start_options_need() {
        for layout in ALL {
            let mut typist = Typist::new(layout, "x", 10, false);
            let mut letters: String = String::new();
            for _ in layout.pages() {
                letters.extend(typist.caps().iter().filter_map(|cap| match cap.key {
                    Key::Letter(letter) => Some(letter),
                    _ => None,
                }));
                typist.turn_page();
            }
            for needed in "abcdefghijklmnopqrstuvwxyz0123456789-_=%/.,:\"'@".chars() {
                assert!(letters.contains(needed), "{layout:?} has no {needed}");
            }
        }
    }

    #[test]
    fn moving_goes_around_and_remembers_the_column() {
        let mut typist = Typist::new(Layout::Qwerty, "x", 10, false);
        assert_eq!(typist.focus().key, Key::Letter('h'));
        assert!(typist.step(0, 1) && typist.step(0, 1) && !typist.step(0, 1));
        assert_eq!(typist.focus().key, Key::Space);
        typist.step(0, -1);
        assert_eq!(typist.focus().key, Key::Letter('b'));
        typist.step(0, 1);
        let walk: Vec<Key> = (0..3)
            .map(|_| {
                typist.step(1, 0);
                typist.focus().key
            })
            .collect();
        assert_eq!(walk, [Key::Done, Key::Page, Key::Space]);
        typist.step(-1, 0);
        typist.step(-1, 0);
        assert_eq!(typist.focus().key, Key::Done);
    }

    #[test]
    fn typing_in_the_middle() {
        let mut typist = Typist::new(Layout::Qwerty, "", 5, false);
        typist.point(1, 2);
        // The first letter is a capital.
        (0..2).for_each(|_| _ = typist.press());
        assert_eq!(typist.text(), "Ee");
        typist.walk(false);
        typist.put('é');
        assert_eq!(typist.shown(), ("Eé".into(), "e".into()));
        assert!(typist.delete() && typist.delete() && !typist.delete());
        assert_eq!(typist.text(), "e");
        "abcdefgh".chars().for_each(|letter| typist.put(letter));
        assert_eq!(typist.text(), "abcde");
        typist.point(4, 9);
        assert!(typist.press());
    }

    #[test]
    fn holding_offers_accents() {
        let mut typist = Typist::new(Layout::Qwerty, "", 5, false);
        typist.point(1, 2);
        typist.press();
        assert!(typist.hold());
        assert_eq!((typist.text().as_str(), typist.choice.as_ref().unwrap().0[0]), ("", 'E'));
        assert!(typist.step(1, 0));
        assert!(!typist.press());
        assert_eq!(typist.text(), "É");
        typist.point(1, 0);
        typist.press();
        assert!(!typist.hold());
        assert_eq!(typist.text(), "Éq");
    }

    #[test]
    fn shift_goes_around_and_secrets_stay_hidden() {
        let mut typist = Typist::new(Layout::Qwertz, "", 9, true);
        assert_eq!(typist.shift, Shift::Off);
        typist.shift();
        typist.shift();
        typist.point(2, 10);
        typist.press();
        typist.press();
        typist.shift();
        typist.press();
        assert_eq!(typist.text(), "ÄÄä");
        assert_eq!(typist.shown().0, "•••");
    }

    #[test]
    fn finds_the_layout_of_the_system() {
        let status = "System Locale: LANG=de_DE.UTF-8\n    VC Keymap: de\n   X11 Layout: de,us\n";
        assert_eq!(Layout::of(layouts(status)), Layout::Qwertz);
        assert_eq!(Layout::of("us,gr"), Layout::Greek);
        assert_eq!(Layout::of("fr(oss)"), Layout::Azerty);
        assert_eq!(Layout::of(layouts("")), Layout::Qwerty);
    }
}
