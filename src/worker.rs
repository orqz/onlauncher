//! Slow work happens on background threads and reports back here, so frames never wait.
use bevy::prelude::*;
use onlauncher_core::{Deal, Details, Game, Requirement};
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};

pub enum Msg {
    Library(Vec<Game>),
    Details(String, Result<Details, String>),
    Offers(String, Result<Vec<Deal>, String>),
    Needs(String, Vec<Requirement>),
    Deals(Result<Vec<Deal>, String>),
    Folder(PathBuf, Vec<PathBuf>),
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
