//! Hides onlauncher while a game runs, and shows it again afterwards.
//!
//! On Linux the window is closed instead of minimised: Wayland has no way to undo minimising, and some desktops, such
//! as Hyprland, ignore it. The app itself keeps running without a window.
use crate::{
    art::Art,
    single::InstanceLock,
    state::{App, Stop},
    worker::Worker,
};
use bevy::{
    prelude::*,
    window::{CursorOptions, ExitSystems, MonitorSelection, OnMonitor, PrimaryWindow, WindowMode, exit_on_all_closed},
    winit::{EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent},
};
use onlauncher_core::{
    history::{self, Recorder},
    overlay,
    play::{Session, Stage, Start, TOO_SHORT, Wait, spoken},
};
use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

const CLOSES_WINDOW: bool = cfg!(target_os = "linux");
/// Seconds a game must have the focus before it counts as visible.
const SETTLED: f32 = 1.0;
/// Some games never take the focus from a full-screen window, so onlauncher leaves anyway after this long.
const PATIENCE: f32 = 8.0;
/// Longest wait for the pictures when coming back.
const PICTURES: f32 = 0.8;
/// Length of the animation when coming back.
const RETURN: f32 = 1.2;
/// Length of the animation before going back to a game that already runs.
const RETURN_TO_RUNNING: f32 = 0.8;
/// Length of the fade to dark before the window closes.
pub const HANDOVER: f32 = 0.34;
/// When coming back, the dark lifts this long before everything else moves in.
const LANDING: f32 = 0.15;
/// A start that takes longer than this shows how to stop it.
const SOON: f32 = 3.0;
/// After this long a message says that the game is not there yet.
const SLOW: f32 = 20.0;
/// After this long the desktop is offered. onlauncher never goes there by itself.
const LONG: f32 = 60.0;
/// After this long the message in the library stops.
const QUIET: f32 = 600.0;
/// Minimising takes a moment, and the window may keep the focus for that long.
const MINIMISING: f32 = 1.0;
/// Ignores presses that were meant for the game that just closed.
const IGNORE_INPUT: f32 = 0.5;

/// The phases between pressing Play and coming back. The animations of leaving and returning follow them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Home,
    /// From pressing Play until the game is there. Goes back to `Home` when the start fails.
    Starting,
    /// The game is there. The window fades to dark, then closes.
    Leaving,
    /// The game has the screen, and nothing is drawn here.
    Gone,
    /// Visible again for a moment. Input works, so nothing should wait for this to end.
    Returning,
}

#[derive(Resource, Default)]
pub struct Trip {
    pub phase: Phase,
    /// Seconds spent in this phase.
    pub age: f32,
    /// The screensaver is on.
    pub resting: bool,
}

impl Trip {
    /// True while input should be ignored.
    pub fn ignores_input(&self) -> bool {
        matches!(self.phase, Phase::Leaving | Phase::Gone) || self.phase == Phase::Returning && self.age < IGNORE_INPUT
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

/// The settings of the window, to open the same one again.
type Saved = (Window, CursorOptions);

enum Place {
    Here,
    /// Fading to dark.
    Leaving,
    Away(Option<Saved>),
    /// Loading the pictures that will be on screen.
    Returning(Option<Saved>),
}

struct Game {
    id: String,
    title: String,
    stage: Stage,
    /// When it was first seen running.
    since: f32,
    /// When Play was pressed.
    begun: f32,
    /// The last message: the stage, whether the game can be stopped, and the minutes so far.
    said: Option<(Stage, bool, Option<u64>)>,
    /// The user stopped it before it was there.
    stopped: bool,
    /// Its window was seen opening, so there is no need to wait for the focus.
    opened: bool,
    /// The user came back while the game runs, so onlauncher stays.
    called: bool,
    /// When the user went back to the game, or pressed Play while it was already running.
    resumed: Option<f32>,
    /// What was left out when it started. Shown when the user is back.
    note: Option<String>,
    start: Start,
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
    /// The user asked for onlauncher from within its own window.
    called: bool,
    /// Whether the window is closed for a game, and not minimised.
    closes: bool,
    _lock: Option<InstanceLock>,
}

pub fn plugin(app: &mut bevy::app::App, mut lock: InstanceLock) {
    let (tx, calls) = mpsc::channel();
    let waker = (**app.world().resource::<EventLoopProxyWrapper>()).clone();
    lock.listen(move |game| {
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
        _lock: Some(lock),
    })
    .init_resource::<Trip>()
    .add_systems(Update, (follow, step, travel).chain().after(crate::receive).before(crate::views::Draw))
    .add_systems(Last, exit_on_all_closed.in_set(ExitSystems).run_if(is_here));
}

#[cfg(target_os = "linux")]
impl Aside {
    /// The game that is on the screen, or could be.
    pub fn running(&self, now: f32) -> Option<crate::over::Running> {
        let on_desktop = matches!(self.place, Place::Away(_));
        let is_on = |stage: Stage| stage == Stage::Running || on_desktop && !stage.is_final();
        let game = self.game.as_ref().filter(|game| is_on(game.stage))?;
        Some(crate::over::Running {
            title: game.title.clone(),
            played: now - game.since,
            stopper: game.stopper.clone(),
        })
    }

    /// Shows onlauncher while the game goes on.
    pub fn call(&mut self) {
        self.called = true;
    }
}

/// For systems that only matter while something is visible.
pub fn is_here(aside: Res<Aside>) -> bool {
    matches!(aside.place, Place::Here | Place::Leaving)
}

/// Watches the game on its own thread, which reports only changes.
fn follow(mut aside: ResMut<Aside>, time: Res<Time<Real>>, waker: Res<EventLoopProxyWrapper>, mut app: ResMut<App>) {
    let Some((game, session)) = app.started.take() else { return };
    let (tx, news) = mpsc::channel();
    let note = session.note().map(String::from);
    if let Some(note) = aside.game.take().and_then(|game| game.note) {
        app.say_later(note);
    }
    let resumed = session.was_running().then(|| time.elapsed_secs());
    let start = session.start();
    #[cfg(target_os = "linux")]
    let stopper = session.stopper();
    let (waker, played) = (waker.clone(), game.clone());
    std::thread::spawn(move || {
        let recorder = history::record(&played);
        watch(session, recorder, |stage| {
            // The receiver is gone once another game was started.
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
        begun: time.elapsed_secs(),
        said: None,
        stopped: false,
        opened: false,
        called: false,
        resumed,
        note,
        start,
        #[cfg(target_os = "linux")]
        stopper,
        news: Mutex::new(news),
    });
}

/// Goes on until the game ends, even without a receiver, so that the history is complete.
fn watch(mut session: Box<Session>, mut recorder: Option<Recorder>, say: impl Fn(Stage)) {
    let mut before = None;
    loop {
        let stage = session.look();
        // The history is read again as soon as the end is reported, so it has to be written before.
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

    // Another game is starting, so the one before no longer matters.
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
            if matches!(stage, Stage::Opening | Stage::Running) {
                game.since = now;
            }
            if stage == Stage::Running {
                game.opened = game.stage == Stage::Opening || game.start.has_window();
                // A user who came back to wait for it wants to see it now.
                game.called &= !game.opened;
            }
            // A program without a window that ran for a while and ended normally.
            let mut is_fine = stage == Stage::Missing && game.stage == Stage::Opening && now - game.since > QUIET;
            // The user closed it and needs no message.
            is_fine |= matches!(stage, Stage::Ended(ran) if ran < TOO_SHORT && game.start.went_well());
            game.stage = stage;
            if stage.is_final() {
                // Long enough not to cause a message.
                let said = if is_fine || game.stopped { Stage::Ended(TOO_SHORT) } else { stage };
                tell(&game.title, said, None, &mut game.note, &mut app);
                if game.stopped {
                    app.say(format!("Stopped {}", crate::words::name(&game.title)));
                }
            }
            app.store = game.start.can_show_store() && !matches!(stage, Stage::Running) && !stage.is_final();
            if stage.is_final() {
                over = true;
                app.playing = None;
                app.waits = None;
                app.close_start_screen();
                if stage != Stage::Unknown {
                    let _ = overlay::forget();
                }
                if matches!(stage, Stage::Ended(_)) {
                    // The playtime and the order have changed.
                    app.rescan(&worker);
                }
            }
        }
    }

    if let Some(game) = aside.game.as_mut().filter(|game| !game.stage.is_final()) {
        show_progress(game, now, aside.closes, &mut app);
    }

    if std::mem::take(&mut app.shows_store)
        && let Some(game) = &aside.game
    {
        game.start.show_store();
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
            let wants_desktop = std::mem::take(&mut app.shows_desktop);
            if wants_desktop && aside.game.as_ref().is_some_and(|game| !game.stage.is_final()) {
                aside.place = Place::Leaving;
                aside.moved = now;
                return;
            }
            let Some(game) = aside.game.as_mut().filter(|game| game.stage == Stage::Running) else { return };
            let ran = now - game.since;
            if std::mem::take(&mut app.resume) && game.called {
                game.called = false;
                game.resumed = Some(now);
            }
            let on_screen = match game.resumed {
                Some(asked) => now - asked > RETURN_TO_RUNNING,
                None => game.opened || ran > SETTLED && !window.focused || ran > PATIENCE,
            };
            if !game.called && on_screen {
                aside.place = Place::Leaving;
                aside.moved = now;
            }
        }
        Place::Leaving if over || called || aside.game.is_none() => {
            if let Some(game) = aside.game.as_mut().filter(|_| !over) {
                game.called = true;
                app.close_start_screen();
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
            // After this window has closed.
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
                    app.close_start_screen();
                    match game.stage {
                        Stage::Running => app.say(format!("{} is still running", crate::words::name(&game.title))),
                        _ => game.said = None,
                    }
                }
                art.bring_back(&worker);
                aside.place = Place::Returning(saved.take());
                aside.moved = now;
                settings.unfocused_mode = UpdateMode::reactive_low_power(Duration::from_millis(16));
            } else if elapsed > 1.0 {
                // The pictures are freed by now. Every important event wakes the app by itself.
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

    // A game that loads often has the focus before it shows anything, so onlauncher is still visible.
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

/// While the game is not there yet, shows how long it takes and what the user can do.
fn show_progress(game: &mut Game, now: f32, closes: bool, app: &mut App) {
    let waited = now - game.begun;
    let is_opening = game.stage == Stage::Opening;
    #[cfg(target_os = "linux")]
    {
        if std::mem::take(&mut app.stops) && is_opening {
            let done = if game.stopper.may_force() { game.stopper.force() } else { game.stopper.ask() };
            match done {
                Ok(_) => (game.stopped, game.said) = (true, None),
                Err(reason) => app.fail(reason),
            }
        }
        app.stop = match game.stopped {
            _ if !is_opening => None,
            true => game.stopper.may_force().then_some(Stop::Force),
            false => app.stop.or(Some(Stop::Ask)),
        };
    }
    // Steam shows a window of its own while it is busy.
    let is_alone = is_opening || !app.store && game.stage != Stage::Running;
    app.desktop = is_alone && closes && waited > LONG;
    // In the library the message stops after a while.
    let minutes = (game.stage != Stage::Running && waited >= SLOW && (app.launching || waited < QUIET))
        .then_some(waited as u64 / 60);
    // For stopping it at once, the user has to see that a second press is needed.
    let is_soon = is_opening && (waited >= SOON || app.stop == Some(Stop::Sure));
    let news = Some((game.stage, is_soon, minutes));
    if game.said == news {
        return;
    }
    game.said = news;
    if game.stopped && is_opening {
        app.show_wait(Some(format!("Stopping {}", crate::words::name(&game.title))));
    } else if is_soon && minutes.is_none() {
        app.show_wait(Some(format!("Starting {}", crate::words::name(&game.title))));
    } else {
        tell(&game.title, game.stage, minutes, &mut game.note, app);
    }
}

/// Shows the state of the start while onlauncher is still on screen. `minutes` is set once it takes long.
fn tell(title: &str, stage: Stage, minutes: Option<u64>, note: &mut Option<String>, app: &mut App) {
    let title = crate::words::name(title);
    match stage {
        Stage::Starting | Stage::Opening | Stage::Waiting(Wait::Unknown) => {
            app.show_wait(minutes.map(|minutes| match minutes {
                0 => format!("Still starting {title}"),
                _ => {
                    let time = spoken(Duration::from_secs(minutes * 60));
                    format!("Still starting {title}, {time} so far. This can take a while the first time.")
                }
            }))
        }
        Stage::Running => app.show_wait(None),
        Stage::Slow => {
            app.show_wait(Some(format!("Still waiting for {title}. Its store may be updating it or asking something")))
        }
        Stage::Waiting(Wait::Steam) => app.show_wait(Some("Starting Steam".into())),
        Stage::Waiting(Wait::Update) => app.show_wait(Some(format!("Steam is updating {title}"))),
        Stage::Waiting(Wait::Shaders(None)) => {
            app.show_wait(Some("Getting the graphics ready. This can take a while the first time.".into()));
        }
        Stage::Waiting(Wait::Shaders(Some(part))) => {
            app.show_wait(Some(format!(
                "Getting the graphics ready, {part}% done. This can take a while the first time."
            )));
        }
        Stage::Waiting(Wait::Question) => {
            app.show_wait(Some(format!("Steam wants to know something before {title} can start")))
        }
        Stage::Ended(ran) if ran < TOO_SHORT => app.fail(format!("{title} closed right after it started")),
        Stage::Ended(ran) if ran.as_secs() < 60 => app.quiet(),
        Stage::Ended(ran) => app.say(format!("You played {title} for {}", spoken(ran))),
        Stage::Missing => app.fail(format!("{title} did not start")),
        Stage::Unknown => app.say(format!("Started {title}. onlauncher can't tell when it closes, so it stays open")),
    }
    // Before that the game covers the screen.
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
            tell("Cake", stage, None, &mut note, &mut state);
            assert!(note.is_some());
        }
        tell("Cake", Stage::Ended(Duration::from_secs(600)), None, &mut note, &mut state);
        assert!(note.is_none() && state.toast.as_ref().is_some_and(|(words, _)| words.contains("You played")));

        let mut app = bevy::app::App::new();
        app.insert_resource(state)
            .init_resource::<Time>()
            .init_resource::<Trip>()
            .init_resource::<Worker>()
            .init_resource::<crate::friends::Friends>();
        app.add_systems(Update, crate::state::prices::update);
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
            begun: 0.0,
            said: None,
            stopped: false,
            opened: false,
            called: false,
            resumed: Some(-RETURN_TO_RUNNING),
            note: None,
            start: default(),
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
            _lock: None,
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
