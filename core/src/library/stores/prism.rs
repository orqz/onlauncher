//! Minecraft instances of Prism Launcher.
//!
//! Only the settings of the launcher and of each instance are read, never its list of accounts.
//! <https://github.com/PrismLauncher/PrismLauncher/blob/develop/launcher/BaseInstance.cpp>
use super::{env_dir, home, pc_game};
use crate::emulators::host::{Host, Os};
use crate::model::*;
use std::fs;
use std::path::{Path, PathBuf};

const FLATPAK: &str = "org.prismlauncher.PrismLauncher";

pub fn scan() -> Vec<Game> {
    let installs = installs(&Host::current());
    installs.iter().flat_map(|(data, program, args)| instances(data, program, args)).collect()
}

/// Folders with data, and what starts the launcher that uses it.
fn installs(host: &Host) -> Vec<(PathBuf, PathBuf, Vec<String>)> {
    let mut found = vec![];
    let (data, program) = match host.os {
        Os::Linux => (
            env_dir("XDG_DATA_HOME", home().join(".local/share")).join("PrismLauncher"),
            host.which("prismlauncher").map(|_| "prismlauncher".into()),
        ),
        Os::Mac => (
            home().join("Library/Application Support/PrismLauncher"),
            Some("/Applications/Prism Launcher.app/Contents/MacOS/prismlauncher".into()),
        ),
        Os::Windows => (
            env_dir("APPDATA", home().join("AppData/Roaming")).join("PrismLauncher"),
            Some(
                env_dir("LOCALAPPDATA", home().join("AppData/Local")).join("Programs/PrismLauncher/prismlauncher.exe"),
            ),
        ),
    };
    if let Some(program) = program.filter(|path| path.components().count() == 1 || path.is_file()) {
        found.push((data, program, vec![]));
    }
    if host.has_flatpak(FLATPAK) {
        let data = home().join(".var/app").join(FLATPAK).join("data/PrismLauncher");
        found.push((data, "flatpak".into(), vec!["run".into(), FLATPAK.into()]));
    }
    found
}

fn instances(data: &Path, program: &Path, args: &[String]) -> Vec<Game> {
    let settings = fs::read_to_string(data.join("prismlauncher.cfg")).unwrap_or_default();
    // A relative folder is meant from the launcher's own.
    let folder = data.join(general(&settings, "InstanceDir").unwrap_or_else(|| "instances".into()));
    let mut games: Vec<Game> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| instance(&entry.path(), program, args))
        .collect();
    games.sort_by(|a, b| a.id.cmp(&b.id));
    games
}

fn instance(dir: &Path, program: &Path, args: &[String]) -> Option<Game> {
    let id = dir.file_name()?.to_str()?;
    // The launcher's own folders for downloads, and nothing that could be taken for an option.
    if id.starts_with(['.', '_', '-']) {
        return None;
    }
    let settings = fs::read_to_string(dir.join("instance.cfg")).ok()?;
    let name = general(&settings, "name").unwrap_or_else(|| id.to_owned());
    let number = |key: &str| general(&settings, key)?.parse::<u64>().ok().filter(|number| *number > 0);
    let args = args.iter().cloned().chain(["--launch".into(), id.to_owned()]).collect();
    let launch = LaunchTarget::Exe { path: program.to_owned(), args };
    let mut game = pc_game(format!("prism:{id}"), title(name), Source::Minecraft, launch);
    game.install_dir = Some(dir.to_owned());
    game.playtime = number("totalTimePlayed").and_then(|seconds| u32::try_from(seconds / 60).ok());
    game.last_played = number("lastLaunchTime").map(|milliseconds| milliseconds / 1000);
    game.hero = ["minecraft", ".minecraft"].iter().find_map(|game| newest_picture(&dir.join(game).join("screenshots")));
    Some(game)
}

/// Many instances are only named after their version.
fn title(name: String) -> String {
    if name.starts_with(|c: char| c.is_ascii_digit()) { format!("Minecraft {name}") } else { name }
}

fn newest_picture(dir: &Path) -> Option<PathBuf> {
    // They are named by date.
    let files = fs::read_dir(dir).ok()?.flatten().take(20_000).map(|file| file.path());
    files.filter(|path| path.extension().is_some_and(|ending| ending == "png")).max()
}

/// A value from the first part of a file as Qt writes it.
fn general(text: &str, key: &str) -> Option<String> {
    let lines =
        text.lines().map(str::trim).skip_while(|line| *line == "[General]").take_while(|line| !line.starts_with('['));
    let value = lines.filter_map(|line| line.split_once('=')).find(|(name, _)| name.trim() == key)?.1.trim();
    let value = match value.strip_prefix('"') {
        Some(quoted) => unescape(quoted.strip_suffix('"').unwrap_or(quoted)),
        None => unescape(value),
    };
    (!value.is_empty()).then_some(value)
}

/// <https://doc.qt.io/qt-6/qsettings.html#Format-enum>
fn unescape(text: &str) -> String {
    let mut plain = String::new();
    // Letters outside the basic ones can come as two numbers.
    let mut units: Vec<u16> = vec![];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = if c == '\\' { chars.next() } else { None };
        if next == Some('x') {
            let mut unit = 0u16;
            while let Some(digit) = chars.peek().and_then(|c| c.to_digit(16)) {
                unit = unit.wrapping_mul(16).wrapping_add(digit as u16);
                chars.next();
            }
            units.push(unit);
            continue;
        }
        plain.push_str(&String::from_utf16_lossy(&std::mem::take(&mut units)));
        plain.push(match next {
            None => c,
            Some('n' | 'r' | 't') => ' ',
            Some(other) => other,
        });
    }
    plain + &String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn reads_instances() {
        let prism = TempDir::new("prism");
        prism.write("prismlauncher.cfg", "[General]\nInstanceDir=mine\nLanguage=en\n[UI]\nInstanceDir=no\n");
        prism.write(
            "mine/Quail Pack/instance.cfg",
            "[General]\nConfigVersion=1.3\nlastLaunchTime=1700000000123\nname=\"Quail, \\\"Pack\\\" \\xe9\"\ntotalTimePlayed=3700\n\n[UI]\nname=no\n",
        );
        prism.write("mine/Quail Pack/minecraft/screenshots/2026-01-01.png", "");
        let newest = prism.write("mine/Quail Pack/minecraft/screenshots/2026-02-01.png", "");
        prism.write("mine/plain/instance.cfg", "name=1.21.4\n");
        prism.write("mine/.LAUNCHER_TEMP/instance.cfg", "name=no\n");
        prism.write("mine/empty/notes.txt", "");
        let games = instances(&prism.0, Path::new("flatpak"), &["run".into()]);
        assert_eq!(games.len(), 2);
        assert_eq!((games[0].id.as_str(), games[0].title.as_str()), ("prism:Quail Pack", "Quail, \"Pack\" é"));
        assert_eq!((games[0].playtime, games[0].last_played), (Some(61), Some(1_700_000_000)));
        assert_eq!(games[0].hero, Some(newest));
        let args = ["run", "--launch", "Quail Pack"].map(str::to_owned).into();
        assert_eq!(games[0].launch, LaunchTarget::Exe { path: "flatpak".into(), args });
        assert_eq!((games[1].title.as_str(), games[1].playtime), ("Minecraft 1.21.4", None));
        assert!(instances(&prism.0.join("gone"), Path::new("x"), &[]).is_empty());
    }

    #[test]
    fn reads_letters_written_as_numbers() {
        assert_eq!(unescape(r"\xd83d\xdc26 Quail\\\x41"), "🐦 Quail\\A");
        assert_eq!(unescape(r"a\"), "a\\");
    }
}
