//! What is known about every game at once, to sort and filter by.
//!
//! Most of it comes from Steam's own files on this computer. The rest is what was looked up before,
//! and [`learn`] looks up one more game, for a thread that goes through them slowly.
use super::disk::Sizes;
use super::stores;
use crate::meta;
use crate::model::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    Partial,
    Full,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub genres: Vec<String>,
    /// Unix seconds.
    pub released: Option<u64>,
    pub controller: Option<Controller>,
    /// Has something for one player.
    pub solo: bool,
    /// Has something for several players, with or against each other.
    pub together: bool,
    pub coop: bool,
    /// Several players in front of one screen.
    pub couch: bool,
    /// How long the story takes.
    pub hours: Option<f32>,
    /// Bytes on disk.
    pub size: Option<u64>,
    /// Name of the drive it is on.
    pub drive: Option<String>,
}

impl Facts {
    pub fn year(&self) -> Option<u32> {
        let days = i64::try_from(self.released? / 86_400).ok()?;
        crate::history::Date::from_number(days).year.try_into().ok()
    }

    /// Keeps what is known already.
    fn add(&mut self, other: Facts) {
        if self.genres.is_empty() {
            self.genres = other.genres;
        }
        self.released = self.released.or(other.released);
        self.controller = self.controller.or(other.controller);
        self.solo |= other.solo;
        self.together |= other.together;
        self.coop |= other.coop;
        self.couch |= other.couch;
        self.hours = self.hours.or(other.hours);
    }
}

/// By game id.
pub type AllFacts = HashMap<String, Facts>;

/// Reads files only and goes nowhere online. Takes a while, so call it from a background thread.
pub fn gather(games: &[Game], config: &Config, sizes: &Sizes) -> AllFacts {
    let ids = games.iter().filter_map(|game| game.steam_appid).collect();
    let mut steam = stores::steam_facts(&ids);
    let mut drives = super::disk::Drives::default();
    games
        .iter()
        .map(|game| {
            let mut facts = game.steam_appid.and_then(|id| steam.remove(&id)).unwrap_or_default();
            facts.add(meta::offline(|| looked_up(game, config, facts.genres.is_empty())));
            facts.size = sizes.of(game);
            facts.drive = super::disk::place(game).and_then(|place| drives.name_of(place));
            (game.id.clone(), facts)
        })
        .collect()
}

/// Looks up what [`gather`] could not find. `online` is false when everything was known from before, so
/// there is no need to pause until the next game. Blocking.
pub fn learn(game: &Game, config: &Config, known: &Facts) -> Learned {
    let before = meta::requests();
    let mut facts = known.clone();
    facts.add(looked_up(game, config, known.genres.is_empty()));
    Learned { facts, online: meta::requests() != before }
}

pub struct Learned {
    pub facts: Facts,
    pub online: bool,
}

fn looked_up(game: &Game, config: &Config, store: bool) -> Facts {
    let mut facts = if store { meta::store_facts(game) } else { Facts::default() };
    let times = meta::beat_times(game, config).ok().flatten();
    facts.hours = times.and_then(|times| times.main.or(times.extras)).filter(|hours| hours.is_finite());
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_year() {
        let released = |time| Facts { released: Some(time), ..Facts::default() }.year();
        assert_eq!(released(1_577_836_800), Some(2020));
        assert_eq!(released(1_577_836_799), Some(2019));
        assert_eq!(Facts::default().year(), None);
    }

    #[test]
    fn what_is_known_stays() {
        let mut facts = Facts { genres: vec!["RPG".into()], coop: true, ..Facts::default() };
        facts.add(Facts { genres: vec!["Action".into()], hours: Some(4.0), couch: true, ..Facts::default() });
        assert_eq!((facts.genres[0].as_str(), facts.hours, facts.coop, facts.couch), ("RPG", Some(4.0), true, true));
    }
}
