//! Opens onlauncher from anywhere: L1 + L2 + R1 + R2 and the PS or Xbox button, all held together.
//!
//! A small copy of this program without a window waits for it. The system starts that copy at login, and it ends by
//! itself when the switch in the settings goes off.
use gilrs::Button;
use onlauncher_core::{autostart::watcher, data_dir};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const BUTTONS: [Button; 5] =
    [Button::LeftTrigger, Button::LeftTrigger2, Button::RightTrigger, Button::RightTrigger2, Button::Mode];
/// How long it takes to notice that it is no longer wanted.
const LOOK: Duration = Duration::from_secs(5);
/// Steam shows a copy of every controller, so one press can come twice.
const ONCE: Duration = Duration::from_secs(2);

pub fn is_watcher() -> bool {
    std::env::args_os().any(|arg| arg == watcher::FLAG)
}

/// Says when all buttons are down. They have to come up again before it counts another time.
#[derive(Default)]
struct Combo {
    held: HashSet<gilrs::GamepadId>,
    last: Option<Instant>,
}

impl Combo {
    fn feel(&mut self, pad: gilrs::GamepadId, down: [bool; BUTTONS.len()], now: Instant) -> bool {
        if down.iter().all(|down| !down) {
            self.held.remove(&pad);
        }
        if !down.iter().all(|down| *down) || !self.held.insert(pad) {
            return false;
        }
        let again = self.last.is_some_and(|last| now.duration_since(last) < ONCE);
        self.last = Some(now);
        !again
    }
}

/// Runs until the switch is off, or until something else on this PC does the same.
pub fn watch() {
    let lock =
        std::fs::create_dir_all(data_dir()).and_then(|()| std::fs::File::create(data_dir().join("watching.lock")));
    let Ok(lock) = lock else { return };
    if lock.try_lock().is_err() {
        return;
    }
    let Ok(mut gilrs) = gilrs::GilrsBuilder::new().with_force_feedback(false).build() else { return };
    let mut combo = Combo::default();
    let mut looked = Instant::now();
    if !watcher::is_wanted() {
        return;
    }
    loop {
        let event = gilrs.next_event_blocking(Some(LOOK));
        if looked.elapsed() >= LOOK {
            looked = Instant::now();
            if !watcher::is_wanted() {
                return;
            }
        }
        let Some(event) = event else {
            // It must not spin when reading fails for good.
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        let Some(pad) = gilrs.connected_gamepad(event.id) else { continue };
        if combo.feel(event.id, BUTTONS.map(|button| pad.is_pressed(button)), Instant::now()) {
            // One that already runs comes to the front.
            let _ = watcher::open();
        }
    }
}
