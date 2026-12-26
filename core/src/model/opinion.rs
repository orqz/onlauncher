//! What the user thinks of a game.
use super::{Config, Shelf};
use serde::{Deserialize, Serialize};

const LONGEST_NOTE: usize = 500;

/// From half a star to five stars. Saved as that number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "f32", into = "f32")]
pub struct Rating(u8);

impl Rating {
    /// From 1 to 10 half stars.
    pub fn from_halves(halves: u8) -> Option<Self> {
        (1..=10).contains(&halves).then_some(Self(halves))
    }

    pub fn halves(self) -> u8 {
        self.0
    }

    pub fn stars(self) -> f32 {
        f32::from(self.0) / 2.0
    }
}

impl From<Rating> for f32 {
    fn from(rating: Rating) -> f32 {
        rating.stars()
    }
}

impl TryFrom<f32> for Rating {
    type Error = &'static str;

    fn try_from(stars: f32) -> Result<Self, Self::Error> {
        // Out of range or no number at all ends up as 0 or 255.
        Self::from_halves((stars * 2.0).round() as u8).ok_or("a rating goes from 0.5 to 5")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opinion {
    pub rating: Option<Rating>,
    pub note: String,
}

impl Config {
    /// Moves a game to a shelf. `now` is in Unix seconds and becomes the date it was finished on.
    pub fn put_on(&mut self, id: &str, shelf: Shelf, now: u64) {
        if shelf != Shelf::Finished {
            self.finished.remove(id);
        } else if self.shelves.get(id) != Some(&Shelf::Finished) {
            self.finished.insert(id.to_owned(), now);
        }
        self.shelves.insert(id.to_owned(), shelf);
    }

    /// Unix seconds. None as well for games finished before onlauncher kept the date.
    pub fn finished_on(&self, id: &str) -> Option<u64> {
        self.finished.get(id).copied()
    }

    pub fn rating(&self, id: &str) -> Option<Rating> {
        self.opinions.get(id)?.rating
    }

    /// Empty when there is none.
    pub fn note(&self, id: &str) -> &str {
        self.opinions.get(id).map_or("", |opinion| &opinion.note)
    }

    /// None takes the rating back.
    pub fn rate(&mut self, id: &str, rating: Option<Rating>) {
        self.opine(id, |opinion| opinion.rating = rating);
    }

    /// Anything beyond 500 letters is cut off.
    pub fn write_note(&mut self, id: &str, note: &str) {
        let note = note.trim().chars().take(LONGEST_NOTE).collect();
        self.opine(id, |opinion| opinion.note = note);
    }

    fn opine(&mut self, id: &str, change: impl FnOnce(&mut Opinion)) {
        let opinion = self.opinions.entry(id.to_owned()).or_default();
        change(opinion);
        if *opinion == Opinion::default() {
            self.opinions.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_are_half_stars() {
        for halves in 1..=10 {
            let rating = Rating::from_halves(halves).unwrap();
            let text = serde_json::to_string(&rating).unwrap();
            assert_eq!(text.parse::<f32>().unwrap(), f32::from(halves) / 2.0);
            assert_eq!(serde_json::from_str::<Rating>(&text).unwrap(), rating);
        }
        assert!(Rating::from_halves(0).is_none() && Rating::from_halves(11).is_none());
        for wrong in ["0", "-3", "5.5", "1e30", "\"good\""] {
            assert!(serde_json::from_str::<Rating>(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn opinions_are_saved_with_the_config() {
        let mut config = Config::default();
        config.rate("a", Rating::from_halves(9));
        config.write_note("a", "  Good\nmusic ");
        config.write_note("b", &"é".repeat(900));
        config.rate("c", Rating::from_halves(2));
        config.rate("c", None);
        let config: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!((config.rating("a").map(Rating::stars), config.note("a")), (Some(4.5), "Good\nmusic"));
        assert_eq!(config.note("b").chars().count(), LONGEST_NOTE);
        assert_eq!((config.rating("c"), config.note("c"), config.opinions.len()), (None, "", 2));
    }

    #[test]
    fn finishing_sets_the_date_once() {
        // From before there were dates.
        let mut config: Config = serde_json::from_str(r#"{ "shelves": { "old": "Finished" } }"#).unwrap();
        config.put_on("old", Shelf::Finished, 9);
        assert_eq!(config.finished_on("old"), None);
        config.put_on("a", Shelf::Finished, 5);
        config.put_on("a", Shelf::Finished, 9);
        assert_eq!(config.finished_on("a"), Some(5));
        config.put_on("a", Shelf::Playing, 10);
        assert_eq!((config.finished_on("a"), config.shelves["a"]), (None, Shelf::Playing));
        config.put_on("a", Shelf::Finished, 11);
        assert_eq!(config.finished_on("a"), Some(11));
    }
}
