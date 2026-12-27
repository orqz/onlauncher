//! Records a game and takes pictures of it, with programs that are made for that.
use crate::emulators::host::Host;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long the recorder gets to finish the file.
const FINISH: Duration = Duration::from_secs(20);
/// A recorder that can't start says so within this time.
const START: Duration = Duration::from_millis(1500);

/// What a recording is of.
#[derive(Clone, Debug)]
pub struct Take {
    pub title: String,
    /// Such as "DP-1". None is the first screen.
    pub screen: Option<String>,
    pub microphone: bool,
}

/// A recording that runs. It ends well when this is dropped, and also when onlauncher crashes.
pub struct Recording {
    stop: mpsc::Sender<()>,
    news: mpsc::Receiver<News>,
    begun: Instant,
}

#[derive(Debug, PartialEq)]
pub enum News {
    /// The file is complete.
    Saved(PathBuf),
    /// A sentence for the user.
    Failed(String),
}

/// Where recordings and pictures go.
pub fn folder() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Videos/onlauncher"))
}

/// Whether this PC has what recording takes.
pub fn can_record() -> bool {
    recorder().is_some()
}

fn recorder() -> Option<PathBuf> {
    Host::current().which("gpu-screen-recorder").filter(|_| cfg!(target_os = "linux"))
}

impl Recording {
    /// `wake` is called when there is news. The error is a sentence for the user.
    pub fn start(take: &Take, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let program = recorder().ok_or("Install gpu-screen-recorder to record games.")?;
        let path = free_name(&take.title, "mp4")?;
        let args = arguments(take, &path);
        let (stop, stopped) = mpsc::channel();
        let (tell, news) = mpsc::channel();
        let thread = std::thread::Builder::new().name("recording".into());
        let spawned = thread.spawn(move || {
            let _ = tell.send(run(&program, &args, &path, &stopped));
            wake();
        });
        spawned.map_err(|_| "The recording could not be started.")?;
        Ok(Self { stop, news, begun: Instant::now() })
    }

    pub fn length(&self) -> Duration {
        self.begun.elapsed()
    }

    /// Ends it. The file is there once `news` says so.
    pub fn stop(&self) {
        let _ = self.stop.send(());
    }

    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }
}

fn arguments(take: &Take, path: &Path) -> Vec<std::ffi::OsString> {
    let sound = if take.microphone { "default_output|default_input" } else { "default_output" };
    let screen = take.screen.as_deref().filter(|screen| is_screen(screen)).unwrap_or("screen");
    let mut args: Vec<std::ffi::OsString> =
        ["-w", screen, "-c", "mp4", "-f", "60", "-a", sound, "-v", "no", "-o"].map(Into::into).into();
    args.push(path.into());
    args
}

/// Other words have a meaning of their own to the recorder.
fn is_screen(name: &str) -> bool {
    name.contains('-') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Runs the recorder until it is told to stop. The thread has to outlive the program, see `ask_when_alone`.
fn run(program: &Path, args: &[std::ffi::OsString], path: &Path, stop: &mpsc::Receiver<()>) -> News {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(target_os = "linux")]
    ask_when_alone(&mut command);
    let begun = Instant::now();
    let failed = || News::Failed("The recording could not be started.".into());
    let Ok(mut child) = command.spawn() else { return failed() };
    let ended = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break Some(status);
        }
        // Also when nobody is left to tell it.
        if !matches!(stop.recv_timeout(Duration::from_millis(200)), Err(mpsc::RecvTimeoutError::Timeout)) {
            break finish(&mut child);
        }
    };
    let there = std::fs::metadata(path).is_ok_and(|file| file.len() > 0);
    match ended {
        Some(status) if status.success() && there => News::Saved(path.into()),
        _ if there => News::Failed("The recording ended too early. What there is was kept.".into()),
        _ if begun.elapsed() < START => failed(),
        _ => News::Failed("Nothing was recorded.".into()),
    }
}

/// Asks the recorder to complete the file and close.
fn finish(child: &mut Child) -> Option<ExitStatus> {
    #[cfg(unix)]
    // SAFETY: a plain call. The number is still that of our child, as nobody has waited for it yet.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGINT)
    };
    let begun = Instant::now();
    while begun.elapsed() < FINISH {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // The file is written in a way that keeps it playable even so.
    let _ = child.kill();
    let _ = child.wait();
    None
}

/// The system asks the recorder to finish when the thread that started it is gone, also after a crash.
#[cfg(target_os = "linux")]
fn ask_when_alone(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // Its own group, so stopping onlauncher from a terminal doesn't stop it twice.
    command.process_group(0);
    // SAFETY: only makes system calls that are allowed between fork and exec.
    unsafe {
        command.pre_exec(|| {
            // Started in the background, onlauncher may have been told to ignore this, and would hand that on.
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGINT);
            Ok(())
        });
    }
}

/// Saves what is on the screen right now. Takes a moment, so call it from a worker.
pub fn screenshot(title: &str, screen: Option<&str>) -> Result<PathBuf, String> {
    let host = Host::current();
    let path = free_name(title, "png")?;
    let screen = screen.filter(|screen| is_screen(screen));
    let mut command = if let Some(program) = host.which("grim").filter(|_| cfg!(target_os = "linux")) {
        let mut command = Command::new(program);
        command.args(screen.into_iter().flat_map(|screen| ["-o", screen])).arg(&path);
        command
    } else if let Some(program) = recorder() {
        let mut command = Command::new(program);
        command.args(["-w", screen.unwrap_or("screen"), "-o"]).arg(&path);
        command
    } else {
        return Err("Install grim to take screenshots.".into());
    };
    let status = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    match status.is_ok_and(|status| status.success()) && path.is_file() {
        true => Ok(path),
        false => Err("The screenshot could not be taken.".into()),
    }
}

/// A new file in the folder for recordings, named after the game and the time.
fn free_name(title: &str, ending: &str) -> Result<PathBuf, String> {
    let folder = folder().ok_or("There is no home folder to save this in.")?;
    std::fs::create_dir_all(&folder).map_err(|_| format!("{} can't be written to.", folder.display()))?;
    let base = format!("{} {}", file_name(title), stamp());
    let names = (1..100).map(|count| if count == 1 { base.clone() } else { format!("{base} ({count})") });
    let mut paths = names.map(|name| folder.join(format!("{name}.{ending}")));
    paths.find(|path| !path.exists()).ok_or_else(|| "There is no free name for this file.".into())
}

/// Leaves out what some systems don't allow in names.
pub(crate) fn file_name(title: &str) -> String {
    let kept: String =
        title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let words: Vec<_> = kept.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(80).collect();
    let name = name.trim_matches(['.', ' ', '-']);
    if name.is_empty() { "Game".into() } else { name.into() }
}

#[cfg(unix)]
fn stamp() -> String {
    // SAFETY: both calls only write to the values given here, and a zeroed `tm` is a valid one.
    let time = unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        let mut time: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut time);
        time
    };
    let (year, month) = (time.tm_year + 1900, time.tm_mon + 1);
    format!("{year}-{month:02}-{:02} {:02}-{:02}-{:02}", time.tm_mday, time.tm_hour, time.tm_min, time.tm_sec)
}

#[cfg(not(unix))]
fn stamp() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap_or_default().as_secs().to_string()
}

/// What OBS is doing, as a sentence for the user. OBS itself is never touched.
pub fn obs_note() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    return obs::note();
    #[cfg(not(target_os = "linux"))]
    None
}

#[cfg(target_os = "linux")]
mod obs {
    use std::path::Path;

    pub fn note() -> Option<&'static str> {
        let folders = std::fs::read_dir("/proc").ok()?;
        let named = |folder: &Path| std::fs::read_to_string(folder.join("comm")).is_ok_and(|name| name.trim() == "obs");
        let obs = folders.flatten().map(|folder| folder.path()).find(|folder| named(folder))?;
        let files: Vec<_> = std::fs::read_dir(obs.join("fd")).ok()?.flatten().collect();
        let writes = files.iter().any(|file| {
            let target = std::fs::read_link(file.path()).unwrap_or_default();
            let facts = std::fs::read_to_string(obs.join("fdinfo").join(file.file_name())).unwrap_or_default();
            is_video(&target) && is_written(&facts)
        });
        if writes {
            return Some("OBS is already recording");
        }
        let links =
            files.iter().filter_map(|file| std::fs::read_link(file.path()).ok()?.into_os_string().into_string().ok());
        let sockets: Vec<_> =
            links.filter_map(|link| Some(link.strip_prefix("socket:[")?.strip_suffix(']')?.to_owned())).collect();
        let streams = ["net/tcp", "net/tcp6"]
            .iter()
            .any(|table| std::fs::read_to_string(obs.join(table)).is_ok_and(|table| is_streaming(&table, &sockets)));
        streams.then_some("OBS is streaming")
    }

    /// Whether one of these sockets is connected to a server for streams. Encrypted streams look like any website.
    pub fn is_streaming(table: &str, sockets: &[String]) -> bool {
        const RTMP: &str = ":078F";
        const CONNECTED: &str = "01";
        table.lines().skip(1).any(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            matches!(words[..], [_, _, to, state, _, _, _, _, _, socket, ..]
                if to.ends_with(RTMP) && state == CONNECTED && sockets.iter().any(|ours| ours == socket))
        })
    }

    pub fn is_video(path: &Path) -> bool {
        let ending = path.extension().and_then(|ending| ending.to_str()).unwrap_or_default().to_lowercase();
        ["mkv", "mp4", "mov", "flv", "ts", "webm"].contains(&ending.as_str())
    }

    /// The flags say how a file was opened, in octal. The last two bits are for writing.
    pub fn is_written(facts: &str) -> bool {
        let flags = facts.lines().find_map(|line| line.strip_prefix("flags:"));
        flags.and_then(|flags| u32::from_str_radix(flags.trim(), 8).ok()).is_some_and(|flags| flags & 3 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_files_after_the_game() {
        assert_eq!(file_name("Portal 2"), "Portal 2");
        assert_eq!(file_name("../../etc: \"x\"\n"), "etc x");
        assert_eq!(file_name("..."), "Game");
        assert_eq!(file_name(&"é".repeat(300)).chars().count(), 80);
        assert_eq!(stamp().len(), if cfg!(unix) { 19 } else { stamp().len() });
    }

    #[test]
    fn the_microphone_is_off_unless_asked_for() {
        let mut take = Take { title: "Cake".into(), screen: Some("DP-1".into()), microphone: false };
        let has = |take: &Take, wanted: &str| arguments(take, Path::new("/x.mp4")).iter().any(|arg| arg == wanted);
        assert!(has(&take, "default_output") && has(&take, "DP-1"));
        take.microphone = true;
        assert!(has(&take, "default_output|default_input"));
        // These would ask the user something, or record a camera.
        for odd in ["portal", "/dev/video0", "region"] {
            take.screen = Some(odd.into());
            assert!(!has(&take, odd) && has(&take, "screen"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_recording_ends_with_a_whole_file() {
        let folder = std::env::temp_dir().join(format!("onlauncher-capture-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("film");
        // Completes its file only when it is asked to stop.
        let script = r#"trap 'printf whole > "$0"; exit 0' INT; printf half > "$0"; while :; do sleep 0.05; done"#;
        let args = ["-c".into(), script.into(), path.clone().into_os_string()];
        let (stop, stopped) = mpsc::channel();
        let film = path.clone();
        let thread = std::thread::spawn(move || run(Path::new("/bin/sh"), &args, &film, &stopped));
        std::thread::sleep(Duration::from_millis(400));
        stop.send(()).unwrap();
        assert_eq!(thread.join().unwrap(), News::Saved(path.clone()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "whole");

        let gone = run(Path::new("/bin/false"), &[], &folder.join("nothing"), &mpsc::channel().1);
        assert_eq!(gone, News::Failed("The recording could not be started.".into()));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sees_what_obs_writes() {
        assert!(obs::is_video(Path::new("/home/me/a.MKV")) && !obs::is_video(Path::new("/dev/null")));
        assert!(obs::is_written("pos:\t0\nflags:\t02100001\nmnt_id:\t1") && !obs::is_written("flags:\t0100000"));
        assert!(!obs::is_written(""));
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
             0: 0100007F:E1C2 0200000A:078F 01 00000000:00000000 00:00000000 00000000  1000        0 4242 1 0 20";
        assert!(obs::is_streaming(table, &["4242".into()]));
        assert!(!obs::is_streaming(table, &["1".into()]) && !obs::is_streaming("", &[]));
    }
}
