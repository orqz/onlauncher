//! The big Steam sales that Valve has announced. Nothing here is guessed: when the list runs out,
//! there is no next sale until someone adds it from the page below.
use super::*;

/// Year, month and day.
type Day = (i32, u8, u8);

/// <https://partner.steamgames.com/doc/marketing/upcoming_events>, read on 27 December 2026.
/// The autumn sale of 2027 had no dates yet.
const ANNOUNCED: &[(&str, Day, Day)] = &[
    ("Steam Winter Sale", (2026, 12, 17), (2027, 1, 4)),
    ("Steam Spring Sale", (2027, 3, 18), (2027, 3, 25)),
    ("Steam Summer Sale", (2027, 6, 24), (2027, 7, 8)),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Sale {
    pub name: &'static str,
    pub first: Date,
    pub last: Date,
    /// Days until it starts. 0 while it runs.
    pub days: u32,
}

impl Sale {
    pub fn runs(&self) -> bool {
        self.days == 0
    }

    /// "Steam Spring Sale starts on 18 March".
    pub fn words(&self) -> String {
        match self.days {
            0 => format!("{} runs until {}", self.name, date_words(self.last)),
            _ => format!("{} starts on {}", self.name, date_words(self.first)),
        }
    }
}

/// The sale that runs today.
pub fn running(today: Date) -> Option<Sale> {
    all(today).find(Sale::runs)
}

/// The next announced sale that has not started.
pub fn next_sale(today: Date) -> Option<Sale> {
    all(today).find(|sale| !sale.runs())
}

fn all(today: Date) -> impl Iterator<Item = Sale> {
    let date = |(year, month, day)| Date { year, month, day };
    let sales = ANNOUNCED.iter().map(move |&(name, first, last)| {
        let days = (date(first).number() - today.number()).max(0) as u32;
        Sale { name, first: date(first), last: date(last), days }
    });
    sales.filter(move |sale| sale.last >= today)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_only_what_was_announced() {
        let on = |year, month, day| Date { year, month, day };
        let words = |sale: Option<Sale>| sale.map(|sale| sale.words());
        assert_eq!(words(running(on(2026, 12, 27))).as_deref(), Some("Steam Winter Sale runs until 4 January"));
        assert_eq!(words(next_sale(on(2026, 12, 27))).as_deref(), Some("Steam Spring Sale starts on 18 March"));
        assert_eq!(next_sale(on(2027, 3, 17)).unwrap().days, 1);
        assert_eq!(running(on(2027, 3, 26)), None);
        assert_eq!(next_sale(on(2027, 7, 1)), None);
        assert_eq!(running(on(2030, 1, 1)), None);
    }
}
