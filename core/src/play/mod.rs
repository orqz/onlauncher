//! Follows a game from pressing Play until it closes.
mod heavy;
#[cfg(target_os = "linux")]
pub mod hyprland;
#[cfg(target_os = "linux")]
mod popup;
mod processes;
mod remind;
mod stop;

use crate::emulators::host::name_of;
use crate::library::stores::registry::{self, Hive};
use crate::model::*;
#[cfg(target_os = "linux")]
pub(crate) use heavy::system_memory;
pub use heavy::{Crowd, Heavy, close, crowd};
pub use processes::Process;
pub use remind::{Reminder, spoken};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
pub use stop::{PATIENCE, Stopper};

/// A game that stops for less than this is restarting or handing over to another program.
const GRACE: Duration = Duration::from_secs(3);
/// The same after the program ended with an error, which is hardly ever a restart.
const FAILED_GRACE: Duration = Duration::from_secs(1);
/// Other stores run small helpers before the game itself, with a pause in between.
const EARLY_GRACE: Duration = Duration::from_secs(12);
/// Anything that ran for less than this never really started.
pub const TOO_SHORT: Duration = Duration::from_secs(10);
/// A store that takes longer is probably updating the game.
const SLOW: Duration = Duration::from_secs(45);
/// Launchers hand over early on. After this, a full look at everything is rarely needed.
const CALM: Duration = Duration::from_secs(30);
const FULL_LOOK: Duration = Duration::from_secs(10);
const GIVE_UP: Duration = Duration::from_secs(20 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Handed to the store, but the game is not there yet.
    Starting,
    /// The same, and it is taking long.
    Slow,
    /// The store waits for an answer from the user.
    Asking,
    Running,
    /// Over, after running this long.
    Ended(Duration),
    /// It never appeared.
    Missing,
    /// Nothing on this computer tells whether the game runs.
    Unknown,
}

impl Stage {
    /// Nothing will change any more.
    pub fn is_final(self) -> bool {
        matches!(self, Stage::Ended(_) | Stage::Missing | Stage::Unknown)
    }
}

/// A program that onlauncher started itself.
#[derive(Clone, Debug, PartialEq)]
struct Starter {
    pid: u32,
    /// None if it had ended before anybody looked.
    started: Option<u64>,
    /// How often in a row nothing was left of it or its group. After that the system may give the number to any other
    /// program. A single look can miss a program that starts at that very moment.
    missed: u8,
}

impl Starter {
    fn new(pid: u32, started: Option<u64>) -> Self {
        Self { pid, started, missed: 0 }
    }

    fn is_over(&self) -> bool {
        const ENOUGH: u8 = 3;
        self.missed >= ENOUGH
    }

    fn is(&self, process: &Process) -> bool {
        !self.is_over() && process.pid == self.pid && Some(process.started) == self.started
    }

    fn fit(&self, process: &Process) -> bool {
        !self.is_over() && (self.is(process) || process.group == self.pid)
    }

    fn see(&mut self, processes: &[Process]) {
        // The number is not given away while anything is left of the group.
        let taken = processes.iter().any(|process| process.pid == self.pid && Some(process.started) != self.started);
        self.missed = match processes.iter().any(|process| self.fit(process)) {
            _ if taken || self.is_over() => u8::MAX,
            true => 0,
            false => self.missed + 1,
        };
    }
}

/// What else tells the programs of a game apart from those that it opened.
struct Around {
    /// The game is in a sandbox, and so is everything below it. What it opens runs outside.
    sandboxed: bool,
    /// What Steam's wrapper was told to run.
    named: Vec<String>,
    /// Other names of the game's folder, which Steam uses when its own folder is a link.
    linked: Vec<String>,
}

/// How to recognise the game among everything that runs.
#[derive(Clone, Debug, Default, PartialEq)]
struct Signs {
    /// The program onlauncher started, when that is the game and not a store.
    child: Option<Starter>,
    steam: Option<u32>,
    /// Install folder, written like [`plain`].
    folder: Option<String>,
    /// Lutris puts the title in the name of the process that wraps the game.
    lutris: Option<String>,
    /// The folder Prism Launcher names when it starts the game.
    minecraft: Option<String>,
    /// Where the files of the game are. Not enough to find it, but it tells the programs that a game starts apart
    /// from others, such as a browser.
    home: Option<String>,
    /// The same without links on the way, as the system names the files of running programs.
    real: Option<String>,
}

impl Signs {
    fn of(game: &Game, child: Option<Starter>) -> Self {
        let LaunchTarget::Uri(uri) = &game.launch else {
            // Here the program is a launcher, which can close at once or stay open for good.
            if matches!(game.source, Source::BattleNet | Source::Minecraft) {
                let minecraft = folder(game).filter(|_| game.source == Source::Minecraft);
                let minecraft = minecraft.map(|dir| format!("-djava.library.path={dir}/"));
                return Self {
                    folder: folder(game),
                    home: folder(game),
                    real: real(game.install_dir.as_deref()),
                    minecraft,
                    ..Self::default()
                };
            }
            // Programs added by hand can sit in a folder like Downloads, which says nothing.
            let folder = if game.source == Source::Local { None } else { folder(game) };
            let beside = match &game.launch {
                LaunchTarget::Exe { path, .. } => path.parent(),
                _ => None,
            };
            let home = folder.clone().or_else(|| beside.and_then(narrow));
            let real = real(if folder.is_some() { game.install_dir.as_deref() } else { beside });
            return Self { child, folder, home, real, ..Self::default() };
        };
        let steam = steam_id(uri);
        // On Linux Steam wraps every game in a process that carries its number, which is exact.
        let exact = steam.is_some() && cfg!(target_os = "linux");
        Self {
            child: None,
            steam,
            folder: if exact { None } else { folder(game) },
            lutris: (game.source == Source::Lutris).then(|| format!("lutris-wrapper: {}", game.original_title())),
            minecraft: None,
            home: folder(game),
            real: real(game.install_dir.as_deref()),
        }
    }

    /// Whether the sign stays for exactly as long as the game. Steam's wrapper waits for everything
    /// the game started, so a game that restarts itself never gets out of it.
    fn is_exact(&self) -> bool {
        self.steam.is_some() && self.folder.is_none()
    }

    fn any(&self) -> bool {
        *self != Self { home: self.home.clone(), real: self.real.clone(), ..Self::default() }
    }

    /// Forgets a program of our own whose number may belong to another one now.
    fn see(&mut self, processes: &[Process]) {
        if let Some(child) = &mut self.child {
            child.see(processes);
        }
    }

    /// Whether a program is part of the game itself and not something the game opened, such as a browser. Being
    /// started by the game says nothing. In doubt it is not.
    fn owns(&self, process: &Process, around: &Around) -> bool {
        if self.child.as_ref().is_some_and(|child| child.is(process)) {
            return true;
        }
        if is_bystander(process) {
            return false;
        }
        if around.sandboxed || self.has_sign(process, true) {
            return true;
        }
        let Some((program, words)) = process.command.split_first() else { return false };
        // Windows programs below the game run in the same Wine.
        if cfg!(unix) && plain(program).ends_with(".exe") {
            return true;
        }
        // A browser as one file can lie next to a game in Downloads.
        let ours = |path: &str| {
            around.named.contains(&plain(path))
                || self.homes().chain(&around.linked).any(|home| is_inside(path, home))
                    && !plain(path).ends_with(".appimage")
        };
        if ours(&process.file) || ours(program) {
            return true;
        }
        // Scripts and the like. A command line in one word can start anything.
        let first = words.iter().find(|word| !word.starts_with('-'));
        let near = self.home.is_some() && first.is_some_and(|word| !word.starts_with('/') && !word.contains(':'));
        runs_others(program)
            && !words.iter().any(|word| word == "-c")
            && (near || words.iter().any(|word| word.contains(['/', '\\']) && ours(word)))
    }

    fn homes(&self) -> impl Iterator<Item = &String> {
        self.home.iter().chain(&self.real)
    }

    /// What the folder of the game is called in this path, if that leads there over a link.
    fn linked(&self, path: &str) -> Option<String> {
        let real = plain(&Path::new(path).canonicalize().ok()?.to_string_lossy());
        let home = self.homes().find(|home| is_inside(&real, home))?;
        let name = plain(path).strip_suffix(real.get(home.len()..)?)?.to_owned();
        (!name.is_empty() && !is_shared(&name)).then_some(name)
    }

    fn around(&self, processes: &[Process]) -> Around {
        let is_box = |process: &Process| {
            let program = process.command.first().map(|program| name_of(Path::new(program)));
            program.is_some_and(|program| ["flatpak", "bwrap"].contains(&program.as_str()))
        };
        let child = self.child.as_ref();
        let sandboxed = processes.iter().any(|process| child.is_some_and(|child| child.is(process)) && is_box(process));
        let wrappers = processes.iter().filter(|process| self.steam.is_some_and(|id| is_steam_game(process, id)));
        let words = wrappers.flat_map(|wrapper| wrapper.command.iter().skip_while(|word| *word != "--"));
        let words: Vec<_> = words.filter(|word| !word.starts_with('-')).collect();
        let linked = words.iter().filter(|word| word.starts_with('/')).filter_map(|word| self.linked(word)).collect();
        Around { sandboxed, named: words.into_iter().map(|word| plain(word)).collect(), linked }
    }

    fn fit(&self, process: &Process, old: bool) -> bool {
        self.child.as_ref().is_some_and(|child| child.fit(process)) || self.has_sign(process, old)
    }

    fn has_sign(&self, process: &Process, old: bool) -> bool {
        self.steam.is_some_and(|id| is_steam_game(process, id))
            || self.lutris.as_ref().is_some_and(|name| process.command.iter().any(|part| part.starts_with(name)))
            || self
                .minecraft
                .as_ref()
                .is_some_and(|sign| process.command.iter().any(|part| plain(part).starts_with(sign)))
            || self.folder.as_ref().is_some_and(|folder| {
                // A file manager or editor that was already open there is not the game.
                let parts = if old { 1 } else { process.command.len() };
                process.command.iter().take(parts).any(|part| is_inside(part, folder))
            })
    }
}

/// Programs that run a game written for them.
fn runs_others(program: &str) -> bool {
    let name = name_of(Path::new(&plain(program)));
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    ["sh", "bash", "dash", "python", "java", "mono", "dotnet", "wine", "wine64-preloader", "love", "node", "box"]
        .contains(&name)
}

/// Folders of the system, with programs of every kind.
fn is_shared(folder: &str) -> bool {
    let shared = ["/usr", "/bin", "/sbin", "/app", "/snap", "/nix", "/var/lib/flatpak", "/windows"];
    // Windows can be on any drive.
    let folder = match folder.split_once(':') {
        Some((drive, rest)) if drive.len() == 1 => rest,
        _ => folder,
    };
    shared.iter().any(|shared| folder.strip_prefix(shared).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
}

fn folder(game: &Game) -> Option<String> {
    narrow(game.install_dir.as_deref()?)
}

fn narrow(dir: &Path) -> Option<String> {
    // The whole home folder or drive would match everything.
    let home = std::env::home_dir().unwrap_or_default();
    let small = dir.components().count() > 2 && !home.starts_with(dir);
    let name = plain(&dir.to_string_lossy()).trim_end_matches('/').to_owned();
    (small && !is_shared(&name)).then_some(name)
}

/// The folder without links on the way, if that makes a difference.
fn real(dir: Option<&Path>) -> Option<String> {
    let dir = dir?;
    let real = narrow(&dir.canonicalize().ok()?)?;
    (Some(&real) != narrow(dir).as_ref()).then_some(real)
}

/// Shortcuts to games from elsewhere have their number in the upper half of the address.
fn steam_id(uri: &str) -> Option<u32> {
    let id: u64 = uri.strip_prefix("steam://rungameid/")?.parse().ok()?;
    u32::try_from(id).or_else(|_| u32::try_from(id >> 32)).ok()
}

fn is_steam_game(process: &Process, id: u32) -> bool {
    let has = |wanted: &str| process.command.iter().any(|part| part == wanted);
    // Steam installs what a Windows game needs under the game's own number first.
    let setup = || process.command.iter().any(|part| part.contains("iscriptevaluator"));
    has("SteamLaunch") && has(&format!("AppId={id}")) && !setup()
}

fn plain(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Also knows how a Windows program under Wine names the same folder.
fn is_inside(part: &str, folder: &str) -> bool {
    let part = plain(part);
    let below = |path: &str, folder: &str| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    below(&part, folder)
        || part.strip_prefix("z:").is_some_and(|path| below(path, folder))
        || folder
            .split_once("/drive_c/")
            .is_some_and(|(_, inner)| part.strip_prefix("c:/").is_some_and(|path| below(path, inner)))
}

/// Stores, browsers, chat programs and parts of Wine that a game can leave running behind it.
fn is_bystander(process: &Process) -> bool {
    const NAMES: &[&str] = &[
        "steam",
        "steamwebhelper",
        "epicgameslauncher",
        "epicwebhelper",
        "galaxyclient",
        "upc",
        "ubisoftconnect",
        "heroic",
        "lutris",
        "xdg-open",
        "firefox",
        "chrome",
        "chromium",
        "brave",
        "msedge",
        "opera",
        "vivaldi",
        "safari",
        "wineserver",
        "winedevice",
        "services",
        "plugplay",
        "explorer",
        "svchost",
        "rpcss",
        "tabtip",
        "firefox-bin",
        "firefox-esr",
        "zen",
        "zen-bin",
        "zen-browser",
        "librewolf",
        "librewolf-bin",
        "floorp",
        "floorp-bin",
        "waterfox",
        "waterfox-bin",
        "icecat",
        "palemoon",
        "mullvad-browser",
        "tor-browser",
        "google-chrome",
        "google-chrome-stable",
        "chromium-browser",
        "ungoogled-chromium",
        "thorium",
        "thorium-browser",
        "brave-browser",
        "microsoft-edge",
        "vivaldi-bin",
        "opera-stable",
        "epiphany",
        "falkon",
        "konqueror",
        "qutebrowser",
        "discord",
        "discordcanary",
        "discordptb",
        "discord-canary",
        "discord-ptb",
        "discord-phoenix",
        "vesktop",
        "vesktop-bin",
        "legcord",
        "equibop",
        "webcord",
        "goofcord",
        "slack",
        "telegram",
        "telegram-desktop",
        "signal-desktop",
        "element-desktop",
        "teams-for-linux",
        "whatsapp",
        "whatsapp-for-linux",
        "teamspeak",
        "teamspeak3",
        "ts3client",
        "ts3client_linux_amd64",
        "mumble",
        "spotify",
        "obs",
        "obs64",
        "conhost",
        "crashpad_handler",
        "crashhandler",
        "unitycrashhandler64",
        "unitycrashhandler32",
    ];
    let known = |program: &str| {
        let name = name_of(Path::new(&plain(program)));
        NAMES.contains(&name.strip_suffix(".exe").unwrap_or(&name))
    };
    process.command.first().is_some_and(|program| known(program)) || known(&process.file)
}

/// Decides what a game is doing from repeated looks at the running programs.
struct Watch {
    signs: Signs,
    /// Programs that were there before Play was pressed.
    before: HashSet<(u32, u64)>,
    /// The game itself was already running then.
    joined: bool,
    /// Programs that belong to the game, with their start times.
    ours: HashMap<u32, u64>,
    /// When the game was first and last seen, counted from pressing Play.
    seen: Option<(Duration, Duration)>,
    /// The programs of the game that were running at the last full look, and when that was.
    alive: Vec<(u32, u64)>,
    looked: Duration,
    /// The program onlauncher started ended with an error.
    failed: bool,
}

impl Watch {
    fn new(signs: Signs, before: &[Process]) -> Self {
        let joined = before.iter().any(|p| !is_bystander(p) && signs.fit(p, true));
        let before = before.iter().map(|p| (p.pid, p.started)).collect();
        // A program of our own did run, even if it ended before the first look.
        let seen = signs.child.as_ref().map(|_| (Duration::ZERO, Duration::ZERO));
        Self {
            signs,
            before,
            joined,
            ours: HashMap::new(),
            seen,
            alive: Vec::new(),
            looked: Duration::ZERO,
            failed: false,
        }
    }

    /// While the same programs keep running, nothing else needs to be looked at.
    fn unchanged(&mut self, now: Duration, mut is_running: impl FnMut(u32, u64) -> bool) -> bool {
        let calm = self.seen.is_some_and(|(first, _)| now - first > CALM) && now - self.looked < FULL_LOOK;
        let same = calm && !self.alive.is_empty() && self.alive.iter().all(|&(pid, started)| is_running(pid, started));
        if same && let Some((_, last)) = &mut self.seen {
            *last = now;
        }
        same
    }

    /// `known` is true when something other than the process list says that the game runs.
    fn look(&mut self, now: Duration, known: bool, processes: &[Process]) -> Stage {
        self.signs.see(processes);
        if !self.signs.any() {
            return Stage::Unknown;
        }
        self.looked = now;
        if self.find(processes) || known {
            let first = self.seen.map_or(now, |(first, _)| first);
            self.seen = Some((first, now));
            return Stage::Running;
        }
        match self.seen {
            Some((first, last)) => {
                // It ran for longer than this, but nobody watched.
                let ran = if self.joined { (last - first).max(TOO_SHORT) } else { last - first };
                let grace = match &self.signs.child {
                    Some(_) if self.failed => FAILED_GRACE,
                    None if ran < TOO_SHORT && !self.signs.is_exact() => EARLY_GRACE,
                    _ => GRACE,
                };
                if now - last < grace { Stage::Running } else { Stage::Ended(ran) }
            }
            None if now < SLOW => Stage::Starting,
            None if now < GIVE_UP => Stage::Slow,
            None => Stage::Missing,
        }
    }

    /// Whether any program of the game is running. Whatever such a program starts belongs to the
    /// game too, also after the program itself has closed.
    fn find(&mut self, processes: &[Process]) -> bool {
        // A number that now belongs to another program says nothing about its children.
        for process in processes {
            if self.ours.get(&process.pid).is_some_and(|started| *started != process.started) {
                self.ours.remove(&process.pid);
            }
        }
        // What outlives an exact sign was only left behind.
        let exact = self.signs.is_exact();
        let candidates: Vec<_> = processes.iter().filter(|p| !is_bystander(p)).collect();
        loop {
            let known = self.ours.len();
            for process in &candidates {
                let old = self.before.contains(&(process.pid, process.started));
                let heir =
                    !old && !exact && self.ours.get(&process.parent).is_some_and(|started| *started <= process.started);
                if heir || self.signs.fit(process, old) {
                    self.ours.insert(process.pid, process.started);
                }
            }
            if self.ours.len() == known {
                break;
            }
        }
        let alive = candidates.iter().filter(|p| self.ours.get(&p.pid) == Some(&p.started));
        self.alive = alive.map(|p| (p.pid, p.started)).collect();
        !self.alive.is_empty()
    }
}

/// A game that was just started.
pub struct Session {
    watch: Watch,
    child: Option<Child>,
    steam: Option<u32>,
    begun: Instant,
    list: processes::List,
    stopper: Stopper,
    note: Option<String>,
    asks: Arc<AtomicBool>,
}

/// What was running before the game, to tell the two apart, and whether its store asks something.
pub(crate) struct Before(processes::List, Vec<Process>, Arc<AtomicBool>);

impl Before {
    /// Call this right before starting `game`.
    pub fn now(game: &Game) -> Self {
        let mut list = processes::List::default();
        let running = list.read();
        let asks = Arc::new(AtomicBool::new(false));
        #[cfg(target_os = "linux")]
        if let LaunchTarget::Uri(uri) = &game.launch
            && let Some(id) = steam_id(uri)
        {
            popup::keep_away(id, asks.clone());
        }
        #[cfg(not(target_os = "linux"))]
        let _ = game;
        Self(list, running, asks)
    }
}

impl Session {
    pub(crate) fn new(game: &Game, child: Child, mut before: Before, note: Option<String>) -> Self {
        // Nobody else can have its number before it was waited for.
        let starter = Starter::new(child.id(), before.0.started(child.id()));
        let signs = Signs::of(game, Some(starter));
        let watch = Watch::new(signs.clone(), &before.1);
        Self {
            steam: signs.steam,
            stopper: Stopper::new(signs, watch.before.clone()),
            note,
            watch,
            child: Some(child),
            begun: Instant::now(),
            list: before.0,
            asks: before.2,
        }
    }

    /// Nothing was started, so nothing will be seen of it or closed.
    pub(crate) fn pretend() -> Self {
        let signs = Signs::default();
        let watch = Watch::new(signs.clone(), &[]);
        Self {
            steam: None,
            stopper: Stopper::new(signs, watch.before.clone()),
            note: None,
            watch,
            child: None,
            begun: Instant::now(),
            list: processes::List::default(),
            asks: Arc::default(),
        }
    }

    /// Whether the game was already running before Play was pressed.
    pub fn was_running(&self) -> bool {
        self.watch.joined
    }

    /// What was left out when it started and why, as a sentence for the user.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// For ending the game when it hangs, from any thread.
    pub fn stopper(&self) -> Stopper {
        self.stopper.clone()
    }

    /// Looks at the running programs once. Call it about every [`Session::pace`].
    pub fn look(&mut self) -> Stage {
        // Also collects the program once it has ended, whatever it was.
        let ended = self.child.as_mut().and_then(|child| child.try_wait().transpose());
        if let Some(Ok(status)) = ended {
            self.watch.failed = !status.success();
        }
        let alive = self.child.is_some() && ended.is_none();
        if !alive {
            self.child = None;
        }
        let now = self.begun.elapsed();
        if self.watch.unchanged(now, |pid, started| self.list.is_running(pid, started)) {
            return Stage::Running;
        }
        let known = alive && self.watch.signs.child.is_some() || self.steam.is_some_and(steam_says_running);
        let processes = if self.watch.signs.any() { self.list.read() } else { Vec::new() };
        self.stopper.see(&processes);
        match self.watch.look(now, known, &processes) {
            Stage::Starting | Stage::Slow if self.asks.load(Ordering::Relaxed) => Stage::Asking,
            stage => stage,
        }
    }

    /// Quick while the user is waiting, also for the end of a game that seems to be gone. In
    /// between, as slow as is still pleasant when the game closes.
    pub fn pace(&self) -> Duration {
        let waited = self.begun.elapsed();
        let waiting = match self.watch.seen {
            None => waited < SLOW,
            Some((_, last)) => waited < TOO_SHORT || last < self.watch.looked,
        };
        Duration::from_millis(if waiting { 300 } else { 1000 })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            collect(child);
        }
    }
}

/// Whether a game runs right now, whoever started it. Reads all running programs.
pub fn seems_running(game: &Game) -> bool {
    is_among(game, &processes::List::default().read())
}

fn is_among(game: &Game, processes: &[Process]) -> bool {
    let signs = Signs::of(game, None);
    // Programs added by hand have no sign but themselves.
    let program = match &game.launch {
        LaunchTarget::Exe { path, .. } => Some(plain(&path.to_string_lossy())),
        _ => None,
    };
    let is_program = |part: &String| {
        let part = plain(part);
        program.as_deref().is_some_and(|program| part.strip_prefix("z:").unwrap_or(&part) == program)
    };
    let mut others = processes.iter().filter(|process| !is_bystander(process));
    others.any(|process| signs.fit(process, true) || process.command.iter().take(2).any(is_program))
}

/// Someone has to wait for a program, or it stays behind as a zombie when it ends.
pub(crate) fn collect(mut child: Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = std::thread::Builder::new().name("game".into()).spawn(move || child.wait());
    }
}

/// Steam on Windows notes in the registry which games run.
fn steam_says_running(id: u32) -> bool {
    registry::number(Hive::CurrentUser, &format!(r"Software\Valve\Steam\Apps\{id}"), "Running") == Some(1)
}

#[cfg(test)]
mod tests;
