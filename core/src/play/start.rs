//! The progress of a store between Play and the game, shared by the threads that follow a start.
#[cfg(target_os = "linux")]
use super::{hyprland::Hyprland, stop::Stopper};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wait {
    #[default]
    Unknown,
    /// Steam itself is still starting.
    Steam,
    /// The game is being updated.
    Update,
    /// Steam prepares the graphics, with the progress in percent if it is known.
    Shaders(Option<u8>),
    /// The user has to answer something in Steam.
    Question,
}

#[derive(Default)]
struct State {
    wait: Wait,
    /// Steam reports the progress.
    steam: bool,
    failed: bool,
    over: bool,
    /// Whether the window of the game is there, where that can be known.
    window: Option<bool>,
    show: bool,
    #[cfg(target_os = "linux")]
    stopper: Option<Stopper>,
    /// A program that has a window for the game without belonging to it, and the windows it had before.
    #[cfg(target_os = "linux")]
    adopted: Option<(u64, Vec<String>)>,
}

#[derive(Clone, Default)]
pub struct Start(Arc<Mutex<State>>);

impl Start {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows Steam's window. Only there can the user skip or cancel a step.
    pub fn show_store(&self) {
        self.state().show = true;
    }

    /// Whether [`Start::show_store`] has an effect.
    pub fn can_show_store(&self) -> bool {
        self.state().steam
    }

    /// Whether the window of the game was seen.
    pub fn has_window(&self) -> bool {
        self.window() == Some(true)
    }

    /// Whether it had a window and no error is known, so the user closed it.
    pub fn went_well(&self) -> bool {
        self.has_window() && !self.has_failed()
    }

    pub(super) fn wait(&self) -> Wait {
        self.state().wait
    }

    pub(super) fn has_failed(&self) -> bool {
        self.state().failed
    }

    /// Whether the window of the game was there, where that can be known.
    pub(super) fn window(&self) -> Option<bool> {
        self.state().window
    }

    /// Whether a program that got the game from a launcher still has the window for it.
    pub(super) fn is_open(&self) -> bool {
        #[cfg(target_os = "linux")]
        if let Some((program, old)) = self.state().adopted.clone() {
            let windows = Hyprland::find().map(|desktop| desktop.known_windows()).unwrap_or_default();
            return windows.iter().any(|window| window.pid == program && !old.contains(&window.address));
        }
        false
    }

    /// The game has ended, or nothing follows it any longer.
    pub(super) fn end(&self) {
        self.state().over = true;
    }
}

#[cfg(target_os = "linux")]
impl Start {
    pub(super) fn follow(&self, steam: bool, sees_windows: bool) {
        let mut state = self.state();
        state.steam = steam;
        state.window = sees_windows.then_some(false);
    }

    pub(super) fn tell(&self, wait: Wait) {
        self.state().wait = wait;
    }

    pub(super) fn fail(&self) {
        self.state().failed = true;
    }

    pub(super) fn knows(&self, stopper: Stopper) {
        self.state().stopper = Some(stopper);
    }

    /// As [`Stopper::owns`].
    pub(super) fn belongs(&self, program: u64, is_new: bool) -> Option<bool> {
        let stopper = self.state().stopper.clone();
        stopper?.owns(program, is_new)
    }

    pub(super) fn adopt(&self, program: u64, old: Vec<String>) {
        self.state().adopted = Some((program, old));
    }

    pub(super) fn window_seen(&self) {
        self.state().window = Some(true);
    }

    /// From now on its window can't be recognised, if it is not there yet.
    pub(super) fn stop_looking(&self) {
        self.state().window.take_if(|seen| !*seen);
    }

    pub(super) fn is_over(&self) -> bool {
        self.state().over
    }

    /// Whether the user asked for Steam's window since the last call.
    pub(super) fn wants_store(&self) -> bool {
        std::mem::take(&mut self.state().show)
    }
}
