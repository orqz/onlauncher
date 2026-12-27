//! The menu over a running game. A press of the PS or Xbox button opens it, and the game goes on behind it.
//!
//! onlauncher has no window of its own at that time. The menu is on a surface that exists only while it is open, so a
//! closed menu costs nothing.
mod menu;
mod pads;
mod surface;

use crate::{
    art::Art,
    aside::{Aside, Phase, Trip},
    quick,
    rest::Rest,
    state::App,
    worker::Worker,
};
use bevy::{
    camera::RenderTarget,
    prelude::*,
    window::{CompositeAlphaMode, CursorOptions, PresentMode, WindowRef, WindowResolution, WindowWrapper},
    winit::{EventLoopProxy, EventLoopProxyWrapper, WinitUserEvent},
};
use menu::{Facts, Menu, Page, Spot};
use onlauncher_core::{
    capture::{self, Recording, Take},
    pad::{Buttons, Place},
    play::Stopper,
};
use pads::{Button, News, Pads};
use std::{
    sync::{Mutex, mpsc},
    time::Instant,
};
use surface::{Dot, Sheet, Shell};

/// The renderer may use a surface this much longer than its window exists.
const LATE: f32 = 0.5;
/// How long a message stays.
const NOTE: f32 = 2.6;
/// How long a row is held to end a game by force.
const HOLD: f32 = 1.2;
/// From holding a direction until it repeats, and from one repeat to the next.
const REPEAT: [f32; 2] = [0.4, 0.12];

pub fn plugin(app: &mut bevy::app::App) {
    let (tell, said) = mpsc::channel();
    let waker = (**app.world().resource::<EventLoopProxyWrapper>()).clone();
    app.insert_resource(Over::new(Voice { tell, waker }, said))
        .add_systems(Update, (tend, menu::draw).chain().after(crate::views::Draw).before(crate::parts::Animate));
}

/// What a job of its own found out.
enum Said {
    Obs(Option<&'static str>),
    /// The game was asked to close, or ended by force.
    Closing(Result<usize, String>),
    Picture(Result<std::path::PathBuf, String>),
}

#[derive(Clone)]
struct Voice {
    tell: mpsc::Sender<Said>,
    waker: EventLoopProxy<WinitUserEvent>,
}

impl Voice {
    /// Does something slow without holding up the picture.
    fn run(&self, job: impl FnOnce() -> Said + Send + 'static) {
        let voice = self.clone();
        std::thread::spawn(move || {
            let _ = voice.tell.send(job());
            voice.wake();
        });
    }

    fn wake(&self) {
        let _ = self.waker.send_event(WinitUserEvent::WakeUp);
    }
}

/// The surface and what is drawn on it.
struct Open {
    sheet: WindowWrapper<Sheet>,
    window: Entity,
    camera: Entity,
    root: Entity,
    /// When the button was pressed, until the menu is known to be visible.
    pressed: Option<Instant>,
}

#[derive(Resource)]
pub struct Over {
    /// None before the first game, and on desktops without such surfaces.
    shell: Option<Mutex<Shell>>,
    pads: Option<Mutex<Pads>>,
    open: Option<Open>,
    /// Surfaces that are gone, and for how long they are still needed.
    old: Vec<(WindowWrapper<Sheet>, f32)>,
    menu: Option<Menu>,
    /// A message, and how long it stays.
    note: Option<(String, f32)>,
    recording: Option<(Mutex<Recording>, Option<Dot>)>,
    /// The game that a picture is wanted of, once the menu is out of the way.
    shooting: Option<String>,
    screen: Option<String>,
    pressed: Option<Instant>,
    obs: Option<&'static str>,
    direction: Option<(Button, f32)>,
    holding: Option<f32>,
    /// The game was asked to close.
    asked: bool,
    /// Pictures are loaded for the menu.
    loads: bool,
    said: Mutex<mpsc::Receiver<Said>>,
    voice: Voice,
}

impl Over {
    /// Nothing is drawn, and nothing has to be.
    fn is_idle(&self) -> bool {
        self.open.is_none() && self.old.is_empty() && self.shooting.is_none()
    }

    fn say(&mut self, words: impl Into<String>) {
        self.note = Some((words.into(), NOTE));
    }

    fn close_menu(&mut self) {
        self.menu = None;
        (self.direction, self.holding) = (None, None);
        if let Some(Ok(pads)) = self.pads.as_mut().map(Mutex::get_mut) {
            pads.take(false);
        }
    }
}

fn tend(
    time: Res<Time>,
    real: Res<Time<Real>>,
    trip: Res<Trip>,
    rest: Res<Rest>,
    mut aside: ResMut<Aside>,
    mut app: ResMut<App>,
    mut over: ResMut<Over>,
    worker: Res<Worker>,
    mut art: ResMut<Art>,
    mut images: ResMut<Assets<Image>>,
    mut scale: ResMut<UiScale>,
    mut commands: Commands,
) {
    let over = &mut *over;
    let dt = time.delta_secs().min(0.05);
    let game = aside.running(real.elapsed_secs());
    if game.is_none() {
        // Ends the file as well.
        if let Some((recording, _)) = &mut over.recording
            && let Ok(recording) = recording.get_mut()
        {
            recording.stop();
        }
    }
    let Some(game) = game.filter(|_| trip.phase == Phase::Gone) else {
        over.close_menu();
        (over.pads, over.note, over.shooting, over.asked) = (None, None, None, false);
        over.tear_down(&mut commands);
        over.look_after(dt, &mut app);
        lend(false, &mut app);
        over.loads = false;
        return;
    };
    if over.pads.is_none() {
        let voice = over.voice.clone();
        over.pads = Pads::watch(move || voice.wake()).map(Mutex::new);
        if over.shell.is_none() {
            over.shell = Shell::open().map(Mutex::new);
        }
    }

    let news = match over.pads.as_mut().map(Mutex::get_mut) {
        Some(Ok(pads)) => pads.news(),
        _ => vec![],
    };
    for news in news {
        match news {
            News::Guide(_) if over.menu.is_some() => over.close_menu(),
            News::Guide(_) if over.shell.is_none() => return aside.call(),
            News::Guide(at) => over.open_menu(at),
            News::Button(Button::Place(place), down, brand) => {
                let comfort = &app.config.comfort;
                let job = Buttons::new(brand, comfort.swap, &comfort.buttons).job(place);
                match (job, down) {
                    (Place::Bottom, true) => over.accept(&game, &mut app, &worker),
                    (Place::Bottom, false) => over.holding = None,
                    (Place::Right, true) => over.back(&mut app),
                    _ => {}
                }
            }
            News::Button(way, true, _) => over.go(way, &mut app),
            News::Button(way, false, _) => {
                over.direction = over.direction.filter(|(held, _)| *held != way);
            }
            News::Stick(across, along, false) => {
                let way = match (across.abs() > along.abs(), across < 0.0, along < 0.0) {
                    (true, true, _) => Button::Left,
                    (true, false, _) => Button::Right,
                    (false, _, true) => Button::Up,
                    (false, _, false) => Button::Down,
                };
                let held = over.direction.is_some_and(|(held, _)| held == way);
                let tilt = across.abs().max(along.abs());
                if tilt > 0.6 && !held {
                    over.go(way, &mut app);
                } else if tilt < 0.35 {
                    over.direction = None;
                }
            }
            News::Stick(..) => {}
        }
    }
    if let Some((way, left)) = over.direction {
        over.direction = Some((way, left - dt));
        if left < dt {
            over.go(way, &mut app);
            over.direction = Some((way, REPEAT[1]));
        }
    }
    if let Some(held) = &mut over.holding {
        *held += dt;
        if *held >= HOLD {
            let stopper = game.stopper.clone();
            over.voice.run(move || Said::Closing(stopper.force()));
            over.close_menu();
        }
    }

    let said: Vec<_> = over.said.get_mut().map(|said| said.try_iter().collect()).unwrap_or_default();
    for said in said {
        match said {
            Said::Obs(note) => over.obs = note,
            Said::Closing(Ok(_)) => {}
            Said::Closing(Err(problem)) | Said::Picture(Err(problem)) => over.say(problem),
            Said::Picture(Ok(_)) => over.say("Screenshot saved"),
        }
    }
    over.look_after(dt, &mut app);
    if let Some((_, left)) = &mut over.note {
        *left -= dt;
        if *left <= 0.0 {
            over.note = None;
        }
    }
    // The picture is of the game alone.
    if over.open.is_none()
        && over.old.is_empty()
        && let Some(title) = over.shooting.take()
    {
        let screen = over.screen.clone();
        over.voice.run(move || Said::Picture(capture::screenshot(&title, screen.as_deref())));
    }
    if (over.menu.is_some() || over.note.is_some()) && over.open.is_none() && over.shooting.is_none() {
        over.set_up(&mut scale, &mut commands);
    }
    if over.shell.as_mut().and_then(|shell| shell.get_mut().ok()).is_some_and(|shell| !shell.listen()) {
        over.shell = None;
    }
    over.measure();
    if over.shell.is_none() && over.open.is_some() {
        // The screen was turned off or unplugged.
        over.tear_down(&mut commands);
        over.close_menu();
    }

    let recording = over.recording.as_mut().and_then(|(recording, _)| Some(recording.get_mut().ok()?.length()));
    let battery = rest.pads().iter().find_map(|pad| pad.charge);
    let (asked, held) = (over.asked, over.holding.map_or(0.0, |held| held / HOLD));
    if let Some(menu) = &mut over.menu {
        let force = asked && game.stopper.may_force();
        menu.facts = Facts { title: game.title, played: game.played, recording, asked, force, held, battery };
    }
    lend(over.menu.is_some(), &mut app);
    // Everything was put away for the game. The menu has a few pictures as well.
    let loads = over.open.is_some();
    if std::mem::replace(&mut over.loads, loads) != loads {
        if loads {
            art.wake()
        } else {
            art.put_away(&mut images)
        };
    }
    if !over.is_idle() {
        over.voice.wake();
    }
}

/// The menu shows the music and the volume from the quick menu, which then keeps an eye on them.
fn lend(lent: bool, app: &mut App) {
    if app.quick.lent != lent {
        (app.quick.lent, app.quick.page) = (lent, quick::Page::Main);
    }
}

/// The game behind the menu.
pub struct Running {
    pub title: String,
    /// In seconds.
    pub played: f32,
    pub stopper: Stopper,
}

impl Over {
    fn new(voice: Voice, said: mpsc::Receiver<Said>) -> Self {
        Self {
            shell: None,
            pads: None,
            open: None,
            old: vec![],
            menu: None,
            note: None,
            recording: None,
            shooting: None,
            screen: None,
            pressed: None,
            obs: None,
            direction: None,
            holding: None,
            asked: false,
            loads: false,
            said: Mutex::new(said),
            voice,
        }
    }

    fn open_menu(&mut self, pressed: Instant) {
        self.menu = Some(Menu::default());
        self.note = None;
        if let Some(Ok(pads)) = self.pads.as_mut().map(Mutex::get_mut) {
            pads.take(true);
        }
        self.pressed = Some(pressed);
        self.voice.run(|| Said::Obs(capture::obs_note()));
    }

    fn go(&mut self, way: Button, app: &mut App) {
        let Some(menu) = &mut self.menu else { return };
        self.holding = None;
        let volume = menu.chosen(app) == Spot::Quick(quick::Spot::Volume);
        match way {
            Button::Up => menu.step(app, -1, 0),
            Button::Down => menu.step(app, 1, 0),
            Button::Left | Button::Right if volume => app.step_volume(way == Button::Right),
            Button::Left => menu.step(app, 0, -1),
            Button::Right => menu.step(app, 0, 1),
            Button::Place(_) => return,
        }
        self.direction = Some((way, REPEAT[0]));
    }

    fn back(&mut self, app: &mut App) {
        match &mut self.menu {
            Some(menu) if app.quick.page != quick::Page::Main => {
                app.turn_quick(quick::Page::Main, quick::Spot::SoundTo);
                menu.go(Spot::Quick(quick::Spot::SoundTo));
            }
            Some(menu) if menu.page != Page::Main => menu.turn(Page::Main),
            Some(_) => self.close_menu(),
            None => {}
        }
    }

    fn accept(&mut self, game: &Running, app: &mut App, worker: &Worker) {
        let Some(menu) = &mut self.menu else { return };
        match menu.chosen(app) {
            Spot::Resume => self.close_menu(),
            Spot::Record => self.record(game, app),
            Spot::Picture => {
                self.shooting = Some(game.title.clone());
                self.close_menu();
            }
            Spot::Microphone => {
                app.config.comfort.microphone = !app.config.comfort.microphone;
                app.save();
            }
            Spot::Close => menu.turn(Page::Close),
            Spot::Keep => menu.turn(Page::Main),
            Spot::End => {
                self.asked = true;
                let stopper = game.stopper.clone();
                self.voice.run(move || Said::Closing(stopper.ask()));
                // It may have a question of its own, such as whether to save.
                self.close_menu();
            }
            Spot::Wait => {}
            Spot::Force => self.holding = Some(0.0),
            Spot::Quick(spot) => {
                app.press_quick(spot, worker);
                // Leads to the choice of outputs, or back from it.
                match spot {
                    quick::Spot::SoundTo => {
                        let at = app.quick.facts.speakers.as_ref().map_or(0, |speakers| speakers.at);
                        menu.go(Spot::Quick(quick::Spot::Output(at)));
                    }
                    quick::Spot::Output(_) => menu.go(Spot::Quick(quick::Spot::SoundTo)),
                    _ => {}
                }
            }
        }
    }

    fn record(&mut self, game: &Running, app: &App) {
        if let Some((recording, _)) = &mut self.recording {
            if let Ok(recording) = recording.get_mut() {
                recording.stop();
            }
            return;
        }
        if let Some(note) = self.obs {
            self.say(note);
            return self.close_menu();
        }
        let take =
            Take { title: game.title.clone(), screen: self.screen.clone(), microphone: app.config.comfort.microphone };
        let voice = self.voice.clone();
        match Recording::start(&take, move || voice.wake()) {
            Ok(recording) => {
                let dot = self.shell.as_mut().and_then(|shell| shell.get_mut().ok()?.dot());
                self.recording = Some((Mutex::new(recording), dot));
            }
            Err(problem) => self.say(problem),
        }
        self.close_menu();
    }

    /// Puts an empty surface over the game.
    fn set_up(&mut self, scale: &mut UiScale, commands: &mut Commands) {
        let Some(Ok(shell)) = self.shell.as_mut().map(Mutex::get_mut) else { return };
        let sheet = shell.cover();
        let ready = shell.wait(&sheet).and_then(|size| Some((size, surface::handle(&sheet)?)));
        let Some((size, handle)) = ready else {
            // Better no menu than a controller that does nothing.
            shell.forget(&sheet);
            self.note = None;
            return self.close_menu();
        };
        scale.0 = crate::fit(size.width as f32, size.height as f32);
        let window = Window {
            title: "onlauncher menu".into(),
            resolution: WindowResolution::new(size.width, size.height),
            present_mode: PresentMode::Fifo,
            composite_alpha_mode: CompositeAlphaMode::PreMultiplied,
            focused: false,
            // Bevy waits for a visible window to ask for frames, and this one never would.
            visible: false,
            ..default()
        };
        let mut entity = commands.spawn_empty();
        entity.queue(move |mut entity: EntityWorldMut| {
            entity.insert((window, handle));
            // Bevy opens a window of its own for everything that has these.
            entity.remove::<CursorOptions>();
        });
        let window = entity.id();
        let camera = commands.spawn((
            Camera2d,
            Camera { clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
            RenderTarget::Window(WindowRef::Entity(window)),
            Msaa::Off,
        ));
        let camera = camera.id();
        let root = commands.spawn((menu::root(), UiTargetCamera(camera))).id();
        shell.time(&sheet);
        self.open = Some(Open { sheet, window, camera, root, pressed: self.pressed.take() });
    }

    fn tear_down(&mut self, commands: &mut Commands) {
        let Some(open) = self.open.take() else { return };
        for entity in [open.root, open.camera, open.window] {
            commands.entity(entity).despawn();
        }
        self.old.push((open.sheet, LATE));
    }

    /// For what goes on whether or not the menu is there.
    fn look_after(&mut self, dt: f32, app: &mut App) {
        let shell = self.shell.as_mut().and_then(|shell| shell.get_mut().ok());
        for (_, left) in &mut self.old {
            *left -= dt;
        }
        if let Some(shell) = shell {
            self.old.iter().filter(|(_, left)| *left <= 0.0).for_each(|(sheet, _)| shell.forget(sheet));
        }
        self.old.retain(|(_, left)| *left > 0.0);
        let news = self.recording.as_mut().and_then(|(recording, _)| recording.get_mut().ok()?.news());
        if let Some(news) = news {
            self.recording = None;
            let words = match news {
                capture::News::Saved(_) => "Recording saved".into(),
                capture::News::Failed(problem) => problem,
            };
            match self.pads.is_some() {
                true => self.say(words),
                false => app.say(words),
            }
        }
    }

    fn measure(&mut self) {
        let (Some(open), Some(Ok(shell))) = (&mut self.open, self.shell.as_mut().map(Mutex::get_mut)) else { return };
        if let Some(screen) = shell.screen(&open.sheet) {
            self.screen = Some(screen.to_owned());
        }
        if let (Some(pressed), Some(shown)) = (open.pressed, shell.shown(&open.sheet)) {
            open.pressed = None;
            debug!("The menu was visible {} ms after the button", shown.duration_since(pressed).as_millis());
        }
        if shell.is_closed(&open.sheet) {
            self.shell = None;
        }
    }
}
