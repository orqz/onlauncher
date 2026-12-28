//! Draws less often while nothing moves. Any input or change brings the full rate back.
use crate::{aside, backdrop::Boot, motion::Still, state::App};
use bevy::{
    input::{
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseWheel},
    },
    prelude::*,
    winit::{EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent},
};
use onlauncher_core::{desk::Charge, pad::Brand};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

/// Longer than any part of an animation waits before it starts.
const LINGER: f32 = 0.6;
/// The art drifts by less than three pixels a second, so this looks the same as the full rate.
const DRIFTING: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// With reduced motion the art stands still. Results from threads are still checked this often.
const STILL: Duration = Duration::from_millis(100);

/// More input is likely soon after the last. This rate keeps the graphics card just above its lowest clock, where the
/// first movement would stutter.
const READY: Duration = Duration::from_nanos(1_000_000_000 / 120);
const SOON: Duration = Duration::from_secs(45);

/// For slow animations that go on as long as they are visible. The slower rate is enough for them.
#[derive(Component)]
pub struct Calm;

/// Batteries last for hours, so they are checked rarely.
const BATTERIES: Duration = Duration::from_secs(30);

/// A connected controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    pub brand: Brand,
    /// None with a cable, or when it is unknown.
    pub charge: Option<Charge>,
}

#[derive(Default)]
struct Pads {
    all: Mutex<Vec<Pad>>,
    events: AtomicU64,
    /// The next event has to wake the app.
    asleep: AtomicBool,
    /// The PC runs on battery.
    unplugged: AtomicBool,
}

#[derive(Resource)]
pub struct Rest {
    stirred: Instant,
    /// When the user last did something.
    touched: Instant,
    quiet: bool,
    woken: bool,
    pads: Arc<Pads>,
    seen: u64,
}

impl Rest {
    /// Called when something moved in this frame.
    pub fn keep_active(&mut self) {
        self.stirred = Instant::now();
    }

    /// Whether the last frame was followed by a rest.
    pub fn is_quiet(&self) -> bool {
        self.quiet
    }

    /// Whether input ended the rest just now.
    pub fn is_woken(&self) -> bool {
        self.woken
    }

    /// Time since the last input.
    pub fn untouched(&self) -> Duration {
        self.touched.elapsed()
    }

    /// The controllers that are connected.
    pub fn pads(&self) -> Vec<Pad> {
        self.pads.all.lock().map(|all| all.clone()).unwrap_or_default()
    }

    fn pads_moved(&mut self) -> bool {
        let events = self.pads.events.load(SeqCst);
        std::mem::replace(&mut self.seen, events) != events
    }
}

pub fn plugin(app: &mut bevy::app::App) {
    let pads = Arc::new(Pads::default());
    listen(pads.clone(), (**app.world().resource::<EventLoopProxyWrapper>()).clone());
    app.insert_resource(Rest {
        stirred: Instant::now(),
        touched: Instant::now(),
        quiet: false,
        woken: false,
        pads,
        seen: 0,
    })
    .add_systems(First, wake.before(crate::motion::keep_pace))
    .add_systems(Last, rest.run_if(aside::is_here));
}

/// Bevy reads controller events once per frame, which would be late during a rest.
fn listen(pads: Arc<Pads>, waker: bevy::winit::EventLoopProxy<WinitUserEvent>) {
    std::thread::spawn(move || {
        let Ok(mut gilrs) = gilrs::GilrsBuilder::new().with_force_feedback(false).build() else { return };
        let mut looked: Option<Instant> = None;
        loop {
            let event = gilrs.next_event_blocking(Some(BATTERIES));
            let came = event.is_some_and(|event| {
                matches!(event.event, gilrs::EventType::Connected | gilrs::EventType::Disconnected)
            });
            if came || looked.is_none_or(|then| then.elapsed() >= BATTERIES) {
                looked = Some(Instant::now());
                let battery = onlauncher_core::desk::desk().battery();
                pads.unplugged.store(battery.is_some_and(|battery| !battery.charging), SeqCst);
                let all = gilrs.gamepads().map(|(_, pad)| Pad {
                    brand: Brand::of(pad.vendor_id(), pad.name()),
                    charge: charge(pad.power_info()),
                });
                let all = all.collect();
                if let Ok(mut known) = pads.all.lock() {
                    *known = all;
                }
            }
            let Some(event) = event else {
                // Not relevant. It must not use a full core when reading keeps failing.
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            // Sticks at rest are never completely still.
            if matches!(event.event, gilrs::EventType::AxisChanged(_, tilt, _) if tilt.abs() < 0.3) {
                continue;
            }
            pads.events.fetch_add(1, SeqCst);
            if pads.asleep.swap(false, SeqCst) && waker.send_event(WinitUserEvent::WakeUp).is_err() {
                return;
            }
        }
    });
}

fn charge(power: gilrs::PowerInfo) -> Option<Charge> {
    let (percent, charging) = match power {
        gilrs::PowerInfo::Discharging(percent) => (percent, false),
        gilrs::PowerInfo::Charging(percent) => (percent, true),
        gilrs::PowerInfo::Charged => (100, true),
        gilrs::PowerInfo::Unknown | gilrs::PowerInfo::Wired => return None,
    };
    Some(Charge { percent: percent.min(100), charging })
}

fn wake(
    mut rest: ResMut<Rest>,
    mut keys: MessageReader<KeyboardInput>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut pointer: MessageReader<CursorMoved>,
) {
    let counts = [keys.read().count(), buttons.read().count(), wheel.read().count(), pointer.read().count()];
    let input = rest.pads_moved() || counts.iter().any(|count| *count > 0);
    rest.woken = rest.quiet && input;
    if input {
        rest.touched = Instant::now();
        rest.keep_active();
    }
}

type Looks = Or<(
    Changed<UiTransform>,
    Changed<Node>,
    Changed<Text>,
    Changed<TextColor>,
    Changed<BackgroundColor>,
    Changed<BorderColor>,
    Changed<Outline>,
    Changed<BoxShadow>,
    Changed<ImageNode>,
    Changed<Visibility>,
)>;

fn rest(
    app: Res<App>,
    boot: Res<Boot>,
    still: Res<Still>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    windows: Query<&Window>,
    changed: Query<(), (Looks, Without<Calm>)>,
    mut rest: ResMut<Rest>,
    mut settings: ResMut<WinitSettings>,
    mut revision: Local<u64>,
) {
    let news = std::mem::replace(&mut *revision, app.revision) != app.revision;
    // Holding a key or stick sends no events.
    let held = keys.get_pressed().next().is_some()
        || pads.iter().any(|pad| {
            pad.get_pressed().next().is_some() || pad.left_stick().length() > 0.3 || pad.right_stick().length() > 0.3
        });
    if news || held || app.launching || !boot.ready() || !changed.is_empty() {
        rest.keep_active();
    }
    rest.quiet = rest.stirred.elapsed().as_secs_f32() > LINGER;
    // The controller belongs to the game while one is in front.
    let focused = windows.iter().any(|window| window.focused);
    rest.pads.asleep.store(rest.quiet && focused, SeqCst);
    // An event may have arrived since the start of the frame, when it could not wake the app yet.
    if rest.quiet && rest.pads.events.load(SeqCst) != rest.seen {
        rest.quiet = false;
    }
    let comfort = &app.config.comfort;
    let most = match comfort.frames {
        0 if comfort.light => 60,
        frames if comfort.light => frames.min(60),
        frames => frames,
    };
    let ready = rest.untouched() < SOON && !(1..=120).contains(&most) && !rest.pads.unplugged.load(SeqCst);
    let pace = match rest.quiet {
        false if most > 0 => UpdateMode::reactive_low_power(Duration::from_secs_f64(1.0 / most as f64)),
        false => UpdateMode::Continuous,
        true if ready => UpdateMode::reactive_low_power(READY),
        true => UpdateMode::reactive_low_power(if still.0 { STILL } else { DRIFTING }),
    };
    if settings.focused_mode != pace {
        settings.focused_mode = pace;
    }
}
