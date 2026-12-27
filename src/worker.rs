//! Slow work happens on background threads and reports back here, so frames never wait.
use crate::{
    art::{Key, Loaded},
    settings::News,
    state::Entry,
};
use bevy::prelude::*;
use onlauncher_core::{
    Deal, Details, Game, Requirement,
    achievements::Achievements,
    history::History,
    library::{Peek, owned::Owned},
    meta::{BeatTimes, SharpArt},
    play::Session,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};

/// How long a game takes, and the page to read more on.
#[derive(Clone, Debug)]
pub struct Beat {
    pub times: Option<BeatTimes>,
    pub link: String,
}

pub enum Msg {
    Library(Vec<Game>),
    History(History),
    /// Games that are not installed, and the number of the question this answers.
    Owned(Owned, u64),
    /// Something about the library, and the number of the look that found it.
    Found(Box<crate::stock::Found>, u64),
    /// A store was asked to install a game.
    Installing(Result<(), String>),
    Details(String, Result<Details, String>),
    Offers(String, Result<Vec<Deal>, String>),
    Beat(String, Beat),
    Needs(String, Vec<Requirement>),
    /// What a game knows about the user's achievements.
    Achievements(String, Achievements),
    /// Pictures of achievements, by address. None could not be fetched.
    Pictures(Vec<(String, Option<PathBuf>)>),
    /// About the options of a game, by the id of the copy that starts.
    Options(String, crate::options::News),
    /// News, facts and add-ons of a game.
    More(String, crate::state::Found),
    /// The user's own pictures of a game, and how many there are in all.
    Own(String, Vec<onlauncher_core::library::OwnShot>, usize),
    /// The games that wait for an update, by id.
    Updates(bevy::platform::collections::HashMap<String, onlauncher_core::library::Update>),
    Deals(Result<Vec<Deal>, String>),
    /// An answer with prices, and the number of the country they are for.
    Priced(Box<Msg>, u64),
    /// Metacritic score and share of good reviews of a game on sale, by Steam id.
    Scores(u32, (Option<u32>, Option<u32>)),
    /// What is in a folder, or None if it can't be opened.
    Folder(PathBuf, Option<Vec<Entry>>),
    Settings(News),
    Quick(crate::quick::News),
    Shop(crate::state::prices::News),
    Market(crate::state::market::News),
    /// Where the letters are on the keyboard of this PC.
    Layout(onlauncher_core::letters::Layout),
    /// A game, and what is needed to follow it.
    Launched(Game, Result<Box<Session>, onlauncher_core::library::Refused>),
    /// The picture of a year was written.
    Saved(Result<PathBuf, String>),
    /// The art of a Steam game that a friend plays.
    FriendArt(u32, SharpArt),
    Picture(Key, Option<Loaded>),
    /// What adding a file or folder would bring, and the round it was asked in.
    Peek(PathBuf, u64, Peek),
    /// A job panicked, so its answer will never come.
    Crashed,
}

/// None if the job panicked.
pub fn catch<T>(job: impl FnOnce() -> T) -> Option<T> {
    // The job owns what it works on, so nothing half-done is seen again.
    catch_unwind(AssertUnwindSafe(job)).ok()
}

#[derive(Resource)]
pub struct Worker {
    tx: mpsc::Sender<Msg>,
    rx: Mutex<mpsc::Receiver<Msg>>,
}

impl Default for Worker {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx: Mutex::new(rx) }
    }
}

impl Worker {
    pub fn run(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            // Nobody listens any more once the app closes.
            let _ = tx.send(catch(job).unwrap_or(Msg::Crashed));
        });
    }

    /// Runs a job again and again on its own thread, until it returns None.
    pub fn keep_running(&self, mut job: impl FnMut() -> Option<Msg> + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            loop {
                // It may panic over one thing and still manage the next.
                let Some(msg) = catch(&mut job).unwrap_or(Some(Msg::Crashed)) else { return };
                if tx.send(msg).is_err() {
                    return;
                }
            }
        });
    }

    /// A few at a time, so a burst of answers never costs a frame.
    pub fn take(&self, limit: usize) -> Vec<Msg> {
        self.rx.lock().map(|rx| rx.try_iter().take(limit).collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_an_answer() {
        let worker = Worker::default();
        worker.run(|| panic!("on purpose"));
        let answer = worker.rx.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5));
        assert!(matches!(answer, Ok(Msg::Crashed)));
    }
}
