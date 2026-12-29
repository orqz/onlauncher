//! Tells the programs of a game apart from everything else that runs.
use super::processes::Process;
use crate::emulators::host::name_of;
use crate::files::resolve;
use crate::model::*;
use std::collections::HashMap;
use std::path::Path;

/// A program that onlauncher started itself.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Starter {
    pid: u32,
    /// None if it had ended before the first look.
    started: Option<u64>,
    /// How often in a row nothing was left of it or its group. After that the system may reuse the number. A single
    /// look can miss a program that is just starting.
    missed: u8,
}

impl Starter {
    pub(super) fn new(pid: u32, started: Option<u64>) -> Self {
        Self { pid, started, missed: 0 }
    }

    fn is_over(&self) -> bool {
        const ENOUGH: u8 = 3;
        self.missed >= ENOUGH
    }

    pub(super) fn is(&self, process: &Process) -> bool {
        !self.is_over() && process.pid == self.pid && Some(process.started) == self.started
    }

    pub(super) fn fit(&self, process: &Process) -> bool {
        !self.is_over() && (self.is(process) || process.group == self.pid)
    }

    pub(super) fn see(&mut self, processes: &[Process]) {
        // The number is not reused while anything is left of the group.
        let taken = processes.iter().any(|process| process.pid == self.pid && Some(process.started) != self.started);
        self.missed = match processes.iter().any(|process| self.fit(process)) {
            _ if taken || self.is_over() => u8::MAX,
            true => 0,
            false => self.missed + 1,
        };
    }
}

/// More facts that tell the programs of a game apart from those that it opened.
pub(super) struct Around {
    /// The game is in a sandbox, and so is everything below it. What it opens runs outside.
    pub(super) sandboxed: bool,
    /// The programs in the arguments of Steam's wrapper.
    named: Vec<String>,
    /// Other names of the game's folder, which Steam uses when its own folder is a link.
    linked: Vec<String>,
}

/// How to recognise the game among everything that runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Signs {
    /// The program onlauncher started, if that is the game and not a store.
    pub(super) child: Option<Starter>,
    pub(super) steam: Option<u32>,
    /// Install folder, written like [`plain`].
    pub(super) folder: Option<String>,
    /// Lutris puts the title in the name of the process that wraps the game.
    pub(super) lutris: Option<String>,
    /// The folder that Prism Launcher passes when it starts the game.
    pub(super) minecraft: Option<String>,
    /// The folder of the game's files. Not enough to find the game, but it tells its programs apart from others that it
    /// starts, such as a browser.
    pub(super) home: Option<String>,
    /// The same with links resolved, as the system names the files of running programs.
    pub(super) real: Option<String>,
}

impl Signs {
    pub(super) fn of(game: &Game, child: Option<Starter>) -> Self {
        let LaunchTarget::Uri(uri) = &game.launch else {
            // Here the program is a launcher, which can close at once or stay open.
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
            // Programs added by hand can be in a folder like Downloads, which says nothing.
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
        // On Linux Steam wraps every game in a process with its number, which is exact.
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

    /// Whether the sign lasts exactly as long as the game. Steam's wrapper waits for everything the game started, even
    /// when the game restarts itself.
    pub(super) fn is_exact(&self) -> bool {
        self.steam.is_some() && self.folder.is_none()
    }

    pub(super) fn any(&self) -> bool {
        *self != Self { home: self.home.clone(), real: self.real.clone(), ..Self::default() }
    }

    /// Forgets the started program once its number may belong to another one.
    pub(super) fn see(&mut self, processes: &[Process]) {
        if let Some(child) = &mut self.child {
            child.see(processes);
        }
    }

    /// Whether a program is part of the game itself and not something the game opened, such as a browser. That the game
    /// started it proves nothing. False when unsure.
    pub(super) fn owns(&self, process: &Process, around: &Around) -> bool {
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
        // A browser that is a single file can be next to a game in Downloads.
        let ours = |path: &str| {
            around.named.contains(&plain(path))
                || self.homes().chain(&around.linked).any(|home| is_inside(path, home))
                    && !plain(path).ends_with(".appimage")
        };
        if ours(&process.file) || ours(program) {
            return true;
        }
        // Scripts and the like. A command line in a single argument can start anything.
        let first = words.iter().find(|word| !word.starts_with('-'));
        let near = self.home.is_some() && first.is_some_and(|word| !word.starts_with('/') && !word.contains(':'));
        runs_others(program)
            && !words.iter().any(|word| word == "-c")
            && (near || words.iter().any(|word| word.contains(['/', '\\']) && ours(word)))
    }

    fn homes(&self) -> impl Iterator<Item = &String> {
        self.home.iter().chain(&self.real)
    }

    /// The path within the folder of the game, for a path that leads there over a link.
    pub(super) fn linked(&self, path: &str) -> Option<String> {
        let real = plain(&resolve(Path::new(path)).ok()?.to_string_lossy());
        let home = self.homes().find(|home| is_inside(&real, home))?;
        let name = plain(path).strip_suffix(real.get(home.len()..)?)?.to_owned();
        (!name.is_empty() && !is_shared(&name)).then_some(name)
    }

    pub(super) fn around(&self, processes: &[Process]) -> Around {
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

    pub(super) fn fit(&self, process: &Process, old: bool) -> bool {
        self.child.as_ref().is_some_and(|child| child.fit(process)) || self.has_sign(process, old)
    }

    pub(super) fn has_sign(&self, process: &Process, old: bool) -> bool {
        self.steam.is_some_and(|id| is_steam_game(process, id))
            || self.lutris.as_ref().is_some_and(|name| process.command.iter().any(|part| part.starts_with(name)))
            || self
                .minecraft
                .as_ref()
                .is_some_and(|sign| process.command.iter().any(|part| plain(part).starts_with(sign)))
            || self.folder.as_ref().is_some_and(|folder| {
                // A file manager or editor that already had the folder open is not the game.
                let parts = if old { 1 } else { process.command.len() };
                process.command.iter().take(parts).any(|part| is_inside(part, folder))
            })
    }
}

/// Programs that run games written for them.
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

pub(super) fn folder(game: &Game) -> Option<String> {
    narrow(game.install_dir.as_deref()?)
}

fn narrow(dir: &Path) -> Option<String> {
    // The whole home folder or drive would match everything.
    let home = std::env::home_dir().unwrap_or_default();
    let small = dir.components().count() > 2 && !home.starts_with(dir);
    let name = plain(&dir.to_string_lossy()).trim_end_matches('/').to_owned();
    (small && !is_shared(&name)).then_some(name)
}

/// The folder with links resolved, if that is a different path.
pub(super) fn real(dir: Option<&Path>) -> Option<String> {
    let dir = dir?;
    let real = narrow(&resolve(dir).ok()?)?;
    (Some(&real) != narrow(dir).as_ref()).then_some(real)
}

/// Shortcuts to games from other stores have their number in the upper half of the address.
pub(super) fn steam_id(uri: &str) -> Option<u32> {
    let id: u64 = uri.strip_prefix("steam://rungameid/")?.parse().ok()?;
    u32::try_from(id).or_else(|_| u32::try_from(id >> 32)).ok()
}

pub(super) fn is_steam_game(process: &Process, id: u32) -> bool {
    let has = |wanted: &str| process.command.iter().any(|part| part == wanted);
    // Steam first installs what a Windows game needs, under the game's own number.
    let setup = || process.command.iter().any(|part| part.contains("iscriptevaluator"));
    has("SteamLaunch") && has(&format!("AppId={id}")) && !setup()
}

pub(super) fn plain(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Also knows the name that a Windows program under Wine has for the folder.
pub(super) fn is_inside(part: &str, folder: &str) -> bool {
    let part = plain(part);
    let below = |path: &str, folder: &str| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    below(&part, folder)
        || part.strip_prefix("z:").is_some_and(|path| below(path, folder))
        || folder
            .split_once("/drive_c/")
            .is_some_and(|(_, inner)| part.strip_prefix("c:/").is_some_and(|path| below(path, inner)))
}

const STORES: &str =
    "steam steamwebhelper epicgameslauncher epicwebhelper galaxyclient upc ubisoftconnect heroic lutris";

/// Browsers, chat programs, parts of Wine and others that a game can open or leave running.
const OTHERS: &str = "xdg-open wineserver winedevice services plugplay explorer svchost rpcss tabtip conhost \
    crashpad_handler crashhandler unitycrashhandler64 unitycrashhandler32 \
    firefox firefox-bin firefox-esr zen zen-bin zen-browser librewolf librewolf-bin floorp floorp-bin waterfox \
    waterfox-bin icecat palemoon mullvad-browser tor-browser chrome google-chrome google-chrome-stable chromium \
    chromium-browser ungoogled-chromium thorium thorium-browser brave brave-browser msedge microsoft-edge opera \
    opera-stable vivaldi vivaldi-bin safari epiphany falkon konqueror qutebrowser \
    discord discordcanary discordptb discord-canary discord-ptb discord-phoenix vesktop vesktop-bin legcord equibop \
    webcord goofcord slack telegram telegram-desktop signal-desktop element-desktop teams-for-linux whatsapp \
    whatsapp-for-linux teamspeak teamspeak3 ts3client ts3client_linux_amd64 mumble spotify obs obs64";

/// Whether a program is a store or another program that is never the game itself.
pub(super) fn is_bystander(process: &Process) -> bool {
    is_store(process) || is_among(process, OTHERS)
}

pub(super) fn is_store(process: &Process) -> bool {
    is_among(process, STORES)
}

fn is_among(process: &Process, names: &str) -> bool {
    let known = |program: &str| {
        let name = name_of(Path::new(&plain(program)));
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        names.split_whitespace().any(|known| known == name)
    };
    process.command.first().is_some_and(|program| known(program)) || known(&process.file)
}

/// Adds the programs that belong to a game to `ours`, with their start times. `fits` is told whether a program was
/// started by one of them, even by one that has closed since.
pub(super) fn gather(ours: &mut HashMap<u32, u64>, programs: &[&Process], fits: impl Fn(&Process, bool) -> bool) {
    loop {
        let known = ours.len();
        for process in programs {
            let heir = ours.get(&process.parent).is_some_and(|started| *started <= process.started);
            if fits(process, heir) {
                ours.insert(process.pid, process.started);
            }
        }
        if ours.len() == known {
            return;
        }
    }
}
