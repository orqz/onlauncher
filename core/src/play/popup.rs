//! Keeps Steam's "Launching" window out of sight on Hyprland while a game starts. It covers the
//! screen for seconds and says nothing that onlauncher doesn't already show.
//!
//! The window waits on a hidden workspace, and comes back when Steam has a question or takes long.
//! No rule is added to Hyprland, so there is nothing to clean up afterwards.
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const HIDDEN: &str = "special:onlauncher";
/// Steam answers some of its own questions, all within a fraction of this.
const MOMENT: Duration = Duration::from_millis(1200);
/// Whatever takes longer is worth seeing.
const LIMIT: Duration = Duration::from_secs(15);
/// The same when Steam's log can't be read, so that a question would go unnoticed.
const BLIND_LIMIT: Duration = Duration::from_secs(4);
/// How long to look out for the window. Steam itself may have to start first.
const PATIENCE: Duration = Duration::from_secs(120);
/// Steam closes the window by itself about this long after the game was started.
const LINGER: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(100);

/// What Steam calls the window in each of its languages. Its questions have other names.
const TITLES: [&str; 26] = [
    "launching",
    "iniciando",
    "a iniciar",
    "starter",
    "startar",
    "запуск",
    "пускане",
    "γίνεται εκκίνηση",
    "lancement",
    "uruchamianie",
    "جارٍ التشغيل",
    "đang khởi động",
    "wird gestartet",
    "se lansează",
    "실행 중",
    "启动中",
    "正在啟動",
    "meluncurkan",
    "avvio in corso",
    "起動中",
    "käynnistetään",
    "กำลังเปิด",
    "spouštění",
    "başlatılıyor",
    "wordt gestart",
    "indítás",
];

/// Call this right before Steam is asked to start the game with this number. `asks` is true for as
/// long as Steam waits for an answer from the user.
pub fn keep_away(id: u32, asks: Arc<AtomicBool>) {
    let log = steam_log().and_then(|path| Log::open(&path, id));
    // Listening has to start before the window can open.
    let desktop = Desktop::find().and_then(|desktop| Some((desktop.listen()?, desktop)));
    if log.is_some() || desktop.is_some() {
        let _ = std::thread::Builder::new().name("popup".into()).spawn(move || watch(desktop, log, &asks));
    }
}

fn steam_log() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let places = [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"];
    places.iter().map(|place| home.join(place).join("logs/console_log.txt")).find(|path| path.is_file())
}

fn watch(mut desktop: Option<(Events, Desktop)>, mut log: Option<Log>, asks: &AtomicBool) {
    let begun = Instant::now();
    let mut watch = Watch::new(log.is_some());
    loop {
        let news = log.as_mut().map(Log::read).unwrap_or_default();
        let opened = match &mut desktop {
            Some((events, _)) => events.read(),
            None => {
                std::thread::sleep(LOOK);
                Some(Vec::new())
            }
        };
        let Some(opened) = opened else { return asks.store(false, Ordering::Relaxed) };
        let now = begun.elapsed();
        for step in news {
            watch.step(now, step);
        }
        asks.store(watch.asks(now), Ordering::Relaxed);
        if let Some((_, desktop)) = &desktop {
            for event in opened {
                match event {
                    Event::Opened(address) if !watch.shows(now) => {
                        if let Some(workspace) = desktop.home_of(&address)
                            && desktop.hide(&address, &workspace)
                        {
                            watch.hide(now, address, workspace);
                        }
                    }
                    Event::Opened(_) => {}
                    Event::Closed(address) => watch.forget(&address),
                }
            }
            if watch.shows(now) {
                for (address, workspace) in watch.hidden.drain() {
                    desktop.show(&address, &workspace);
                }
            }
        }
        if watch.is_done(now) {
            return asks.store(false, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Goes on by itself.
    Busy,
    Asks,
    Started,
    Failed,
}

/// Decides when the window may be out of sight.
struct Watch {
    reads_log: bool,
    asked: Option<Duration>,
    over: Option<(Duration, Step)>,
    /// When the window was first put away.
    since: Option<Duration>,
    /// Windows that were put away, and the workspaces they came from.
    hidden: HashMap<String, String>,
}

impl Watch {
    fn new(reads_log: bool) -> Self {
        Self { reads_log, asked: None, over: None, since: None, hidden: HashMap::new() }
    }

    fn step(&mut self, now: Duration, step: Step) {
        self.asked = (step == Step::Asks).then_some(self.asked.unwrap_or(now));
        self.over = matches!(step, Step::Started | Step::Failed).then_some((now, step));
    }

    fn hide(&mut self, now: Duration, address: String, workspace: String) {
        self.since.get_or_insert(now);
        self.hidden.insert(address, workspace);
    }

    fn forget(&mut self, address: &str) {
        self.hidden.remove(address);
    }

    fn asks(&self, now: Duration) -> bool {
        self.asked.is_some_and(|asked| now - asked >= MOMENT)
    }

    /// Whether the window belongs on screen.
    fn shows(&self, now: Duration) -> bool {
        let limit = if self.reads_log { LIMIT } else { BLIND_LIMIT };
        // Once the game was started, the window is only about to close.
        let started = matches!(self.over, Some((_, Step::Started)));
        let failed = matches!(self.over, Some((_, Step::Failed)));
        let long = self.since.is_some_and(|since| now - since >= limit) && !started;
        self.asks(now) || failed || long
    }

    fn is_done(&self, now: Duration) -> bool {
        match self.over {
            Some((_, Step::Failed)) => true,
            Some((at, _)) => now - at >= LINGER,
            None => now >= PATIENCE && self.asked.is_none() && self.hidden.is_empty(),
        }
    }
}

/// What Steam notes about one game while it starts.
struct Log {
    file: File,
    id: String,
    rest: Vec<u8>,
}

impl Log {
    /// Only what is written from now on counts.
    fn open(path: &Path, id: u32) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::End(0)).ok()?;
        Some(Self { file, id: format!("GameAction [AppID {id},"), rest: Vec::new() })
    }

    fn read(&mut self) -> Vec<Step> {
        const MOST: u64 = 1 << 20;
        let _ = (&mut self.file).take(MOST).read_to_end(&mut self.rest);
        // The last line may only be half written.
        let end = self.rest.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
        let lines: Vec<u8> = self.rest.drain(..end).collect();
        if self.rest.len() as u64 > MOST {
            self.rest.clear();
        }
        String::from_utf8_lossy(&lines).lines().filter_map(|line| step(line, &self.id)).collect()
    }
}

fn step(line: &str, id: &str) -> Option<Step> {
    let (_, rest) = line.split_once(id)?;
    let (_, does) = rest.split_once("LaunchApp ")?;
    Some(if does.starts_with("waiting for user response") {
        Step::Asks
    } else if does.starts_with("changed task to Completed") {
        Step::Started
    } else if does.starts_with("failed") || does.starts_with("changed task to Failed") {
        Step::Failed
    } else {
        Step::Busy
    })
}

fn is_popup(title: &str) -> bool {
    let end = title.trim_end();
    let short = end.trim_end_matches(['.', '…']);
    short != end && TITLES.contains(&short.trim_end().to_lowercase().as_str())
}

#[derive(Debug, PartialEq)]
enum Event {
    /// A window of Steam that tells about a start.
    Opened(String),
    Closed(String),
}

fn event(line: &str) -> Option<Event> {
    let (kind, data) = line.split_once(">>")?;
    let opened = |address: &str| is_address(address).then(|| Event::Opened(address.to_owned()));
    match kind {
        "openwindow" => {
            let mut parts = data.splitn(4, ',');
            let (address, _, class, title) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            opened(address).filter(|_| class == "steam" && is_popup(title))
        }
        // Some windows get their name late.
        "windowtitlev2" => {
            data.split_once(',').filter(|(_, title)| is_popup(title)).and_then(|(address, _)| opened(address))
        }
        "closewindow" => is_address(data).then(|| Event::Closed(data.to_owned())),
        _ => None,
    }
}

/// Addresses go into commands, so nothing else may pass for one.
fn is_address(text: &str) -> bool {
    !text.is_empty() && text.len() <= 16 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The same for names of workspaces.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || " _-:.".contains(c))
}

struct Events(BufReader<UnixStream>, Vec<u8>);

impl Events {
    /// Waits a short while. None once Hyprland is gone.
    fn read(&mut self) -> Option<Vec<Event>> {
        let until = Instant::now() + LOOK;
        while Instant::now() < until {
            match self.0.read_until(b'\n', &mut self.1) {
                Ok(0) => return None,
                Ok(_) => {
                    let found = event(String::from_utf8_lossy(&self.1).trim_end());
                    self.1.clear();
                    if let Some(found) = found {
                        return Some(vec![found]);
                    }
                }
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        Some(Vec::new())
    }
}

/// Talks to Hyprland the way `hyprctl` does.
struct Desktop {
    folder: PathBuf,
}

impl Desktop {
    fn find() -> Option<Self> {
        let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let folder = run.join("hypr").join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?);
        folder.join(".socket2.sock").exists().then_some(Self { folder })
    }

    fn listen(&self) -> Option<Events> {
        let stream = UnixStream::connect(self.folder.join(".socket2.sock")).ok()?;
        stream.set_read_timeout(Some(LOOK)).ok()?;
        Some(Events(BufReader::new(stream), Vec::new()))
    }

    fn say(&self, command: &str) -> Option<String> {
        const MOST: u64 = 8 << 20;
        let mut stream = UnixStream::connect(self.folder.join(".socket.sock")).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
        stream.write_all(command.as_bytes()).ok()?;
        let mut answer = Vec::new();
        stream.take(MOST).read_to_end(&mut answer).ok()?;
        String::from_utf8(answer).ok()
    }

    /// The workspace of a window that is really the one from Steam.
    fn home_of(&self, address: &str) -> Option<String> {
        let clients: Value = serde_json::from_str(&self.say("j/clients")?).ok()?;
        let address = format!("0x{address}");
        let window = clients.as_array()?.iter().find(|window| window["address"] == address.as_str())?;
        let real = window["class"] == "steam" && window["floating"] == true && is_popup(window["title"].as_str()?);
        let workspace = window["workspace"]["name"].as_str()?;
        (real && is_plain(workspace) && workspace != HIDDEN).then(|| workspace.to_owned())
    }

    fn hide(&self, address: &str, workspace: &str) -> bool {
        // Hyprland brings the window back by itself, should onlauncher crash in the meantime.
        let back = LIMIT.as_millis() + 3000;
        let home = selector(workspace);
        self.say(&format!(
            "/eval hl.timer(function() local w = hl.get_window('address:0x{address}') \
             if w and w.workspace and w.workspace.name == '{HIDDEN}' then \
             hl.dispatch(hl.dsp.window.move({{ workspace = '{home}', follow = false, window = w }})) end end, \
             {{ timeout = {back}, type = 'oneshot' }})"
        ));
        self.put(address, HIDDEN)
    }

    fn show(&self, address: &str, workspace: &str) {
        self.put(address, &selector(workspace));
        let modern = self.say(&format!("/dispatch hl.dsp.focus({{ window = 'address:0x{address}' }})"));
        if modern.as_deref() != Some("ok") {
            self.say(&format!("/dispatch focuswindow address:0x{address}"));
        }
    }

    /// Moves a window without following it. The second form is for a Hyprland without Lua.
    fn put(&self, address: &str, workspace: &str) -> bool {
        let modern = format!(
            "/dispatch hl.dsp.window.move({{ workspace = '{workspace}', follow = false, window = 'address:0x{address}' }})"
        );
        let classic = format!("/dispatch movetoworkspacesilent {workspace},address:0x{address}");
        [modern, classic].iter().any(|command| self.say(command).as_deref() == Some("ok"))
    }
}

/// How commands name a workspace: numbers as they are, others with a prefix.
fn selector(name: &str) -> String {
    let known = name.starts_with("special") || name.parse::<i32>().is_ok();
    if known { name.to_owned() } else { format!("name:{name}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "GameAction [AppID 620,";

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn reads_what_steam_notes() {
        let line = |app: u32, does: &str| {
            format!("[2026-12-27 01:23:27] GameAction [AppID {app}, ActionID 1] : LaunchApp {does} \"\"")
        };
        assert_eq!(step(&line(620, "waiting for user response to ShowInterstitials"), ID), Some(Step::Asks));
        assert_eq!(step(&line(620, "continues with user response"), ID), Some(Step::Busy));
        assert_eq!(step(&line(620, "changed task to Completed with"), ID), Some(Step::Started));
        assert_eq!(step(&line(620, "failed with AppError_18 with"), ID), Some(Step::Failed));
        assert_eq!(step(&line(62, "failed with"), ID), None);
        assert_eq!(step("GameAction [AppID 620, cut", ID), None);
    }

    #[test]
    fn reads_only_new_and_whole_lines() {
        let path = std::env::temp_dir().join(format!("onlauncher-popup-{}", std::process::id()));
        std::fs::write(&path, "GameAction [AppID 620, ActionID 1] : LaunchApp failed\n").unwrap();
        let mut log = Log::open(&path, 620).unwrap();
        let mut steam = File::options().append(true).open(&path).unwrap();
        assert_eq!(log.read(), []);
        steam.write_all(b"GameAction [AppID 620, ActionID 2] : LaunchApp waiting for ").unwrap();
        assert_eq!(log.read(), []);
        steam.write_all(b"user response to ShowCDKey \"\"\n").unwrap();
        assert_eq!(log.read(), [Step::Asks]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn knows_the_window_in_every_language() {
        for title in ["Launching...", "Wird gestartet\u{a0}…", "Starter …", "Γίνεται εκκίνηση…", "起動中..."]
        {
            assert!(is_popup(title), "{title}");
        }
        for title in ["Steam", "Shutdown", "Launching", "Launching Portal 2", "Cloud Sync...", "", "..."] {
            assert!(!is_popup(title), "{title}");
        }
    }

    #[test]
    fn follows_only_windows_of_steam() {
        let opened = |address: &str| Some(Event::Opened(address.into()));
        assert_eq!(event("openwindow>>5576b948cbb0,1,steam,Launching..."), opened("5576b948cbb0"));
        assert_eq!(event("windowtitlev2>>5576b948cbb0,Launching..."), opened("5576b948cbb0"));
        assert_eq!(event("closewindow>>5576b948cbb0"), Some(Event::Closed("5576b948cbb0".into())));
        assert_eq!(event("openwindow>>5576b948cbb0,1,firefox,Launching..."), None);
        assert_eq!(event("openwindow>>5576b948cbb0,1,steam,Steam"), None);
        assert_eq!(event("openwindow>>x' }) evil(,1,steam,Launching..."), None);
        assert_eq!(event("openwindow>>1"), None);
    }

    #[test]
    fn stays_away_while_steam_answers_itself() {
        let mut watch = Watch::new(true);
        watch.hide(at(0), "a".into(), "1".into());
        watch.step(at(500), Step::Asks);
        assert!(!watch.shows(at(900)));
        watch.step(at(900), Step::Busy);
        watch.step(at(950), Step::Started);
        assert!(!watch.shows(at(20_000)), "it is about to close by itself");
        assert!(!watch.is_done(at(5000)) && watch.is_done(at(11_000)));
    }

    #[test]
    fn comes_back_for_questions_errors_and_long_waits() {
        let mut watch = Watch::new(true);
        watch.hide(at(0), "a".into(), "1".into());
        watch.step(at(1000), Step::Asks);
        assert!(!watch.asks(at(2000)) && watch.asks(at(2200)) && watch.shows(at(2200)));
        watch.step(at(4000), Step::Busy);
        assert!(!watch.shows(at(4000)) && watch.shows(at(15_000)));

        let mut failed = Watch::new(true);
        failed.step(at(10), Step::Failed);
        assert!(failed.shows(at(10)) && failed.is_done(at(10)));

        let mut blind = Watch::new(false);
        blind.hide(at(0), "a".into(), "1".into());
        assert!(!blind.shows(at(3900)) && blind.shows(at(4000)));
    }

    #[test]
    fn names_workspaces_the_way_hyprland_wants() {
        assert_eq!((selector("3"), selector("games")), ("3".into(), "name:games".into()));
        assert!(is_plain("web 2") && !is_plain("a' })") && !is_plain(""));
    }
}
