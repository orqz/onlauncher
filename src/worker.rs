//! Slow work happens on background threads and reports back here, so frames never wait.
use crate::state::Entry;
use bevy::prelude::*;
use onlauncher_core::{Deal, Details, Game, Requirement, meta::BeatTimes};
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
    Details(String, Result<Details, String>),
    Offers(String, Result<Vec<Deal>, String>),
    Beat(String, Beat),
    Needs(String, Vec<Requirement>),
    Deals(Result<Vec<Deal>, String>),
    /// What is in a folder, or None if it can't be opened.
    Folder(PathBuf, Option<Vec<Entry>>),
    Launched(Result<(), String>),
    Picture(PathBuf, Option<Image>),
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
        std::thread::spawn(move || tx.send(job()));
    }

    /// A few at a time, so uploading pictures never costs a frame.
    pub fn take(&self, limit: usize) -> Vec<Msg> {
        self.rx.lock().map(|rx| rx.try_iter().take(limit).collect()).unwrap_or_default()
    }
}
