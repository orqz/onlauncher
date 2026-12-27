//! Shows the current game on the user's own Discord profile.
//!
//! This talks to the Discord app on this PC the documented way: no sign-in, no token, and nothing about
//! anyone is read.
use crate::meta::{self, Listing};
use crate::model::{Check, Config, Discord, Game, Showing};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

mod activity;
mod pipe;

pub use activity::Shown;
use activity::{describe, forms, needs_listing, took_name};
use pipe::Pipe;

/// The Application ID of onlauncher itself, from <https://discord.com/developers/applications>. It is public.
/// The application is called "onlauncher". Its logo is a matter of its own, see `LOGO` in `activity.rs`.
/// Nothing is shown on Discord while this is empty.
const APPLICATION_ID: &str = "";

/// Discord may be started after the game, or start again meanwhile.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
/// Discord allows five changes in 20 seconds.
const UPDATE_GAP: Duration = Duration::from_secs(5);
/// How often the store is asked about one game before giving up.
const QUESTIONS: u32 = 4;

/// Ends with the program, or when dropped.
pub struct RichPresence {
    changes: mpsc::Sender<Wish>,
}

enum Wish {
    Nothing,
    Browsing,
    /// The game and when it started, in Unix seconds.
    Playing(Box<Game>, u64),
}

type AskStore = Box<dyn Fn(&Game) -> Option<Listing> + Send>;

/// What it needs from outside, which tests make up.
struct World {
    places: Box<dyn Fn() -> Vec<PathBuf> + Send>,
    listing: AskStore,
    again: Duration,
    gap: Duration,
}

impl RichPresence {
    /// None while it is switched off or has no application id.
    pub fn new(config: &Config) -> Option<Self> {
        let id = application_id(config).filter(|_| config.discord.on)?;
        let world = World {
            places: Box::new(pipe::places),
            listing: Box::new(meta::listing),
            again: LOOK_AGAIN,
            gap: UPDATE_GAP,
        };
        Some(Self::start(id.to_owned(), rules(config), world))
    }

    fn start(id: String, settings: Discord, world: World) -> Self {
        let (changes, rx) = mpsc::channel();
        thread::spawn(move || keep_shown(&id, &settings, &world, &rx));
        Self { changes }
    }

    /// Call when a game starts, with the time in Unix seconds. Never blocks.
    pub fn play(&self, game: &Game, since: u64) {
        let _ = self.changes.send(Wish::Playing(Box::new(game.clone()), since));
    }

    /// Call when no game runs and the user is here. Shows nothing unless the settings say so. Never blocks.
    pub fn browse(&self) {
        let _ = self.changes.send(Wish::Browsing);
    }

    /// Call when the game has ended and nobody is here. Never blocks.
    pub fn clear(&self) {
        let _ = self.changes.send(Wish::Nothing);
    }
}

fn application_id(config: &Config) -> Option<&str> {
    let own = config.discord_app_id.as_deref().map(str::trim).filter(|id| !id.is_empty());
    let id = own.unwrap_or(APPLICATION_ID);
    (!id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// Whether this version can show anything on Discord at all.
pub fn discord_ready(config: &Config) -> bool {
    application_id(config).is_some()
}

/// What the user wants to be seen. Whoever hides a game here does not want to show it there.
fn rules(config: &Config) -> Discord {
    let mut rules = config.discord.clone();
    rules.games.extend(config.library.hidden.iter().map(|id| (id.clone(), Showing::Nothing)));
    rules
}

/// What friends would see of this game, for the settings. Asks the store, so it blocks.
pub fn discord_preview(config: &Config, game: &Game) -> Option<Shown> {
    let settings = &rules(config);
    let listing = needs_listing(settings, game).then(|| meta::listing(game)).flatten();
    describe(settings, game, listing.as_ref())
}

/// Whether Discord on this computer knows the application id. Blocking.
pub fn check_discord(config: &Config) -> Check {
    let unknown = || Check::Refused("Discord does not know this application ID.".into());
    let Some(id) = application_id(config) else { return unknown() };
    let Some(mut pipe) = pipe::places().iter().find_map(|path| pipe::open(path).ok()) else {
        return Check::Unsure("Discord is not open right now.".into());
    };
    match pipe::handshake(&mut pipe, id) {
        Ok(()) => Check::Works,
        Err(error) if error.to_string() == pipe::refused().to_string() => unknown(),
        Err(_) => Check::Unsure("Discord did not answer.".into()),
    }
}

/// The part of the work that belongs to one wish.
struct Task {
    wish: Wish,
    listing: Option<Listing>,
    questions: u32,
    /// The first of the [`forms`] that Discord has not turned down.
    form: usize,
}

impl Task {
    fn new(wish: Wish) -> Self {
        Self { wish, listing: None, questions: 0, form: 0 }
    }

    /// The game to ask the store about.
    fn unknown(&self, settings: &Discord) -> Option<&Game> {
        match &self.wish {
            Wish::Playing(game, _)
                if self.listing.is_none() && self.questions < QUESTIONS && needs_listing(settings, game) =>
            {
                Some(game)
            }
            _ => None,
        }
    }

    fn shown(&self, settings: &Discord) -> Option<(Shown, Option<u64>)> {
        match &self.wish {
            Wish::Nothing => None,
            Wish::Browsing => settings.browsing.then(|| (Shown::browsing(), None)),
            Wish::Playing(game, since) => Some((describe(settings, game, self.listing.as_ref())?, Some(*since))),
        }
    }
}

fn keep_shown(id: &str, settings: &Discord, world: &World, changes: &Receiver<Wish>) {
    let mut task = Task::new(Wish::Nothing);
    let mut connection: Option<Pipe> = None;
    let mut last: Option<Instant> = None;
    // When there is something to do again without being asked.
    let mut due: Option<Instant> = None;
    let mut asked = false;
    loop {
        let change = match due {
            None => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(due) => changes.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        let now = Instant::now();
        match change {
            Ok(wish) => {
                // Discord takes the activity down by itself when the connection ends. So the last game is gone
                // at once, while the next one may have to wait.
                connection = None;
                task = Task::new(changes.try_iter().last().unwrap_or(wish));
                asked = false;
                due = Some(last.map_or(now, |last| now.max(last + world.gap)));
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !asked && let Some(game) = task.unknown(settings) {
            task.listing = (world.listing)(game);
            task.questions += 1;
            if task.listing.is_some() {
                task.form = 0;
            }
            // The game may have ended in the meantime.
            (asked, due) = (true, Some(now));
            continue;
        }
        asked = false;
        let Some((shown, since)) = task.shown(settings) else {
            connection = None;
            due = task.unknown(settings).map(|_| now + world.again);
            continue;
        };
        if connection.is_none() {
            connection = connect(id, &(world.places)());
        }
        if let Some(pipe) = &mut connection {
            // Saying it again changes nothing, but it finds out whether Discord is still there.
            if tell(pipe, &forms(&shown, since), &mut task.form).is_err() {
                connection = None;
            }
            last = Some(Instant::now());
        }
        due = Some(Instant::now() + world.again);
    }
}

/// Goes on to simpler forms until Discord takes one.
fn tell(pipe: &mut Pipe, forms: &[serde_json::Value], form: &mut usize) -> io::Result<()> {
    while let Some(activity) = forms.get(*form) {
        if pipe::set_activity(pipe, activity)?.is_some_and(|answer| took_name(activity, &answer)) {
            return Ok(());
        }
        *form += 1;
    }
    // Asking again would give the same answer, but the next minute may be another Discord.
    *form = 0;
    Err(pipe::refused())
}

fn connect(id: &str, places: &[PathBuf]) -> Option<Pipe> {
    places.iter().find_map(|path| {
        let mut pipe = pipe::open(path).ok()?;
        pipe::handshake(&mut pipe, id).ok()?;
        Some(pipe)
    })
}

#[cfg(test)]
mod tests;
