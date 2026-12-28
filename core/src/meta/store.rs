//! Steam's store data on a game as [`Facts`], and a way to use only what was saved before.
use super::*;
use crate::history::Date;
use crate::library::facts::{Controller, Facts};
use std::cell::Cell;

thread_local! {
    static OFFLINE: Cell<bool> = const { Cell::new(false) };
    static REQUESTS: Cell<u64> = const { Cell::new(0) };
}

/// Runs `ask` with all requests of this module answered from the cache, however old it is.
pub(crate) fn offline<T>(ask: impl FnOnce() -> T) -> T {
    /// Also restores the state after a panic, as threads are used again.
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            OFFLINE.set(self.0);
        }
    }
    let _restore = Restore(OFFLINE.replace(true));
    ask()
}

/// Called before every request. An error means that no request is allowed now.
pub(super) fn may_ask() -> Result<(), String> {
    if OFFLINE.get() {
        return Err("Not looked up yet.".into());
    }
    REQUESTS.set(REQUESTS.get() + 1);
    Ok(())
}

/// How many requests this thread has made.
pub(crate) fn requests() -> u64 {
    REQUESTS.get()
}

/// Numbers of the store categories, the same on the web and in Steam's own files.
const ALONE: &[u32] = &[2];
const TOGETHER: &[u32] = &[1, 9, 20, 24, 27, 36, 37, 38, 39, 47, 48, 49];
const CO_OP: &[u32] = &[9, 38, 39, 48];
const ONE_SCREEN: &[u32] = &[24, 37, 39];

impl Facts {
    pub(crate) fn add_categories(&mut self, categories: &[u32]) {
        let any = |wanted: &[u32]| wanted.iter().any(|id| categories.contains(id));
        self.solo |= any(ALONE);
        self.together |= any(TOGETHER);
        self.coop |= any(CO_OP);
        self.couch |= any(ONE_SCREEN);
        if any(&[28]) {
            self.controller = Some(Controller::Full);
        } else if any(&[18]) {
            self.controller = self.controller.or(Some(Controller::Partial));
        }
    }
}

pub(crate) fn store_facts(game: &Game) -> Facts {
    sure_appid(game).and_then(steam_app).map(|app| facts(&app)).unwrap_or_default()
}

fn facts(app: &Value) -> Facts {
    let genres = list(&app["genres"]).iter().map(|genre| text(&genre["description"]));
    let categories: Vec<u32> = list(&app["categories"]).iter().filter_map(|c| Some(number(&c["id"])? as u32)).collect();
    let mut facts = Facts {
        genres: genres.filter(|genre| !genre.is_empty()).collect(),
        released: day_in(&text(&app["release_date"]["date"])),
        controller: match text(&app["controller_support"]).as_str() {
            "full" => Some(Controller::Full),
            "partial" => Some(Controller::Partial),
            _ => None,
        },
        ..Facts::default()
    };
    facts.add_categories(&categories);
    facts
}

/// Unix seconds of a date such as "9 Dec, 2019", "Dec 9, 2019" or just "2019".
fn day_in(date: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let year = year_in(date).filter(|year| (1970..=2100).contains(year))?;
    let words: Vec<String> =
        date.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase).filter(|word| !word.is_empty()).collect();
    let month = words.iter().find_map(|word| MONTHS.iter().position(|month| word.starts_with(month)));
    let day = words.iter().filter_map(|word| word.parse().ok()).find(|day| (1..=31).contains(day));
    let date = Date { year: year as i32, month: month.map_or(1, |at| at as u8 + 1), day: day.unwrap_or(1) };
    u64::try_from(date.number()).ok().map(|days| days * 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_store_page() {
        let facts = facts(&json!({
            "genres": [{"id": "1", "description": "Action"}, {"description": 3}],
            "categories": [{"id": 9}, {"id": 24}, {"id": "28"}, {}],
            "release_date": {"date": "9 Dec, 2019"},
        }));
        assert_eq!((&*facts.genres, facts.coop, facts.couch), (&["Action".to_owned()][..], true, true));
        assert_eq!((facts.controller, facts.year()), (Some(Controller::Full), Some(2019)));
        assert_eq!(super::facts(&json!(null)), Facts::default());
    }

    #[test]
    fn reads_dates_in_any_order() {
        let day = |text| day_in(text).map(|time| Date::from_number((time / 86_400) as i64));
        let date = |year, month, day| Some(Date { year, month, day });
        assert_eq!(day("9 Dec, 2019"), date(2019, 12, 9));
        assert_eq!(day("Dec 9, 2019"), date(2019, 12, 9));
        assert_eq!(day("Q3 2024"), date(2024, 1, 1));
        assert_eq!((day("Coming soon"), day("0001")), (None, None));
    }

    #[test]
    fn asks_nobody_while_offline() {
        let before = requests();
        let answer = offline(|| {
            let _ = std::panic::catch_unwind(|| offline(|| panic!("on purpose")));
            fetch("https://example.invalid/", 10).and(polite::fetch("https://example.invalid/", 10))
        });
        assert_eq!((answer.is_err(), requests()), (true, before));
        assert!(may_ask().is_ok() && requests() == before + 1);
    }
}
