//! Turns the [`StartOptions`] of a game into a command.
//!
//! A store starts its games itself, so options only work for programs and ROMs that onlauncher starts. For Steam there
//! is a line to copy into the game's own launch options.
//!
//! Games with anti-cheat, or that could not be checked for it, get nothing around them or loaded into them: only their
//! arguments and the Proton or Wine they need.
use super::launch::command_for;
use super::stores;
use crate::emulators::Invocation;
use crate::emulators::host::{Host, Os, extension, may_run, name_of};
use crate::model::*;
use crate::overlay;
use crate::overlay::anticheat::{self, Verdict};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// onlauncher starts the game and applies them.
    Here,
    /// The user pastes [`steam_line`] into Steam.
    Steam,
    /// Only the launcher the game comes from can change how it starts.
    Store,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cannot {
    /// Its own launcher starts the game, or this is not Linux.
    Elsewhere,
    /// The game has this anti-cheat.
    Protected(String),
    /// It is not known whether the game has anti-cheat.
    Unchecked,
    /// The tool that does it is not installed.
    Missing(&'static str),
}

/// Which options work for a game.
#[derive(Clone, Debug, PartialEq)]
pub struct Abilities {
    pub way: Way,
    /// Environment variables and a second program.
    pub extras: Result<(), Cannot>,
    pub gamemode: Result<(), Cannot>,
    pub gamescope: Result<(), Cannot>,
    /// Whether it runs through Proton or Wine.
    pub windows: bool,
}

/// Reads the game's folder and may go online, so call it from a background thread.
pub fn abilities(game: &Game) -> Abilities {
    abilities_on(game, &Host::current(), anticheat::check)
}

fn abilities_on(game: &Game, host: &Host, check: fn(&Game) -> Verdict) -> Abilities {
    let way = way(game);
    let extras = match way {
        Way::Store => Err(Cannot::Elsewhere),
        _ => match check(game) {
            Verdict::Clear => Ok(()),
            Verdict::Protected(name) => Err(Cannot::Protected(name)),
            Verdict::Unknown => Err(Cannot::Unchecked),
        },
    };
    let tool = |command: &str, name| match (&extras, host.os) {
        (Err(reason), _) => Err(reason.clone()),
        (_, Os::Windows | Os::Mac) => Err(Cannot::Elsewhere),
        _ if host.which(command).is_none() => Err(Cannot::Missing(name)),
        _ => Ok(()),
    };
    Abilities {
        way,
        gamemode: tool("gamemoderun", "GameMode"),
        gamescope: tool("gamescope", "Gamescope"),
        extras,
        windows: matches!(&game.launch, LaunchTarget::Exe { path, .. } if crate::emulators::needs_wine(path, host)),
    }
}

pub fn way(game: &Game) -> Way {
    match &game.launch {
        LaunchTarget::Uri(uri) if uri.starts_with("steam://rungameid/") => Way::Steam,
        LaunchTarget::Uri(_) => Way::Store,
        // Here the program is a launcher, not the game.
        _ if matches!(game.source, Source::BattleNet | Source::Minecraft) => Way::Store,
        _ => Way::Here,
    }
}

/// Why nothing may be put around a game, if that is so.
fn untouched(verdict: Verdict) -> Option<String> {
    match verdict {
        Verdict::Clear => None,
        Verdict::Protected(name) => Some(format!("onlauncher leaves this game as it is, because it uses {name}.")),
        Verdict::Unknown => {
            Some("onlauncher leaves this game as it is, because it could not be checked for anti-cheat.".into())
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Plan {
    pub game: Invocation,
    pub env: Vec<(OsString, OsString)>,
    pub beside: Option<Invocation>,
    /// What was left out and why, as a sentence for the user.
    pub note: Option<String>,
}

pub(super) fn plan(game: &Game, config: &Config, host: &Host, check: fn(&Game) -> Verdict) -> Result<Plan, String> {
    let options = config.start(&game.id);
    let mut command = command_for(game, config, host)?;
    if way(game) != Way::Here {
        let hud = overlay::prepare(game, config, host, &mut command, false);
        return Ok(Plan { game: command, env: hud_env(hud), beside: None, note: None });
    }
    let mut env = Vec::new();
    if let LaunchTarget::Exe { path, .. } = &game.launch
        && crate::emulators::needs_wine(path, host)
    {
        choose_windows(&options, host, &mut command, &mut env)?;
    }
    command.args.extend(options.args.iter().map(OsString::from));

    let extra = options.gamemode || options.gamescope.is_some() || options.beside.is_some() || !options.env.is_empty();
    // Looking for anti-cheat takes a moment, so only when it matters.
    let mut note = if extra { untouched(check(game)) } else { None };
    let clear = extra && note.is_none();

    let gamescope = options.gamescope.filter(|_| clear).and_then(|size| Some((size, host.which("gamescope")?)));
    let mangoapp = gamescope.is_some() && host.which("mangoapp").is_some();
    let in_flatpak = name_of(&command.program) == "flatpak";
    let before = command.program.clone();
    let hud = overlay::prepare(game, config, host, &mut command, gamescope.is_some());
    // The overlay puts its command before the program, so its arguments start one later.
    let first = usize::from(command.program != before);
    if clear {
        let mut own = own_env(&options);
        if in_flatpak {
            // Flatpaks start with a fresh environment.
            let own = own.drain(..).map(|(name, value)| {
                let mut text = OsString::from("--env=");
                text.push(name);
                text.push("=");
                text.push(value);
                text
            });
            command.args.splice(first + 1..first + 1, own);
        }
        env.extend(own);
        if options.gamemode {
            match host.which("gamemoderun") {
                Some(_) if in_flatpak => note = Some("GameMode does not reach emulators from Flatpak.".into()),
                Some(gamemode) => put_before(&mut command, gamemode, vec![]),
                None => note = Some("GameMode is not installed.".into()),
            }
        }
        match gamescope {
            Some((size, program)) => put_before(&mut command, program, gamescope_args(size, hud.is_some() && mangoapp)),
            None if options.gamescope.is_some() => note = Some("Gamescope is not installed.".into()),
            None => {}
        }
    }
    let beside = match options.beside.as_deref().filter(|_| clear).map(|path| beside(path, &options, host)) {
        Some(Err(reason)) => {
            note = Some(reason);
            None
        }
        other => other.and_then(Result::ok),
    };
    env.extend(hud_env(hud));
    Ok(Plan { game: command, env, beside, note })
}

fn hud_env(settings: Option<PathBuf>) -> Vec<(OsString, OsString)> {
    settings.map(|file| ("MANGOHUD_CONFIGFILE".into(), file.into())).into_iter().collect()
}

fn put_before(command: &mut Invocation, wrapper: PathBuf, mut args: Vec<OsString>) {
    args.push(std::mem::replace(&mut command.program, wrapper).into());
    command.args.splice(0..0, args);
}

fn gamescope_args(size: Gamescope, overlay: bool) -> Vec<OsString> {
    let mut args = vec!["-f".to_owned()];
    if size.width > 0 && size.height > 0 {
        args.extend(["-w".into(), size.width.to_string(), "-h".into(), size.height.to_string()]);
    }
    if size.fps > 0 {
        args.extend(["-r".into(), size.fps.to_string()]);
    }
    if overlay {
        args.push("--mangoapp".into());
    }
    args.push("--".into());
    args.into_iter().map(Into::into).collect()
}

/// Leaves out what the system would refuse.
fn own_env(options: &StartOptions) -> Vec<(OsString, OsString)> {
    let fits = |(name, value): &(&String, &String)| is_variable(name) && !value.contains('\0');
    options.env.iter().filter(fits).map(|(name, value)| (name.into(), value.into())).collect()
}

fn is_variable(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Applies the chosen Proton or Wine, and the folder of its Windows.
fn choose_windows(
    options: &StartOptions,
    host: &Host,
    command: &mut Invocation,
    env: &mut Vec<(OsString, OsString)>,
) -> Result<(), String> {
    if let Some(runner) = &options.runner {
        let gone =
            || format!("{} is no longer there, so choose another Proton or Wine for this game.", name_of(runner));
        if is_proton(runner) {
            command.program = host.which("umu-run").ok_or("Choosing a Proton version needs umu-launcher.")?;
            env.push(("PROTONPATH".into(), runner.into()));
        } else if runner.is_file() && may_run(runner) {
            command.program = runner.clone();
        } else {
            return Err(gone());
        }
    }
    if let Some(prefix) = &options.prefix {
        if !prefix.is_absolute() {
            return Err("The Windows folder of this game needs a full path.".into());
        }
        // Wine makes the folder itself, but not the ones above it.
        if let Some(above) = prefix.parent() {
            std::fs::create_dir_all(above).map_err(|_| format!("{} could not be made.", above.display()))?;
        }
        env.push(("WINEPREFIX".into(), prefix.into()));
    }
    Ok(())
}

fn is_proton(folder: &Path) -> bool {
    folder.join("proton").is_file()
}

fn beside(path: &Path, options: &StartOptions, host: &Host) -> Result<Invocation, String> {
    if !host.is_program(path) {
        return Err(format!("{} was not started with it, because it is gone or is no program.", name_of(path)));
    }
    let mut command = Invocation::program(path, vec![], host)?;
    if extension(path) == "exe" {
        // The two only see each other inside the same Windows, whose variables come from the game's plan.
        choose_windows(options, host, &mut command, &mut Vec::new())?;
    }
    Ok(command)
}

/// A folder of its own for a Windows game that needs one.
pub fn own_prefix(game: &Game) -> PathBuf {
    data_dir().join("prefixes").join(crate::saves::folder_name(&game.id))
}

/// A Proton version or a Wine, for [`StartOptions::runner`].
#[derive(Clone, Debug, PartialEq)]
pub struct Runner {
    pub name: String,
    pub path: PathBuf,
}

/// Every Proton and Wine on this computer, newest first by name. Empty where Windows programs need neither.
pub fn runners() -> Vec<Runner> {
    let host = Host::current();
    if host.os != Os::Linux {
        return Vec::new();
    }
    let mut protons = stores::proton_folders();
    protons.push(host.config.join("heroic/tools/proton"));
    let lutris = host.home.join(".local/share/lutris/runners/wine");
    let wines = [lutris, host.config.join("heroic/tools/wine")];
    runners_in(&host, &protons, &wines)
}

fn runners_in(host: &Host, protons: &[PathBuf], wines: &[PathBuf]) -> Vec<Runner> {
    let inside = |dirs: &[PathBuf]| {
        let entries = dirs.iter().filter_map(|dir| dir.read_dir().ok()).flatten().flatten();
        entries.map(|entry| entry.path()).collect::<Vec<_>>()
    };
    let mut found = Vec::new();
    if host.which("umu-run").is_some() {
        let folders = inside(protons).into_iter().filter(|dir| is_proton(dir));
        found.extend(folders.map(|path| Runner { name: name_of(&path), path }));
    }
    let own = inside(wines).into_iter().map(|dir| (name_of(&dir), dir.join("bin/wine")));
    found.extend(own.filter(|(_, wine)| wine.is_file()).map(|(name, path)| Runner { name, path }));
    found.sort_by_key(|runner| std::cmp::Reverse(natural(&runner.name)));
    // The same folder can often be reached through several links.
    let mut seen = std::collections::HashSet::new();
    found.retain(|runner| runner.path.canonicalize().is_ok_and(|path| seen.insert(path)));
    found.extend(host.which("wine").map(|path| Runner { name: "Wine".into(), path }));
    found
}

/// Sorts 10 after 9.
fn natural(name: &str) -> Vec<(u64, String)> {
    let mut parts = vec![(0u64, String::new())];
    for c in name.to_lowercase().chars() {
        match (c.to_digit(10), parts.last_mut()) {
            (Some(digit), Some((number, text))) if text.is_empty() => {
                *number = number.saturating_mul(10).saturating_add(digit.into());
            }
            (Some(digit), _) => parts.push((digit.into(), String::new())),
            (None, Some((_, text))) => text.push(c),
            (None, None) => {}
        }
    }
    parts
}

/// What to paste into the launch options of a Steam game. Empty when there is nothing to paste.
/// Leaves out what [`abilities`] rules out.
pub fn steam_line(options: &StartOptions, abilities: &Abilities) -> String {
    let mut before = Vec::new();
    if abilities.extras.is_ok() {
        before.extend(
            own_env(options)
                .iter()
                .map(|(name, value)| format!("{}={}", name.to_string_lossy(), quote(&value.to_string_lossy()))),
        );
    }
    if let Some(size) = options.gamescope.filter(|_| abilities.gamescope.is_ok()) {
        before.push("gamescope".into());
        before.extend(gamescope_args(size, false).iter().map(|arg| arg.to_string_lossy().into_owned()));
    }
    if options.gamemode && abilities.gamemode.is_ok() {
        before.push("gamemoderun".into());
    }
    let args = options.args.iter().map(|arg| quote(arg));
    if before.is_empty() {
        // Steam adds plain options after the game by itself.
        return args.collect::<Vec<_>>().join(" ");
    }
    before.push("%command%".into());
    before.into_iter().chain(args).collect::<Vec<_>>().join(" ")
}

/// Steam hands the line to a shell, so nothing in it may have a meaning there.
fn quote(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=+,@%".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return text.into();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Splits what the user typed into arguments. Quotes keep spaces together, and nothing else has a meaning.
pub fn split_args(text: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quote = None;
    for c in text.chars() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                current.get_or_insert_default();
            }
            (None, _) if c.is_whitespace() => args.extend(current.take()),
            _ => current.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err("A quote is not closed.".into());
    }
    args.extend(current);
    Ok(args)
}

/// The opposite of [`split_args`].
pub fn join_args(args: &[String]) -> String {
    let show = |arg: &String| {
        let spaced = arg.is_empty() || arg.contains(|c: char| c.is_whitespace() || c == '\'' || c == '"');
        if !spaced {
            return arg.clone();
        }
        // An argument with both kinds of quotes changes them halfway.
        let parts: Vec<_> =
            arg.split('"').map(|part| if part.is_empty() { String::new() } else { format!("\"{part}\"") }).collect();
        if arg.is_empty() { "\"\"".into() } else { parts.join("'\"'") }
    };
    args.iter().map(show).collect::<Vec<_>>().join(" ")
}

/// Splits typed text such as `NAME=value OTHER="a b"` into variables.
pub fn split_env(text: &str) -> Result<std::collections::BTreeMap<String, String>, String> {
    let variable = |word: String| match word.split_once('=') {
        Some((name, value)) if is_variable(name) => Ok((name.to_owned(), value.to_owned())),
        _ => Err(format!("{word} should look like NAME=value.")),
    };
    split_args(text)?.into_iter().map(variable).collect()
}

/// The opposite of [`split_env`].
pub fn join_env(env: &std::collections::BTreeMap<String, String>) -> String {
    join_args(&env.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests;
