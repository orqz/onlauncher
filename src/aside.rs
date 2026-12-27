//! Steps aside while a game runs, and comes back when it closes.
//!
//! On Linux the window is closed instead of minimised: Wayland has no way to undo minimising, and
//! some desktops, Hyprland among them, ignore it. The app itself keeps running without a window.
use crate::{art::Art, single::Bell, state::App, worker::Worker};
use bevy::{
    prelude::*,
    window::{CursorOptions, ExitSystems, MonitorSelection, OnMonitor, PrimaryWindow, WindowMode, exit_on_all_closed},
    winit::{EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent},
};
use onlauncher_core::{
    history::{self, Recorder},
    overlay,
    play::{Session, Stage, TOO_SHORT, spoken},
};
use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

const CLOSES_WINDOW: bool = cfg!(target_os = "linux");
/// A game that took the focus is on screen, after at least this long.
const SETTLED: f32 = 1.0;
/// Some games never take the focus from a full-screen window, so make room for them anyway.
const PATIENCE: f32 = 8.0;
/// Longest wait for the pictures when coming back.
const PICTURES: f32 = 0.8;
/// How long the interface has to come back in style.
const RETURN: f32 = 1.2;
/// Going back to a game that already runs leaves this much time to say goodbye.
const FAREWELL: f32 = 0.8;
/// How long the interface has to turn dark before its window closes.
pub const HANDOVER: f32 = 0.34;
/// When coming back, the dark lifts this long before everything returns to its place.
const LANDING: f32 = 0.15;
/// Minimising takes a moment, and the window may still have the focus for that long.
const MINIMISING: f32 = 1.0;
/// Presses meant for the game that just closed.
const DEAF: f32 = 0.5;

/// Where onlauncher is between pressing Play and coming back. Everything that animates leaving
/// and returning follows this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Home,
    /// From pressing Play until the game is there. Goes back to `Home` when it fails.
    Starting,
    /// The game is there. The window fades to dark, then closes.
    Leaving,
    /// The game has the screen, and nothing here is drawn.
    Gone,
    /// Visible again since a moment. Input works, so nothing should wait for this to end.
    Returning,
}

#[derive(Resource, Default)]
pub struct Trip {
    pub phase: Phase,
    /// Seconds spent in this phase.
    pub age: f32,
    /// The screen saver is on, so everything floats off.
    pub resting: bool,
}

impl Trip {
    /// True while input should be ignored.
    pub fn is_deaf(&self) -> bool {
        matches!(self.phase, Phase::Leaving | Phase::Gone) || self.phase == Phase::Returning && self.age < DEAF
    }

    /// True while the interface makes way for the game.
    pub fn is_away(&self) -> bool {
        match self.phase {
            Phase::Home => false,
            Phase::Starting | Phase::Leaving | Phase::Gone => true,
            Phase::Returning => self.age < LANDING,
        }
    }
}

/// What the window looked like, to make the same one again.
type Saved = (Window, CursorOptions);

enum Place {
    Here,
    /// Turning dark.
    Leaving,
    Away(Option<Saved>),
    /// Loading what will be on screen.
    Returning(Option<Saved>),
}

struct Game {
    id: String,
    title: String,
    stage: Stage,
    /// When it was first seen running.
    since: f32,
    /// Called back by the user while the game runs, so stay.
    called: bool,
    /// When the user asked to go back to it, or pressed Play while it was already running.
    resumed: Option<f32>,
    /// What was left out when it started, until the user is back to read it.
    note: Option<String>,
    #[cfg(target_os = "linux")]
    stopper: onlauncher_core::play::Stopper,
    news: Mutex<mpsc::Receiver<Stage>>,
}

#[derive(Resource)]
pub struct Aside {
    place: Place,
    /// When `place` last changed.
    moved: f32,
    game: Option<Game>,
    calls: Mutex<mpsc::Receiver<Option<String>>>,
    /// The same from within onlauncher.
    called: bool,
    /// Whether the window is closed for a game, and not minimised.
    closes: bool,
    _bell: Option<Bell>,
}

pub fn plugin(app: &mut bevy::app::App, mut bell: Bell) {
    let (tx, calls) = mpsc::channel();
    let waker = (**app.world().resource::<EventLoopProxyWrapper>()).clone();
    bell.listen(move |game| {
        let _ = tx.send(game);
        let _ = waker.send_event(WinitUserEvent::WakeUp);
    });
    app.insert_resource(Aside {
        place: Place::Here,
        moved: 0.0,
        game: None,
        calls: Mutex::new(calls),
        called: false,
        closes: CLOSES_WINDOW,
        _bell: Some(bell),
    })
    .init_resource::<Trip>()
    .add_systems(Update, (follow, step, travel).chain().after(crate::receive).before(crate::views::Draw))
    .add_systems(Last, exit_on_all_closed.in_set(ExitSystems).run_if(is_here));
}

#[cfg(target_os = "linux")]
impl Aside {
    /// The game that is on the screen, or could be.
    pub fn running(&self, now: f32) -> Option<crate::over::Running> {
        let game = self.game.as_ref().filter(|game| game.stage == Stage::Running)?;
        Some(crate::over::Running {
            title: game.title.clone(),
            played: now - game.since,
            stopper: game.stopper.clone(),
        })
    }

    /// Comes back although the game goes on.
    pub fn call(&mut self) {
        self.called = true;
    }
}

/// For everything that only matters when it can be seen.
pub fn is_here(aside: Res<Aside>) -> bool {
    matches!(aside.place, Place::Here | Place::Leaving)
}

/// Looks at the game from a thread of its own, which reports only what changed.
fn follow(mut aside: ResMut<Aside>, time: Res<Time<Real>>, waker: Res<EventLoopProxyWrapper>, mut app: ResMut<App>) {
    let Some((game, session)) = app.started.take() else { return };
    let (tx, news) = mpsc::channel();
    let note = session.note().map(String::from);
    if let Some(note) = aside.game.take().and_then(|game| game.note) {
        app.say_later(note);
    }
    let resumed = session.was_running().then(|| time.elapsed_secs());
    #[cfg(target_os = "linux")]
    let stopper = session.stopper();
    let (waker, played) = (waker.clone(), game.clone());
    std::thread::spawn(move || {
        let recorder = history::record(&played);
        watch(session, recorder, |stage| {
            // Nobody listens any more once another game was started.
            if tx.send(stage).is_ok() {
                let _ = waker.send_event(WinitUserEvent::WakeUp);
            }
        });
    });
    aside.game = Some(Game {
        id: game.id,
        title: game.title,
        stage: Stage::Starting,
        since: time.elapsed_secs(),
        called: false,
        resumed,
        note,
        #[cfg(target_os = "linux")]
        stopper,
        news: Mutex::new(news),
    });
}

/// Goes on until the game ends, also when nobody listens, so that all of it is in the history.
fn watch(mut session: Box<Session>, mut recorder: Option<Recorder>, say: impl Fn(Stage)) {
    let mut before = None;
    loop {
        let stage = session.look();
        // The history is read again as soon as the end is known, so it has to be written by then.
        if let Some(recorder) = &mut recorder {
            recorder.see(stage);
        }
        if before != Some(stage) {
            say(stage);
        }
        if stage.is_final() {
            return;
        }
        before = Some(stage);
        std::thread::sleep(session.pace());
    }
}

fn step(
    time: Res<Time<Real>>,
    worker: Res<Worker>,
    mut aside: ResMut<Aside>,
    mut app: ResMut<App>,
    mut art: ResMut<Art>,
    mut images: ResMut<Assets<Image>>,
    mut settings: ResMut<WinitSettings>,
    mut window: Query<(Entity, &mut Window, &CursorOptions, Option<&OnMonitor>), With<PrimaryWindow>>,
    mut usual: Local<Option<WinitSettings>>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    let usual = usual.get_or_insert_with(|| settings.clone());
    let aside = &mut *aside;
    let mut called = std::mem::take(&mut aside.called);
    for wanted in aside.calls.get_mut().map(|calls| calls.try_iter()).into_iter().flatten() {
        called = true;
        app.wanted = wanted.or(app.wanted.take());
    }

    // Another game is starting. What happens to the one before no longer matters.
    if app.playing.is_some()
        && aside.game.as_ref().is_some_and(|game| app.playing.as_ref() != Some(&game.id))
        && let Some(note) = aside.game.take().and_then(|game| game.note)
    {
        app.say_later(note);
    }
    let mut over = false;
    if let Some(game) = &mut aside.game {
        let news = game.news.get_mut().ok().and_then(|news| news.try_iter().last());
        if let Some(stage) = news.filter(|stage| *stage != game.stage) {
            if stage == Stage::Running {
                game.since = now;
            }
            game.stage = stage;
            tell(&game.title, stage, &mut game.note, &mut app);
            if stage.is_final() {
                over = true;
                app.playing = None;
                app.land();
                if stage != Stage::Unknown {
                    let _ = overlay::forget();
                }
                if matches!(stage, Stage::Ended(_)) {
                    // Playing changes the playtime and the order.
                    app.rescan(&worker);
                }
            }
        }
    }

    let elapsed = now - aside.moved;
    match &mut aside.place {
        Place::Here => {
            let Ok((entity, mut window, cursor, monitor)) = window.single_mut() else { return };
            if app.wanted.is_some() {
                app.start_wanted(&worker);
            }
            if called {
                window.focused = true;
                window.set_minimized(false);
                // Asking for the focus does nothing on Wayland, but a new window gets it.
                if aside.closes {
                    let saved = saved(&window, cursor, monitor);
                    commands.entity(entity).despawn();
                    aside.place = Place::Returning(Some(saved));
                    aside.moved = now;
                    settings.unfocused_mode = UpdateMode::reactive_low_power(Duration::from_millis(16));
                }
                return;
            }
            let Some(game) = aside.game.as_mut().filter(|game| game.stage == Stage::Running) else { return };
            let ran = now - game.since;
            if std::mem::take(&mut app.resume) && game.called {
                game.called = false;
                game.resumed = Some(now);
            }
            let on_screen = match game.resumed {
                Some(asked) => now - asked > FAREWELL,
                None => ran > SETTLED && !window.focused || ran > PATIENCE,
            };
            if !game.called && on_screen {
                aside.place = Place::Leaving;
                aside.moved = now;
            }
        }
        Place::Leaving if over || called || aside.game.is_none() => {
            if let Some(game) = aside.game.as_mut().filter(|_| !over) {
                game.called = true;
                app.land();
            }
            aside.place = Place::Here;
            aside.moved = now;
        }
        // By the clock, since a window behind the game may not be drawn any more.
        Place::Leaving if elapsed < HANDOVER => {}
        Place::Leaving => {
            let Ok((entity, mut window, cursor, monitor)) = window.single_mut() else { return };
            let saved = aside.closes.then(|| saved(&window, cursor, monitor));
            if aside.closes {
                commands.entity(entity).despawn();
            } else {
                window.set_minimized(true);
            }
            // Once this window is really gone.
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                onlauncher_core::typing::tidy(true);
            });
            art.put_away(&mut images);
            aside.place = Place::Away(saved);
            aside.moved = now;
            settings.unfocused_mode = UpdateMode::reactive_low_power(Duration::from_millis(100));
        }
        Place::Away(saved) => {
            // Brought back from the taskbar or with Alt+Tab.
            called |=
                !aside.closes && elapsed > MINIMISING && window.single().is_ok_and(|(_, window, ..)| window.focused);
            if over || called || aside.game.is_none() {
                if let Some(game) = aside.game.as_mut().filter(|_| !over) {
                    game.called = true;
                    app.land();
                    app.say(format!("{} is still running", crate::words::name(&game.title)));
                }
                art.bring_back(&worker);
                aside.place = Place::Returning(saved.take());
                aside.moved = now;
                settings.unfocused_mode = UpdateMode::reactive_low_power(Duration::from_millis(16));
            } else if elapsed > 1.0 {
                // The pictures are freed by now. Everything that matters wakes the app by itself.
                let resting = UpdateMode::reactive_low_power(Duration::from_secs(5));
                if settings.unfocused_mode != resting {
                    settings.unfocused_mode = resting;
                }
            }
        }
        Place::Returning(saved) => {
            if elapsed < 0.1 || !art.is_ready() && elapsed < PICTURES {
                return;
            }
            if let Some((window, cursor)) = saved.take() {
                commands.spawn((window, cursor, PrimaryWindow));
            } else if let Ok((_, mut window, ..)) = window.single_mut() {
                window.set_minimized(false);
                window.focused = true;
            }
            *settings = usual.clone();
            aside.place = Place::Here;
            aside.moved = now;
        }
    }

    // A game that loads often has the focus before it shows anything, and this is what is seen meanwhile.
    let pace = match aside.place {
        Place::Leaving => UpdateMode::Continuous,
        Place::Here if app.launching => UpdateMode::reactive_low_power(Duration::from_millis(16)),
        Place::Here => usual.unfocused_mode,
        Place::Away(_) | Place::Returning(_) => return,
    };
    if settings.unfocused_mode != pace {
        settings.unfocused_mode = pace;
    }
}

fn travel(time: Res<Time<Real>>, aside: Res<Aside>, app: Res<App>, mut trip: ResMut<Trip>) {
    let phase = match (&aside.place, trip.phase) {
        (Place::Away(_) | Place::Returning(_), _) => Phase::Gone,
        (Place::Leaving, _) => Phase::Leaving,
        (Place::Here, Phase::Gone) => Phase::Returning,
        (Place::Here, Phase::Returning) if trip.age < RETURN => Phase::Returning,
        _ if app.launching => Phase::Starting,
        _ => Phase::Home,
    };
    if phase == trip.phase {
        // A slow first frame shouldn't skip the start of an animation.
        let first = trip.age == 0.0;
        trip.age += if first { time.delta_secs().min(0.05) } else { time.delta_secs() };
    } else {
        debug!("{:?} after {:.1} s", phase, trip.age);
        *trip = Trip { phase, age: 0.0, resting: false };
    }
}

fn saved(window: &Window, cursor: &CursorOptions, monitor: Option<&OnMonitor>) -> Saved {
    let mut window = window.clone();
    window.focused = true;
    window.set_cursor_position(None);
    if let (WindowMode::BorderlessFullscreen(place), Some(monitor)) = (&mut window.mode, monitor) {
        *place = MonitorSelection::Entity(monitor.0);
    }
    (window, cursor.clone())
}

/// Says how it goes, for as long as onlauncher is still on screen.
fn tell(title: &str, stage: Stage, note: &mut Option<String>, app: &mut App) {
    let title = crate::words::name(title);
    match stage {
        // Also after a question was answered.
        Stage::Starting => app.quiet(),
        Stage::Running => app.quiet(),
        Stage::Slow => app.hold(format!("Still waiting for {title}. Its store may be updating it or asking something")),
        Stage::Asking => app.hold(format!("Steam wants to know something before {title} can start")),
        Stage::Ended(ran) if ran < TOO_SHORT => app.fail(format!("{title} closed right after it started")),
        Stage::Ended(ran) if ran.as_secs() < 60 => app.quiet(),
        Stage::Ended(ran) => app.say(format!("You played {title} for {}", spoken(ran))),
        Stage::Missing => app.fail(format!("{title} did not start")),
        Stage::Unknown => app.say(format!("Started {title}. onlauncher can't tell when it closes, so it stays open")),
    }
    // Before that there is a game to look at.
    if let Some(note) = note.take_if(|_| stage.is_final()) {
        app.say_later(note);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_left_out_is_said_when_the_user_is_back() {
        let mut state = App { config: default(), ..default() };
        let mut note = Some("The saves were not backed up.".to_owned());
        for stage in [Stage::Starting, Stage::Slow, Stage::Running] {
            tell("Cake", stage, &mut note, &mut state);
            assert!(note.is_some());
        }
        tell("Cake", Stage::Ended(Duration::from_secs(600)), &mut note, &mut state);
        assert!(note.is_none() && state.toast.as_ref().is_some_and(|(words, _)| words.contains("You played")));

        let mut app = bevy::app::App::new();
        app.insert_resource(state)
            .init_resource::<Time>()
            .init_resource::<Trip>()
            .init_resource::<Worker>()
            .init_resource::<crate::friends::Friends>();
        app.add_systems(Update, crate::state::prices::tend);
        app.world_mut().spawn(Window { focused: true, ..default() });
        app.update();
        let said = |app: &bevy::app::App| app.world().resource::<App>().toast.clone().map(|(words, _)| words);
        assert!(said(&app).is_some_and(|words| words.contains("You played")));
        app.world_mut().resource_mut::<App>().toast = None;
        app.update();
        assert_eq!(said(&app).as_deref(), Some("The saves were not backed up."));
    }

    /// Tests start nothing.
    #[cfg(target_os = "linux")]
    fn pretend() -> Session {
        let launch = onlauncher_core::LaunchTarget::Uri("steam://rungameid/7".into());
        let game = onlauncher_core::Game { launch, ..crate::state::tests::game("cake", 0, 0) };
        onlauncher_core::library::launch(&game, &default(), true).unwrap_or_else(|_| panic!("it only pretends"))
    }

    #[test]
    fn a_minimised_window_that_gets_the_focus_is_called_back() {
        let mut app = bevy::app::App::new();
        let (tell, news) = mpsc::channel();
        let game = Game {
            id: "cake".into(),
            title: "Cake".into(),
            stage: Stage::Running,
            since: 0.0,
            called: false,
            resumed: Some(-FAREWELL),
            note: None,
            #[cfg(target_os = "linux")]
            stopper: pretend().stopper(),
            news: Mutex::new(news),
        };
        let calls = Mutex::new(mpsc::channel().1);
        app.insert_resource(Aside {
            place: Place::Here,
            moved: 0.0,
            game: Some(game),
            calls,
            called: false,
            closes: false,
            _bell: None,
        })
        .insert_resource(App { playing: Some("cake".into()), loading: false, ..default() })
        .insert_resource(Time::<Real>::new(std::time::Instant::now()))
        .insert_resource(WinitSettings::game())
        .init_resource::<Assets<Image>>()
        .init_resource::<Worker>()
        .init_resource::<Art>()
        .init_resource::<Trip>()
        .add_systems(Update, (step, travel).chain());
        let window = app.world_mut().spawn((Window { focused: true, ..default() }, PrimaryWindow)).id();
        let run = |app: &mut bevy::app::App, seconds: f32| {
            for _ in 0..(seconds * 20.0) as u32 {
                app.world_mut().resource_mut::<Time<Real>>().update_with_duration(Duration::from_millis(50));
                app.update();
            }
            app.world().resource::<Trip>().phase
        };
        // The focus takes a moment to go.
        assert_eq!(run(&mut app, 0.8), Phase::Gone);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        assert_eq!(run(&mut app, 5.0), Phase::Gone);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        run(&mut app, 1.5);
        assert_eq!(run(&mut app, 10.0), Phase::Home, "and it stays, although the game goes on");
        assert!(app.world().get_entity(window).is_ok());
        drop(tell);
    }
}
