//! Looks into folders on background threads, only for as long as somebody wants to know.
use crate::worker::{Msg, Worker};
use onlauncher_core::{Config, library};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
};

/// Two, so that one slow drive does not hold up everything else.
const THREADS: usize = 2;

#[derive(Default)]
struct Orders {
    /// Most urgent first.
    wanted: Vec<PathBuf>,
    busy: Vec<PathBuf>,
    round: u64,
    config: Arc<Config>,
}

#[derive(Default)]
struct Desk {
    orders: Mutex<Orders>,
    changed: Condvar,
}

#[derive(Default)]
pub struct Scout {
    desk: Arc<Desk>,
    /// What was asked for last.
    asked: (u64, Vec<PathBuf>),
}

impl Scout {
    /// Replaces everything asked for before. What is not wanted any more is dropped, also half way.
    /// Answers carry the `round`, which goes up whenever `config` changes.
    pub fn send(&mut self, wanted: Vec<PathBuf>, round: u64, config: &Config, worker: &Worker) {
        let now = (round, wanted);
        if self.asked == now {
            return;
        }
        let first = self.asked.0 == 0;
        if let Ok(mut orders) = self.desk.orders.lock() {
            if round != self.asked.0 {
                orders.config = Arc::new(config.clone());
                orders.round = round;
            }
            orders.wanted.clone_from(&now.1);
        }
        self.asked = now;
        self.desk.changed.notify_all();
        for _ in 0..if first { THREADS } else { 0 } {
            let desk = self.desk.clone();
            worker.keep_running(move || desk.work());
        }
    }
}

impl Desk {
    /// Blocks until there is an answer. None only when another thread broke down.
    fn work(&self) -> Option<Msg> {
        loop {
            let (path, round, config) = self.next()?;
            let look = library::peek(&path, &config, &|| self.wants(&path, round));
            let mut orders = self.orders.lock().ok()?;
            orders.busy.retain(|busy| *busy != path);
            if let Some(look) = look {
                if orders.round == round {
                    orders.wanted.retain(|wanted| *wanted != path);
                }
                return Some(Msg::Peek(path, round, look));
            }
        }
    }

    fn next(&self) -> Option<(PathBuf, u64, Arc<Config>)> {
        let mut orders = self.orders.lock().ok()?;
        loop {
            let path = orders.wanted.iter().find(|path| !orders.busy.contains(path)).cloned();
            if let Some(path) = path {
                orders.busy.push(path.clone());
                return Some((path, orders.round, orders.config.clone()));
            }
            orders = self.changed.wait(orders).ok()?;
        }
    }

    fn wants(&self, path: &Path, round: u64) -> bool {
        self.orders.lock().is_ok_and(|orders| orders.round == round && orders.wanted.iter().any(|p| p == path))
    }
}
