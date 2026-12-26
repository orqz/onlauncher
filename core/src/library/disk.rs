//! How much room games take, and how much is left on the drives they are on.
//!
//! Steam counts for itself. Everything else is measured one game at a time on a thread that steps
//! aside for anything else, and remembered for a month.
use super::{roms, stores};
use crate::meta::{cache_dir, write_atomic};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FRESH: u64 = 30 * 24 * 60 * 60;
/// Files looked at before taking a breath.
const STEP: usize = 200;
const LONGEST_BREATH: Duration = Duration::from_millis(250);
/// The drive the system is on.
pub const MAIN: &str = "Main drive";

#[derive(Clone, Debug, Default)]
pub struct Sizes {
    /// By game id.
    steam: HashMap<String, u64>,
    /// By what was measured.
    measured: BTreeMap<PathBuf, Measured>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Measured {
    bytes: u64,
    /// Unix seconds.
    at: u64,
}

/// The file or folder that belongs to this game alone. None for programs added by hand, whose folder can
/// be anything, such as the one with all downloads.
fn own_place(game: &Game) -> Option<PathBuf> {
    let place = match (&game.launch, game.source) {
        (LaunchTarget::Rom { path, .. }, _) => Some(roms::whole(path).to_owned()),
        (LaunchTarget::Exe { path, .. }, Source::Local) => {
            path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("appimage")).then(|| path.clone())
        }
        _ => game.install_dir.clone().filter(|dir| dir.components().count() > 2),
    };
    // Others could not be saved.
    place.filter(|path| path.to_str().is_some())
}

/// Where the game is, to tell which drive that is.
pub(super) fn place(game: &Game) -> Option<&Path> {
    let path = match &game.launch {
        LaunchTarget::Rom { path, .. } => Some(path.as_path()),
        LaunchTarget::Exe { path, .. } => game.install_dir.as_deref().or(Some(path)),
        LaunchTarget::Uri(_) => game.install_dir.as_deref(),
    };
    path.filter(|path| path.is_absolute())
}

impl Sizes {
    /// What is known without measuring anything.
    pub fn load() -> Self {
        let bytes = std::fs::read(file()).unwrap_or_default();
        Self { steam: stores::steam_sizes(), measured: serde_json::from_slice(&bytes).unwrap_or_default() }
    }

    pub fn of(&self, game: &Game) -> Option<u64> {
        let measured = || Some(self.measured.get(&own_place(game)?)?.bytes);
        self.steam.get(&game.id).copied().or_else(measured).filter(|bytes| *bytes > 0)
    }

    /// Measures the next game whose size is not known or old, and returns its id. None once all are done, or
    /// when `wanted` says no, which is asked again and again. Call it from a thread that is [`quiet`].
    pub fn measure_next(&mut self, games: &[Game], now: u64, wanted: &dyn Fn() -> bool) -> Option<String> {
        let due = |measured: &Measured| now.saturating_sub(measured.at) >= FRESH;
        let (game, path) = games.iter().filter(|game| !self.steam.contains_key(&game.id)).find_map(|game| {
            let path = own_place(game)?;
            self.measured.get(&path).is_none_or(due).then_some((game, path))
        })?;
        // A drive that is not connected leaves the old number, and is not tried again and again.
        let bytes = if path.exists() {
            Some(walk(&path, &mut Pace::new(wanted))?)
        } else {
            self.measured.get(&path).map(|known| known.bytes)
        };
        self.measured.insert(path, Measured { bytes: bytes.unwrap_or(0), at: now });
        if let Ok(json) = serde_json::to_vec(&self.measured) {
            let _ = write_atomic(&file(), &json);
        }
        Some(game.id.clone())
    }

    /// Forgets the sizes of what is not in the library any more.
    pub fn keep(&mut self, games: &[Game]) {
        let places: std::collections::HashSet<PathBuf> = games.iter().filter_map(own_place).collect();
        self.measured.retain(|path, _| places.contains(path));
    }
}

fn file() -> PathBuf {
    cache_dir().join("sizes.json")
}

/// Rests three times as long as it works.
struct Pace<'a> {
    wanted: &'a dyn Fn() -> bool,
    steps: usize,
    since: Instant,
}

impl<'a> Pace<'a> {
    fn new(wanted: &'a dyn Fn() -> bool) -> Self {
        Self { wanted, steps: 0, since: Instant::now() }
    }

    fn go_on(&mut self) -> bool {
        self.steps += 1;
        if self.steps.is_multiple_of(STEP) {
            std::thread::sleep((self.since.elapsed() * 3).min(LONGEST_BREATH));
            self.since = Instant::now();
        }
        self.steps % STEP != 1 || (self.wanted)()
    }
}

/// Links are not followed, so nothing outside is counted and loops cannot happen.
fn walk(path: &Path, pace: &mut Pace) -> Option<u64> {
    let mut total = 0u64;
    let mut open = vec![path.to_owned()];
    // The game itself may be a link to another drive.
    let first = path.metadata().ok()?;
    if first.is_file() {
        let size = |path: PathBuf| path.metadata().map_or(0, |about| about.len());
        let parts: u64 = roms::listed_files(path).into_iter().map(size).sum();
        return pace.go_on().then_some(first.len().saturating_add(parts));
    }
    while let Some(dir) = open.pop() {
        for entry in dir.read_dir().into_iter().flatten().flatten() {
            if !pace.go_on() {
                return None;
            }
            let Ok(about) = entry.metadata() else {
                continue;
            };
            if about.is_dir() {
                open.push(entry.path());
            } else if about.is_file() {
                total = total.saturating_add(about.len());
            }
        }
    }
    Some(total)
}

/// Gives this thread the lowest priority there is, for the processor and for the disk.
pub fn quiet() {
    system::quiet();
}

// ---- Drives ----

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub name: String,
    /// Bytes.
    pub total: u64,
    pub free: u64,
    /// Taken by games whose size is known.
    pub games: u64,
    pub count: usize,
}

/// The drives that hold games, fullest with games first. Blocking.
pub fn drives(games: &[Game], sizes: &Sizes) -> Vec<Drive> {
    let mut names = Drives::default();
    let mut found: BTreeMap<String, Drive> = BTreeMap::new();
    for game in games {
        let Some(path) = place(game) else { continue };
        let Some(name) = names.name_of(path) else {
            continue;
        };
        if !found.contains_key(&name) {
            let Some((total, free)) = system::space(path) else {
                continue;
            };
            found.insert(name.clone(), Drive { name: name.clone(), total, free, games: 0, count: 0 });
        }
        if let Some(drive) = found.get_mut(&name) {
            drive.count += 1;
            drive.games = drive.games.saturating_add(sizes.of(game).unwrap_or(0));
        }
    }
    let mut drives: Vec<_> = found.into_values().collect();
    drives.sort_by_key(|drive| std::cmp::Reverse((drive.games, drive.count)));
    drives
}

/// Which drive a path is on. Reads the list of drives once.
#[derive(Default)]
pub(super) struct Drives(Option<Vec<Mount>>);

#[derive(Clone, Debug, PartialEq)]
struct Mount {
    at: PathBuf,
    /// The same for all folders that share a drive, as the parts of a Btrfs drive do.
    device: String,
}

impl Drives {
    /// None for what is not there, as on a drive that is not connected.
    pub fn name_of(&mut self, path: &Path) -> Option<String> {
        if !path.exists() {
            return None;
        }
        let mounts = self
            .0
            .get_or_insert_with(|| parse_mounts(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default()));
        drive_name(path, mounts)
    }
}

fn drive_name(path: &Path, mounts: &[Mount]) -> Option<String> {
    use std::path::{Component, Prefix};
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        return Some(match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                format!("{}:", char::from(letter))
            }
            _ => "Network".into(),
        });
    }
    let last = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned());
    if mounts.is_empty() {
        // Where macOS shows every other drive.
        let volume = path.strip_prefix("/Volumes").ok().and_then(|rest| rest.iter().next());
        return Some(volume.map_or(MAIN.into(), |name| name.to_string_lossy().into_owned()));
    }
    let mount =
        mounts.iter().filter(|mount| path.starts_with(&mount.at)).max_by_key(|mount| mount.at.as_os_str().len())?;
    let main = mounts.iter().any(|other| other.at == Path::new("/") && other.device == mount.device);
    // A home folder on a drive of its own is still what people think of as this computer.
    let home =
        mount.at.starts_with("/home") && !mount.at.starts_with("/home/linuxbrew") && mount.at.components().count() <= 3;
    if main || home { Some(MAIN.into()) } else { last(&mount.at) }
}

/// See `man 5 proc_pid_mountinfo`.
fn parse_mounts(text: &str) -> Vec<Mount> {
    let mount = |line: &str| {
        let (own, shared) = line.split_once(" - ")?;
        let own: Vec<_> = own.split(' ').collect();
        let source = shared.split(' ').nth(1)?;
        let device = if source.starts_with("/dev/") { source } else { own.get(2)? };
        Some(Mount { at: unescape(own.get(4)?).into(), device: device.to_owned() })
    };
    text.lines().filter_map(mount).collect()
}

/// Spaces and the like are written as `\040`.
fn unescape(text: &str) -> String {
    let mut parts = text.split('\\');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.get(..3).and_then(|code| u8::from_str_radix(code, 8).ok()) {
            Some(byte) => {
                bytes.push(byte);
                bytes.extend(&part.as_bytes()[3..]);
            }
            None => {
                bytes.push(b'\\');
                bytes.extend(part.as_bytes());
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(unix)]
mod system {
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    pub fn quiet() {
        #[cfg(target_os = "linux")]
        // SAFETY: both calls take plain numbers. On Linux 0 stands for this thread alone.
        unsafe {
            const THIS_THREAD: libc::c_int = 1;
            const IDLE: libc::c_int = 3 << 13;
            libc::syscall(libc::SYS_ioprio_set, THIS_THREAD, 0, IDLE);
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
        }
    }

    /// All and free bytes of the drive that holds `path`.
    #[allow(clippy::unnecessary_cast, reason = "the types differ between systems")]
    pub fn space(path: &Path) -> Option<(u64, u64)> {
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: `path` ends with a zero, and the call only writes to `about`, for which zeroes are valid.
        let about = unsafe {
            let mut about: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(path.as_ptr(), &mut about) == 0).then_some(about)?
        };
        let block = about.f_frsize as u64;
        Some(((about.f_blocks as u64).checked_mul(block)?, (about.f_bavail as u64).checked_mul(block)?))
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
        fn GetDiskFreeSpaceExW(path: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }

    pub fn quiet() {
        const THREAD_MODE_BACKGROUND_BEGIN: i32 = 0x0001_0000;
        // SAFETY: the handle always stands for this thread and needs no closing.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    }

    /// All and free bytes of the drive that holds `path`.
    pub fn space(path: &Path) -> Option<(u64, u64)> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let (mut free, mut total) = (0, 0);
        // SAFETY: `path` ends with a zero, and the last pointer may be null.
        let known = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
        (known != 0).then_some((total, free))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;
    use crate::history::tests::game;

    fn at(id: &str, dir: &Path) -> Game {
        Game { source: Source::Epic, install_dir: Some(dir.to_owned()), ..game(id) }
    }

    #[test]
    fn measures_every_game_once() {
        let dir = TempDir::new("sizes");
        dir.file("cake/data/one", &[0; 700]);
        dir.file("cake/two", &[0; 300]);
        dir.file("pie/three", &[0; 5]);
        let sheet = dir.file("disc.cue", b"FILE \"disc.bin\" BINARY");
        dir.file("disc.bin", &[0; 100]);
        assert_eq!(walk(&sheet, &mut Pace::new(&|| true)), Some(122));
        let games = [
            at("cake", &dir.0.join("cake")),
            at("pie", &dir.0.join("pie")),
            at("gone", &dir.0.join("gone")),
            game("none"),
        ];
        let mut sizes = Sizes::default();
        assert_eq!(sizes.measure_next(&games, 100, &|| false), None);
        assert_eq!(sizes.of(&games[0]), None);
        let mut measured = vec![];
        while let Some(id) = sizes.measure_next(&games, 100, &|| true) {
            measured.push(id);
        }
        assert_eq!(measured, ["cake", "pie", "gone"]);
        assert_eq!(games.iter().map(|game| sizes.of(game)).collect::<Vec<_>>(), [Some(1000), Some(5), None, None]);
        assert_eq!(sizes.measure_next(&games, 100 + FRESH, &|| true), Some("cake".into()));
        sizes.keep(&games[1..2]);
        assert_eq!((sizes.of(&games[0]), sizes.of(&games[1])), (None, Some(5)));
        sizes.steam.insert("cake".into(), 9);
        assert_eq!(sizes.of(&games[0]), Some(9));
    }

    #[cfg(unix)]
    #[test]
    fn stays_inside_the_folder() {
        let dir = TempDir::new("sizes-links");
        dir.file("cake/one", &[0; 10]);
        dir.file("outside", &[0; 10_000]);
        std::os::unix::fs::symlink(&dir.0, dir.0.join("cake/loop")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("outside"), dir.0.join("cake/file")).unwrap();
        assert_eq!(walk(&dir.0.join("cake"), &mut Pace::new(&|| true)), Some(10));
    }

    #[test]
    fn a_folder_of_downloads_is_no_game() {
        let mut own = at("a", Path::new("/home/me/Downloads"));
        own.source = Source::Local;
        own.launch = LaunchTarget::Exe { path: "/home/me/Downloads/cake.exe".into(), args: vec![] };
        assert_eq!(own_place(&own), None);
        assert_eq!(place(&own), Some(Path::new("/home/me/Downloads")));
        own.launch = LaunchTarget::Exe { path: "/home/me/Downloads/cake.AppImage".into(), args: vec![] };
        assert_eq!(own_place(&own), Some("/home/me/Downloads/cake.AppImage".into()));
    }

    #[test]
    fn names_drives() {
        let mounts = parse_mounts(
            "22 1 0:20 /@ / rw shared:1 - btrfs /dev/sda2 rw,subvol=/@\n\
             23 22 0:20 /@home /home rw - btrfs /dev/sda2 rw\n\
             24 22 8:17 / /run/media/me/My\\040Games rw - ext4 /dev/sdb1 rw\n\
             25 22 0:50 / /mnt/nas rw - nfs nas:/games rw\n\
             nonsense",
        );
        let name = |path: &str| drive_name(Path::new(path), &mounts);
        assert_eq!(name("/home/me/games").as_deref(), Some(MAIN));
        assert_eq!(name("/opt/cake").as_deref(), Some(MAIN));
        assert_eq!(name("/run/media/me/My Games/cake").as_deref(), Some("My Games"));
        assert_eq!(name("/mnt/nas/cake").as_deref(), Some("nas"));
        assert_eq!(drive_name(Path::new("/Volumes/Big/cake"), &[]).as_deref(), Some("Big"));
        assert_eq!(drive_name(Path::new("/Applications"), &[]).as_deref(), Some(MAIN));
    }

    #[test]
    fn adds_up_drives() {
        let dir = TempDir::new("drives");
        dir.file("cake/one", &[0; 10]);
        let games = [at("a", &dir.0.join("cake")), at("b", &dir.0.join("gone")), game("c")];
        let mut sizes = Sizes::default();
        sizes.measure_next(&games, 1, &|| true);
        let drives = drives(&games, &sizes);
        assert_eq!((drives.len(), drives[0].count, drives[0].games), (1, 1, 10));
        assert!(drives[0].total >= drives[0].free && drives[0].total > 0);
    }

    #[test]
    fn a_quiet_thread_still_works() {
        let answer = std::thread::spawn(|| {
            quiet();
            7
        });
        assert_eq!(answer.join().unwrap(), 7);
    }
}
