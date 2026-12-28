//! The menu over a running game. A press of the PS or Xbox button opens it, while the game goes on behind it.
//!
//! onlauncher has no window at that time. The menu is on a surface that exists only while it is open, so a closed menu
//! costs nothing.
mod hand;
mod menu;
mod pads;
mod surface;
mod typing;

use crate::{
    art::Art,
    aside::{Aside, Phase, Trip},
    quick,
    rest::Rest,
    state::App,
    views::writing as keyboard,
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
    overlay,
    pad::{Buttons, Place},
    play::{Reminder, Stopper},
    typing::{self as desk, Visit},
};
use pads::{Button, News, Pads};
use std::{
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};
use surface::{Dot, Sheet, Shell};
use typing::Typing;

/// The renderer may use a surface this much longer than its window exists.
const LATE: f32 = 0.5;
/// Seconds a message stays.
const NOTE: f32 = 2.6;
/// The same for a reminder, which the user does not expect.
const REMINDER: f32 = 8.0;
/// Seconds to hold a row to end a game by force.
const HOLD: f32 = 1.2;
/// Seconds until a held direction repeats, and between two repeats.
const REPEAT: [f32; 2] = [0.4, 0.12];
/// How long the red dot is visible. The recorder takes the whole screen, so it would be in all of the video.
const DOT: Duration = Duration::from_secs(3);

pub fn plugin(app: &mut bevy::app::App) {
    let (tell, said) = mpsc::channel();
    let waker = (**app.world().resource::<EventLoopProxyWrapper>()).clone();
    app.insert_resource(Over::new(Voice { tell, round: 0, waker }, said))
        .add_systems(Update, (update, menu::draw).chain().after(crate::views::Draw).before(crate::parts::Animate));
}

/// Results of work in the background.
enum Said {
    Obs(Option<&'static str>),
    /// Whether Discord is open, and whether the overlay is visible, if the game has it.
    Around(bool, Option<bool>),
    /// The window to type in is ready.
    Visit(Result<Box<Visit>, String>),
    /// The result of asking the game to close, or of ending it.
    Closing(Result<usize, String>),
    Picture(Result<std::path::PathBuf, String>),
}

#[derive(Clone)]
struct Voice {
    tell: mpsc::Sender<(u64, Said)>,
    /// Goes up when a game is over, so that late results are not used for the next one.
    round: u64,
    waker: EventLoopProxy<WinitUserEvent>,
}

/// Drops results that belong to an earlier game. A window that made room for one is restored by `typing::tidy`.
fn results(said: &mpsc::Receiver<(u64, Said)>, round: u64) -> Vec<Said> {
    said.try_iter().filter(|(asked, _)| *asked == round).map(|(_, said)| said).collect()
}

impl Voice {
    /// Runs slow work on a thread.
    fn run(&self, job: impl FnOnce() -> Said + Send + 'static) {
        let voice = self.clone();
        std::thread::spawn(move || {
            let _ = voice.tell.send((voice.round, job()));
            voice.wake();
        });
    }

    fn wake(&self) {
        let _ = self.waker.send_event(WinitUserEvent::WakeUp);
    }
}

/// Whether the on-screen keyboard is drawn here.
pub fn is_typing(over: Res<Over>) -> bool {
    over.open.is_some()
}

/// The switch to Discord, which takes a moment. There is never more than one.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Asks {
    #[default]
    Nothing,
    Wanted,
    /// The menu was closed before it was ready.
    Unwanted,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Arrival {
    Type,
    /// It is no longer wanted.
    Back,
    /// The keyboard is open already. Going back would leave it typing into the game.
    Nothing,
}

impl Asks {
    /// Whether the switch should start now.
    fn ask(&mut self) -> bool {
        std::mem::replace(self, Asks::Wanted) == Asks::Nothing
    }

    fn forget(&mut self) {
        if *self == Asks::Wanted {
            *self = Asks::Unwanted;
        }
    }

    fn arrive(&mut self, menu: bool, typing: bool) -> Arrival {
        match (std::mem::take(self), menu, typing) {
            (_, _, true) => Arrival::Nothing,
            (Asks::Wanted, true, _) => Arrival::Type,
            _ => Arrival::Back,
        }
    }
}

/// The surface and its content.
struct Open {
    sheet: WindowWrapper<Sheet>,
    window: Entity,
    camera: Entity,
    root: Entity,
    /// When the button was pressed, until the menu is visible.
    pressed: Option<Instant>,
}

#[derive(Resource)]
pub struct Over {
    /// None before the first game, and on desktops without such surfaces.
    shell: Option<Mutex<Shell>>,
    pads: Option<Mutex<Pads>>,
    open: Option<Open>,
    /// Closed surfaces, and how long they are still needed.
    old: Vec<(WindowWrapper<Sheet>, f32)>,
    menu: Option<Menu>,
    typing: Option<Typing>,
    asks: Asks,
    /// The root of the on-screen keyboard.
    keyboard: Option<Entity>,
    /// The overlay was shown or hidden for this game only.
    changed: bool,
    /// A message, and how long it stays.
    note: Option<(String, f32)>,
    /// Shows the playtime, if the user wants that for this game.
    reminder: Option<Reminder>,
    recording: Option<(Mutex<Recording>, Option<Dot>)>,
    /// The game to take a screenshot of once the menu is closed.
    shooting: Option<String>,
    screen: Option<String>,
    /// The monitor that the game is on. None lets the desktop choose.
    place: Option<String>,
    pressed: Option<Instant>,
    obs: Option<&'static str>,
    around: (bool, Option<bool>),
    direction: Option<(Button, f32)>,
    holding: Option<f32>,
    /// The game was asked to close.
    asked: bool,
    /// Pictures are loaded for the menu.
    loads: bool,
    said: Mutex<mpsc::Receiver<(u64, Said)>>,
    voice: Voice,
}

impl Over {
    /// Nothing is drawn or needs to be.
    fn is_idle(&self) -> bool {
        self.open.is_none() && self.old.is_empty() && self.shooting.is_none()
    }

    fn say(&mut self, words: impl Into<String>) {
        self.note = Some((words.into(), NOTE));
    }

    fn close_menu(&mut self) {
        self.menu = None;
        self.asks.forget();
        (self.direction, self.holding) = (None, None);
        if let Some(Ok(pads)) = self.pads.as_mut().map(Mutex::get_mut) {
            pads.take(false);
        }
    }

    /// Neither the menu nor the keyboard is open.
    fn is_closed(&self) -> bool {
        self.menu.is_none() && self.typing.is_none()
    }

    fn press(&mut self, news: News, game: &Running, app: &mut App, worker: &Worker) {
        match news {
            News::Guide(_) if self.typing.is_some() => self.stop_typing(app),
            News::Guide(_) if self.menu.is_some() => self.close_menu(),
            News::Guide(at) => self.open_menu(at, game),
            News::Button(Button::Place(place), down, brand) => {
                let comfort = &app.config.comfort;
                let job = Buttons::new(brand, comfort.swap, &comfort.buttons).job(place);
                if app.brand != brand {
                    app.brand = brand;
                }
                if let Some(typing) = &mut self.typing {
                    match (job, down) {
                        (Place::Right, true) => self.stop_typing(app),
                        (job, true) => typing.press(job, app),
                        (job, false) => typing.let_go(job, app),
                    }
                    return;
                }
                match (job, down) {
                    (Place::Bottom, true) => self.accept(game, app, worker),
                    (Place::Bottom, false) => self.holding = None,
                    (Place::Right, true) => self.back(app),
                    _ => {}
                }
            }
            News::Button(way, true, _) => self.go(way, app),
            News::Button(way, false, _) => {
                self.direction = self.direction.filter(|(held, _)| *held != way);
            }
            News::Stick(across, along, right)
                if let Some(typing) = &mut self.typing
                    && (right || typing.scrolls(app)) =>
            {
                typing.lean(Vec2::new(across, along), right);
            }
            News::Stick(across, along, false) => {
                let way = match (across.abs() > along.abs(), across < 0.0, along < 0.0) {
                    (true, true, _) => Button::Left,
                    (true, false, _) => Button::Right,
                    (false, _, true) => Button::Up,
                    (false, _, false) => Button::Down,
                };
                let held = self.direction.is_some_and(|(held, _)| held == way);
                let tilt = across.abs().max(along.abs());
                if tilt > 0.6 && !held {
                    self.go(way, app);
                } else if tilt < 0.35 {
                    self.direction = None;
                }
            }
            News::Stick(..) => {}
        }
    }

    fn take_answer(&mut self, said: Said, app: &mut App) {
        match said {
            Said::Obs(note) => self.obs = note,
            Said::Around(discord, numbers) => self.around = (discord, numbers),
            Said::Visit(visit) => match (self.asks.arrive(self.menu.is_some(), self.typing.is_some()), visit) {
                (Arrival::Type, Ok(visit)) => self.type_into(*visit, app),
                (Arrival::Type, Err(problem)) => {
                    self.say(problem);
                    self.close_menu();
                }
                (Arrival::Back, Ok(visit)) => visit.back(),
                _ => {}
            },
            Said::Closing(Ok(_)) => {}
            Said::Closing(Err(problem)) | Said::Picture(Err(problem)) => self.say(problem),
            Said::Picture(Ok(_)) => self.say("Screenshot saved"),
        }
    }

    /// Goes back to the game, which gets the controller again.
    fn stop_typing(&mut self, app: &mut App) {
        let Some(typing) = self.typing.take() else { return };
        app.writing = None;
        app.touch();
        if let Some(visit) = typing.visit {
            std::thread::spawn(|| visit.back());
        }
        self.close_menu();
    }
}

fn update(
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
    board: Option<Single<Entity, With<keyboard::Over>>>,
    mut commands: Commands,
) {
    let over = &mut *over;
    over.keyboard = board.map(|board| *board);
    let dt = time.delta_secs().min(0.05);
    let game = aside.running(real.elapsed_secs());
    if game.is_none() {
        over.reminder = None;
        // This also ends the file.
        if let Some((recording, _)) = &mut over.recording
            && let Ok(recording) = recording.get_mut()
        {
            recording.stop();
        }
        if std::mem::take(&mut over.changed) {
            overlay::tidy();
        }
    }
    let Some(game) = game.filter(|_| trip.phase == Phase::Gone) else {
        over.stop_typing(&mut app);
        over.close_menu();
        over.asks = Asks::Nothing;
        over.voice.round += 1;
        (over.pads, over.note, over.shooting, over.asked) = (None, None, None, false);
        over.tear_down(&mut commands);
        over.look_after(dt, &mut app);
        share_quick(false, &mut app);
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

    let reminder = over.reminder.get_or_insert_with(|| {
        let after = app.playing.as_ref().and_then(|id| app.config.start(id).remind);
        Reminder::new(after, after.is_some())
    });
    // Other messages go first.
    if over.note.is_none()
        && over.shooting.is_none()
        && let Some(words) = reminder.due(Duration::from_secs_f32(game.played.max(0.0)))
    {
        over.note = Some((words, REMINDER));
    }

    let news = match over.pads.as_mut().map(Mutex::get_mut) {
        Some(Ok(pads)) => pads.news(),
        _ => vec![],
    };
    for news in news {
        if matches!(news, News::Guide(_)) && over.is_closed() && over.shell.is_none() {
            return aside.call();
        }
        over.press(news, &game, &mut app, &worker);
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

    let said: Vec<_> = over.said.get_mut().map(|said| results(said, over.voice.round)).unwrap_or_default();
    for said in said {
        over.take_answer(said, &mut app);
    }
    if let Some(typing) = &mut over.typing {
        typing.update(dt, &mut app);
    }
    over.look_after(dt, &mut app);
    if let Some((_, left)) = &mut over.note {
        *left -= dt;
        if *left <= 0.0 {
            over.note = None;
        }
    }
    // The picture shows only the game.
    if over.open.is_none()
        && over.old.is_empty()
        && let Some(title) = over.shooting.take()
    {
        let screen = over.screen.clone();
        over.voice.run(move || Said::Picture(capture::screenshot(&title, screen.as_deref())));
    }
    if (over.menu.is_some() || over.typing.is_some() || over.note.is_some())
        && over.open.is_none()
        && over.shooting.is_none()
    {
        over.set_up(&mut scale, &mut commands);
    }
    if over.shell.as_mut().and_then(|shell| shell.get_mut().ok()).is_some_and(|shell| !shell.listen()) {
        over.shell = None;
    }
    over.measure();
    if over.shell.is_none() && over.open.is_some() {
        // The screen was turned off or unplugged.
        over.tear_down(&mut commands);
        over.stop_typing(&mut app);
        over.close_menu();
    }

    let recording = over.recording.as_mut().and_then(|(recording, _)| Some(recording.get_mut().ok()?.length()));
    let battery = rest.pads().iter().find_map(|pad| pad.charge);
    let (discord, numbers) = over.around;
    let (asked, held) = (over.asked, over.holding.map_or(0.0, |held| held / HOLD));
    if let Some(menu) = &mut over.menu {
        let force = asked && game.stopper.may_force();
        menu.facts =
            Facts { title: game.title, played: game.played, recording, asked, force, held, battery, discord, numbers };
    }
    share_quick(over.menu.is_some(), &mut app);
    // All pictures were freed for the game, but the menu needs a few.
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

/// The menu shows the music and the volume from the quick menu, which then keeps them up to date.
fn share_quick(lent: bool, app: &mut App) {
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
    fn new(voice: Voice, said: mpsc::Receiver<(u64, Said)>) -> Self {
        Self {
            shell: None,
            pads: None,
            open: None,
            old: vec![],
            menu: None,
            typing: None,
            asks: Asks::default(),
            keyboard: None,
            changed: false,
            note: None,
            reminder: None,
            recording: None,
            shooting: None,
            screen: None,
            place: None,
            pressed: None,
            obs: None,
            around: (false, None),
            direction: None,
            holding: None,
            asked: false,
            loads: false,
            said: Mutex::new(said),
            voice,
        }
    }

    fn open_menu(&mut self, pressed: Instant, game: &Running) {
        self.menu = Some(Menu::default());
        self.note = None;
        if let Some(Ok(pads)) = self.pads.as_mut().map(Mutex::get_mut) {
            pads.take(true);
        }
        self.pressed = Some(pressed);
        self.place = game.stopper.screen();
        self.voice.run(|| Said::Obs(capture::obs_note()));
        let stopper = game.stopper.clone();
        self.voice.run(move || {
            let numbers = overlay::is_in(&stopper.programs()).then(overlay::is_shown);
            Said::Around(desk::has_discord(), numbers)
        });
    }

    /// Starts typing. onlauncher keeps the controller until that is over.
    fn type_into(&mut self, visit: Visit, app: &mut App) {
        let shell = self.shell.as_mut().and_then(|shell| shell.get_mut().ok());
        let Some((hand, mouse)) = shell.and_then(|shell| Some((shell.hand()?, shell.mouse()))) else {
            visit.back();
            self.say("This desktop does not allow typing with a controller.");
            return self.close_menu();
        };
        self.typing = Some(Typing::new(visit, hand, mouse));
        (self.menu, self.direction, self.holding) = (None, None, None);
        app.write_elsewhere();
    }

    fn go(&mut self, way: Button, app: &mut App) {
        if let Some(typing) = &mut self.typing {
            typing.go(way, app);
            self.direction = Some((way, REPEAT[0]));
            return;
        }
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
            Spot::Write if self.around.0 => {
                if !self.asks.ask() {
                    return;
                }
                let stopper = game.stopper.clone();
                self.voice.run(move || Said::Visit(Visit::discord(&stopper.programs()).map(Box::new)));
            }
            Spot::Write => self.type_into(Visit::stay(), app),
            Spot::Numbers => {
                let shown = !self.around.1.unwrap_or(false);
                match overlay::show(&app.config, shown) {
                    Ok(()) => (self.around.1, self.changed) = (Some(shown), true),
                    Err(_) => self.say("The numbers could not be changed."),
                }
            }
            Spot::Close => menu.turn(Page::Close),
            Spot::Keep => menu.turn(Page::Main),
            Spot::End => {
                self.asked = true;
                let stopper = game.stopper.clone();
                self.voice.run(move || Said::Closing(stopper.ask()));
                // The game may ask something, such as whether to save.
                self.close_menu();
            }
            Spot::Wait => {}
            Spot::Force => self.holding = Some(0.0),
            Spot::Quick(spot) => {
                app.press_quick(spot, worker);
                // Opens or closes the choice of outputs.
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
                let voice = self.voice.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(DOT);
                    voice.wake();
                });
                let dot = self.shell.as_mut().and_then(|shell| shell.get_mut().ok()?.dot(self.screen.as_deref()));
                self.recording = Some((Mutex::new(recording), dot));
            }
            Err(problem) => self.say(problem),
        }
        self.close_menu();
    }

    /// Puts an empty surface over the game.
    fn set_up(&mut self, scale: &mut UiScale, commands: &mut Commands) {
        let Some(Ok(shell)) = self.shell.as_mut().map(Mutex::get_mut) else { return };
        let sheet = shell.cover(self.place.as_deref());
        let ready = shell.wait(&sheet).and_then(|size| Some((size, surface::handle(&sheet)?)));
        let Some((size, handle)) = ready else {
            // Without a surface the controller must stay with the game.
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
            // Bevy opens a window of its own for entities with these.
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
        if let Some(keyboard) = self.keyboard {
            commands.entity(keyboard).insert(UiTargetCamera(camera));
        }
        shell.time(&sheet);
        self.open = Some(Open { sheet, window, camera, root, pressed: self.pressed.take() });
    }

    fn tear_down(&mut self, commands: &mut Commands) {
        let Some(open) = self.open.take() else { return };
        if let Some(board) = self.keyboard {
            keyboard::clear(board, commands);
            commands.entity(board).remove::<UiTargetCamera>();
        }
        for entity in [open.root, open.camera, open.window] {
            commands.entity(entity).despawn();
        }
        self.old.push((open.sheet, LATE));
    }

    /// Work that goes on whether the menu is open or not.
    fn look_after(&mut self, dt: f32, app: &mut App) {
        let shell = self.shell.as_mut().and_then(|shell| shell.get_mut().ok());
        for (_, left) in &mut self.old {
            *left -= dt;
        }
        if let Some(shell) = shell {
            self.old.iter().filter(|(_, left)| *left <= 0.0).for_each(|(sheet, _)| shell.forget(sheet));
        }
        self.old.retain(|(_, left)| *left > 0.0);
        if let Some((recording, dot)) = &mut self.recording
            && dot.is_some()
            && recording.get_mut().is_ok_and(|recording| recording.length() >= DOT)
        {
            *dot = None;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_double_press_goes_to_discord_once() {
        let mut asks = Asks::default();
        assert!(asks.ask());
        assert!(!asks.ask());
        assert_eq!(asks.arrive(true, false), Arrival::Type);
        assert_eq!(asks.arrive(false, true), Arrival::Nothing, "the keyboard is open");
        assert!(asks.ask(), "again, later");
    }

    #[test]
    fn a_late_answer_does_not_reach_the_next_game() {
        let (tell, said) = mpsc::channel();
        tell.send((1, Said::Visit(Ok(Box::new(Visit::stay()))))).unwrap();
        tell.send((2, Said::Around(true, None))).unwrap();
        assert!(matches!(results(&said, 2)[..], [Said::Around(true, None)]));
    }

    #[test]
    fn a_closed_menu_requests_nothing() {
        let mut asks = Asks::default();
        asks.ask();
        asks.forget();
        assert_eq!(asks.arrive(false, false), Arrival::Back);
        // Opened again at once, without a new request.
        asks.ask();
        asks.forget();
        assert_eq!(asks.arrive(true, false), Arrival::Back);
        // Requested again before the first answer.
        asks.ask();
        asks.forget();
        assert!(!asks.ask());
        assert_eq!(asks.arrive(true, false), Arrival::Type);
    }
}
