//! Slow work runs on background threads and reports back here, so frames never wait.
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
    meta::{BeatTimes, SharpArt, pictures::Alike},
    play::Session,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};

/// The message when a job panicked.
pub const PANICKED: &str = "Something went wrong. Try again.";

/// How long a game takes, and the page with more about it.
#[derive(Clone, Debug)]
pub struct Beat {
    pub times: Option<BeatTimes>,
    pub link: String,
}

pub enum Msg {
    Library(Vec<Game>),
    History(History),
    /// Games that are not installed, and the number of the request.
    Owned(Owned, u64),
    /// A result about the library, and the number of its scan.
    Found(Box<crate::stock::Found>, u64),
    /// A store was asked to install a game.
    Installing(Result<(), String>),
    Details(String, Result<Details, String>),
    Offers(String, Result<Vec<Deal>, String>),
    Beat(String, Beat),
    Needs(String, Vec<Requirement>),
    /// The user's achievements in a game.
    Achievements(String, Achievements),
    /// Pictures of achievements, by address. None could not be fetched.
    Pictures(Vec<(String, Option<PathBuf>)>),
    /// About the options of a game, by the id of the copy that starts.
    Options(String, crate::options::News),
    /// Games on Steam that could be this one.
    Alike(String, Result<Vec<Alike>, String>),
    /// The user chose the matching game on Steam, and its pictures were fetched.
    Same(String, Result<(), String>),
    /// News, facts and add-ons of a game.
    More(String, crate::state::Found),
    /// The user's own pictures of a game, and how many there are.
    Own(String, Vec<onlauncher_core::library::OwnShot>, usize),
    /// The games that have an update waiting, by id.
    Updates(bevy::platform::collections::HashMap<String, onlauncher_core::library::Update>),
    Deals(Result<Vec<Deal>, String>),
    /// An answer with prices, and the number of the country they are for.
    Priced(Box<Msg>, u64),
    /// Metacritic score and share of good reviews of a game on sale, by Steam id.
    Scores(u32, (Option<u32>, Option<u32>)),
    /// The content of a folder, or None if it can't be opened.
    Folder(PathBuf, Option<Vec<Entry>>),
    Settings(News),
    Quick(crate::quick::News),
    Shop(crate::state::prices::News),
    Market(crate::state::market::News),
    /// The keyboard layout of this PC.
    Layout(onlauncher_core::letters::Layout),
    /// A game, and what is needed to follow it.
    Launched(Game, Result<Box<Session>, onlauncher_core::library::Refused>),
    /// The picture of a year was saved.
    Saved(Result<PathBuf, String>),
    /// The art of a Steam game that a friend plays.
    FriendArt(u32, SharpArt),
    Picture(Key, Option<Loaded>),
    /// What adding a file or folder would bring, and the number of the request.
    Peek(PathBuf, u64, Peek),
    /// A job panicked, so its answer will never come.
    Crashed,
}

/// None if the job panicked.
pub fn catch<T>(job: impl FnOnce() -> T) -> Option<T> {
    // The job owns its data, so nothing half-finished is used again.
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
            // The receiver is gone once the app closes.
            let _ = tx.send(catch(job).unwrap_or(Msg::Crashed));
        });
    }

    /// Runs a job that has several answers, one after the other.
    pub fn stream(&self, job: impl FnOnce(&dyn Fn(Msg)) + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let send = |msg| drop(tx.send(msg));
            if catch(|| job(&send)).is_none() {
                send(Msg::Crashed);
            }
        });
    }

    /// Runs a job repeatedly on its own thread, until it returns None.
    pub fn keep_running(&self, mut job: impl FnMut() -> Option<Msg> + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            loop {
                // It may panic once and still work the next time.
                let Some(msg) = catch(&mut job).unwrap_or(Some(Msg::Crashed)) else { return };
                if tx.send(msg).is_err() {
                    return;
                }
            }
        });
    }

    /// A few at a time, so many answers at once never take a whole frame.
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
