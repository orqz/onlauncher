//! Makes sure that only one onlauncher runs. Starting it again shows the first one.
use onlauncher_core::data_dir;
use std::{
    fs::{File, OpenOptions},
    hash::{BuildHasher, RandomState},
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    time::Duration,
};

const LOCK: &str = "running.lock";
const PORT: &str = "running.port";
/// The port again, and the key that a message needs. Only this user can read the file, while a port is open to
/// everybody on the computer.
const KEY: &str = "running.key";
const SHOW: &str = "onlauncher: show";
/// Followed by the game to start.
const PLAY: &str = "onlauncher: play ";
/// Far longer than any id.
const LONGEST: u64 = 4096;

/// Held for as long as onlauncher runs. The system releases the lock, even after a crash.
pub struct InstanceLock {
    _lock: Option<File>,
    listener: Option<(TcpListener, String)>,
}

/// The game to start, from `--play` as used by shortcuts.
pub fn wanted() -> Option<String> {
    let mut words = std::env::args().skip_while(|word| word != onlauncher_core::library::PLAY).skip(1);
    words.next().filter(|game| !game.trim().is_empty())
}

/// None when another onlauncher is running. That one was asked to show itself or to start the game.
pub fn claim(game: Option<&str>) -> Option<InstanceLock> {
    claim_in(&data_dir(), game)
}

fn claim_in(dir: &Path, game: Option<&str>) -> Option<InstanceLock> {
    let _ = std::fs::create_dir_all(dir);
    let lock = match File::create(dir.join(LOCK)) {
        Ok(file) => match file.try_lock() {
            Ok(()) => Some(file),
            Err(std::fs::TryLockError::WouldBlock) => {
                notify_first(dir, game);
                return None;
            }
            // Some network drives have no locks. Two copies are better than none.
            Err(_) => None,
        },
        Err(_) => None,
    };
    let listener = lock.as_ref().and_then(|_| listen(dir).ok());
    Some(InstanceLock { _lock: lock, listener })
}

/// Only reachable from this computer.
fn listen(dir: &Path) -> std::io::Result<(TcpListener, String)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let key = random();
    // Written first, so that the key exists as soon as the port is known.
    write_secret(&dir.join(KEY), &format!("{port} {key}"))?;
    std::fs::write(dir.join(PORT), port.to_string())?;
    Ok((listener, key))
}

/// The standard library seeds its hash tables with random numbers from the system, which its results do not reveal.
fn random() -> String {
    let secret = RandomState::new();
    (0..4_u32).map(|part| format!("{:016x}", secret.hash_one(part))).collect()
}

/// Creates a new file each time, since an old one would keep its permissions.
fn write_secret(path: &Path, text: &str) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut how = OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(path)?.write_all(text.as_bytes())
}

fn notify_first(dir: &Path, game: Option<&str>) {
    let words = game.map_or(SHOW.to_owned(), |game| format!("{PLAY}{game}"));
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    // The first one may be starting right now.
    for _ in 0..20 {
        if let Ok(port) = read(PORT).trim().parse::<u16>()
            && let Ok(mut stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        {
            let file = read(KEY);
            // Older versions have no key, and one from another start does not match this port.
            let key = file.split_once(' ').filter(|(known, _)| *known == port.to_string()).map(|(_, key)| key);
            let words = key.map_or(words.clone(), |key| format!("{key}\n{words}"));
            if stream.write_all(words.as_bytes()).is_ok() {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// None for every message that is not from another onlauncher of this user.
fn parse_message(said: &str, key: &str) -> Option<Option<String>> {
    let (theirs, words) = said.split_once('\n')?;
    // Takes the same time for every wrong key.
    let same = theirs.len() == key.len() && theirs.bytes().zip(key.bytes()).fold(0, |all, (a, b)| all | (a ^ b)) == 0;
    match words.strip_prefix(PLAY).filter(|_| same) {
        Some(game) => (!game.trim().is_empty() && said.len() < LONGEST as usize).then(|| Some(game.to_owned())),
        None => (same && words == SHOW).then_some(None),
    }
}

impl InstanceLock {
    /// Calls `show` on its own thread whenever onlauncher is started again, with the requested game.
    pub fn listen(&mut self, show: impl Fn(Option<String>) + Send + 'static) {
        let Some((listener, key)) = self.listener.take() else { return };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut said = String::new();
                if stream.take(LONGEST).read_to_string(&mut said).is_ok()
                    && let Some(game) = parse_message(&said, &key)
                {
                    show(game);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, sync::mpsc};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("onlauncher-single-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_another_onlauncher_is_heard() {
        let parse_message = |said: &str| parse_message(said, "secret");
        assert_eq!(parse_message("secret\nonlauncher: show"), Some(None));
        assert_eq!(parse_message("secret\nonlauncher: play steam:7"), Some(Some("steam:7".into())));
        for said in [
            "",
            "onlauncher: show",
            "onlauncher: play steam:7",
            "\nonlauncher: show",
            "secreT\nonlauncher: play steam:7",
            "secret\nonlauncher: play ",
            "GET / HTTP/1.1\r\n\r\nonlauncher: play steam:7",
            "secret\nonlauncher: show me",
        ] {
            assert_eq!(parse_message(said), None, "{said}");
        }
        assert_eq!(parse_message(&format!("secret\n{PLAY}{}", "x".repeat(LONGEST as usize))), None);
    }

    #[test]
    fn only_a_second_start_reaches_the_first() {
        let dir = folder("two");
        // Left over from an older start, and readable by everybody.
        std::fs::write(dir.join(KEY), "1 old").unwrap();
        let mut lock = claim_in(&dir, None).unwrap();
        let (tx, rx) = mpsc::channel();
        lock.listen(move |game| tx.send(game).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(KEY)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let port: u16 = std::fs::read_to_string(dir.join(PORT)).unwrap().parse().unwrap();
        // Another user knows the port but not the key, and an older onlauncher has no key.
        for said in ["onlauncher: play steam:7", "0000\nonlauncher: play steam:7", SHOW] {
            TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap().write_all(said.as_bytes()).unwrap();
        }
        assert!(claim_in(&dir, Some("steam:8")).is_none());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Some("steam:8".into())));
        assert!(rx.try_recv().is_err());
        // Windows keeps files that are still open.
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_older_onlauncher_is_still_reached() {
        let dir = folder("old");
        let lock = File::create(dir.join(LOCK)).unwrap();
        lock.try_lock().unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        std::fs::write(dir.join(PORT), listener.local_addr().unwrap().port().to_string()).unwrap();
        // From a newer one that ran in between.
        std::fs::write(dir.join(KEY), "1 other").unwrap();
        assert!(claim_in(&dir, Some("steam:7")).is_none(), "no second window");
        let mut said = String::new();
        listener.accept().unwrap().0.read_to_string(&mut said).unwrap();
        assert_eq!(said, "onlauncher: play steam:7");
        // Windows keeps files that are still open.
        let _ = std::fs::remove_dir_all(dir);
    }
}
