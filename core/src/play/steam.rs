//! Reads Steam's logs while it starts a game.
use super::processes::Process;
use super::start::Wait;
use crate::emulators::host::name_of;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Steam answers some of its own questions, all well within this time.
const MOMENT: Duration = Duration::from_millis(1200);

pub fn runs(processes: &[Process]) -> bool {
    processes
        .iter()
        .any(|process| process.command.first().is_some_and(|program| name_of(Path::new(program)) == "steam"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Goes on without the user.
    Busy,
    Update,
    Shaders,
    /// Steam starts, and the user is signed in or will be automatically.
    SignsIn,
    Asks,
    Started,
    Failed,
    /// Progress of the shaders.
    Percent(u8),
}

/// The state of a start.
#[derive(Default)]
pub struct Progress {
    wait: Wait,
    asked: Option<Duration>,
    /// When Steam finished, and whether that was because it gave up.
    over: Option<(Duration, bool)>,
}

impl Progress {
    /// `cold` is whether Steam has to start first.
    pub fn new(cold: bool) -> Self {
        Self { wait: if cold { Wait::Steam } else { Wait::Unknown }, ..Self::default() }
    }

    pub fn step(&mut self, now: Duration, step: Step) {
        if let Step::Percent(part) = step {
            if let Wait::Shaders(percent) = &mut self.wait {
                *percent = Some(part);
            }
            return;
        }
        self.asked = (step == Step::Asks).then_some(self.asked.unwrap_or(now));
        self.over = matches!(step, Step::Started | Step::Failed).then_some((now, step == Step::Failed));
        self.wait = match (step, self.wait) {
            (Step::Update, _) => Wait::Update,
            (Step::Shaders, Wait::Shaders(percent)) => Wait::Shaders(percent),
            (Step::Shaders, _) => Wait::Shaders(None),
            (Step::SignsIn, _) => Wait::Steam,
            // Whether it is a question is only known a moment later.
            (Step::Asks, wait) => wait,
            _ => Wait::Unknown,
        };
    }

    pub fn wait(&self, now: Duration) -> Wait {
        if self.asks(now) { Wait::Question } else { self.wait }
    }

    pub fn asks(&self, now: Duration) -> bool {
        self.asked.is_some_and(|asked| now.saturating_sub(asked) >= MOMENT)
    }

    pub fn has_failed(&self) -> bool {
        self.over.is_some_and(|(_, failed)| failed)
    }

    /// For how long the game is running.
    pub fn started(&self, now: Duration) -> Option<Duration> {
        self.over.filter(|(_, failed)| !failed).map(|(at, _)| now.saturating_sub(at))
    }
}

pub struct Logs {
    console: Tail,
    login: Tail,
    shaders: Tail,
    game: String,
    replay: String,
}

impl Logs {
    /// Only reads what is written from now on. None if Steam never ran here.
    pub fn open(id: u32) -> Option<Self> {
        let home = std::env::home_dir()?;
        let places = [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"];
        let folder = places.iter().map(|place| home.join(place).join("logs")).find(|path| path.is_dir())?;
        Some(Self::of(&folder, id))
    }

    fn of(folder: &Path, id: u32) -> Self {
        Self {
            console: Tail::new(folder.join("console_log.txt")),
            login: Tail::new(folder.join("steamui_login.txt")),
            shaders: Tail::new(folder.join("shader_log.txt")),
            game: format!("GameAction [AppID {id},"),
            replay: format!("Still replaying {id} ("),
        }
    }

    pub fn read(&mut self) -> Vec<Step> {
        let mut steps: Vec<_> = self.login.read().lines().filter_map(login).collect();
        steps.extend(self.console.read().lines().filter_map(|line| step(line, &self.game)));
        steps.extend(self.shaders.read().lines().filter_map(|line| percent(line, &self.replay)));
        steps
    }
}

fn step(line: &str, game: &str) -> Option<Step> {
    let (_, rest) = line.split_once(game)?;
    let (_, does) = rest.split_once("LaunchApp ")?;
    if does.starts_with("failed") {
        return Some(Step::Failed);
    }
    let first = |text: &str| text.split_whitespace().next().unwrap_or_default().to_owned();
    if let Some(task) = does.strip_prefix("waiting for user response to ") {
        return Some(match first(task).as_str() {
            // There is a button to skip it, but it continues without.
            "ProcessingShaderCache" => Step::Shaders,
            "CreatingProcess" => Step::Busy,
            // Licence agreements, save conflicts, launch options and any other question.
            _ => Step::Asks,
        });
    }
    Some(match does.strip_prefix("changed task to ").map(first).as_deref() {
        Some("Completed") => Step::Started,
        Some("Failed") => Step::Failed,
        Some("ProcessingShaderCache") => Step::Shaders,
        Some("DownloadingDepots" | "DownloadingWorkshop") => Step::Update,
        _ => Step::Busy,
    })
}

fn login(line: &str) -> Option<Step> {
    let (_, state) = line.split_once("SetLoginState: ")?;
    Some(if state.starts_with("WaitingForCredentials") { Step::Asks } else { Step::SignsIn })
}

fn percent(line: &str, replay: &str) -> Option<Step> {
    let (_, rest) = line.split_once(replay)?;
    rest.split_once('%')?.0.parse().ok().filter(|part| *part <= 100).map(Step::Percent)
}

/// Reads what is added to a file, also after it was created anew.
struct Tail {
    path: PathBuf,
    file: Option<File>,
    rest: Vec<u8>,
}

impl Tail {
    fn new(path: PathBuf) -> Self {
        let mut file = File::open(&path).ok();
        if file.as_mut().is_some_and(|file| file.seek(SeekFrom::End(0)).is_err()) {
            file = None;
        }
        Self { path, file, rest: Vec::new() }
    }

    fn read(&mut self) -> String {
        const MOST: u64 = 1 << 20;
        if let Some(file) = &mut self.file {
            let _ = file.take(MOST).read_to_end(&mut self.rest);
        }
        if self.is_replaced() {
            self.file = File::open(&self.path).ok();
        }
        // The last line may be incomplete.
        let end = self.rest.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
        let lines: Vec<u8> = self.rest.drain(..end).collect();
        if self.rest.len() as u64 > MOST {
            self.rest.clear();
        }
        String::from_utf8_lossy(&lines).into_owned()
    }

    fn is_replaced(&mut self) -> bool {
        let Ok(now) = std::fs::metadata(&self.path) else { return false };
        let Some(file) = &mut self.file else { return true };
        let same = file.metadata().is_ok_and(|open| open.ino() == now.ino());
        !same || file.stream_position().is_ok_and(|at| at > now.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn line(app: u32, does: &str) -> String {
        format!("[2026-12-27 01:23:27] GameAction [AppID {app}, ActionID 1] : LaunchApp {does} \"\"\n")
    }

    #[test]
    fn tells_questions_from_work() {
        let step = |does: &str| step(&line(620, does), "GameAction [AppID 620,");
        assert_eq!(step("waiting for user response to ProcessingShaderCache"), Some(Step::Shaders));
        assert_eq!(step("waiting for user response to CreatingProcess"), Some(Step::Busy));
        for task in ["ShowEula", "SynchronizingCloud", "ShowLaunchOption", "ShowInterstitials", "SomethingNew"] {
            assert_eq!(step(&format!("waiting for user response to {task}")), Some(Step::Asks), "{task}");
        }
        assert_eq!(step("changed task to DownloadingDepots with"), Some(Step::Update));
        assert_eq!(step("changed task to SynchronizingCloud with"), Some(Step::Busy));
        assert_eq!(step("continues with user response"), Some(Step::Busy));
        assert_eq!(step("changed task to Completed with"), Some(Step::Started));
        assert_eq!(step("failed with AppError_18 with"), Some(Step::Failed));
        assert_eq!(super::step(&line(62, "failed with"), "GameAction [AppID 620,"), None);
        assert_eq!(super::step("GameAction [AppID 620, cut", "GameAction [AppID 620,"), None);
    }

    #[test]
    fn follows_a_log_that_is_made_anew() {
        let dir = crate::testing::TempDir::new("steam-log");
        let path = dir.file("console_log.txt", line(620, "failed"));
        let mut logs = Logs::of(&dir.0, 620);
        assert_eq!(logs.read(), []);
        let mut steam = File::options().append(true).open(&path).unwrap();
        steam.write_all(b"GameAction [AppID 620, ActionID 2] : LaunchApp waiting for ").unwrap();
        assert_eq!(logs.read(), []);
        steam.write_all(b"user response to ShowCDKey \"\"\n").unwrap();
        assert_eq!(logs.read(), [Step::Asks]);

        std::fs::rename(&path, dir.0.join("console_log.previous.txt")).unwrap();
        dir.file("console_log.txt", line(620, "changed task to Completed with"));
        dir.file("steamui_login.txt", "[ None ] SetLoginState: WaitingForCredentials - OK\n");
        dir.file("shader_log.txt", "Still replaying 620 (42%, 1/2).\nStill replaying 62 (7%, 1/2).\n");
        logs.read();
        assert_eq!(logs.read(), [Step::Asks, Step::Started, Step::Percent(42)]);
    }

    #[test]
    fn only_a_long_wait_counts_as_a_question() {
        let mut progress = Progress::new(true);
        assert_eq!(progress.wait(at(0)), Wait::Steam);
        progress.step(at(500), Step::Asks);
        assert!(!progress.asks(at(900)) && progress.asks(at(1700)));
        progress.step(at(2000), Step::Shaders);
        progress.step(at(2100), Step::Percent(3));
        progress.step(at(2200), Step::Shaders);
        assert_eq!(progress.wait(at(900_000)), Wait::Shaders(Some(3)));
        progress.step(at(900_000), Step::Started);
        assert_eq!((progress.wait(at(900_500)), progress.started(at(900_500))), (Wait::Unknown, Some(at(500))));
        progress.step(at(901_000), Step::Failed);
        assert!(progress.has_failed() && progress.started(at(901_000)).is_none());
    }
}
