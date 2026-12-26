//! Shows the current game on the user's own Discord profile.
//!
//! This talks to the Discord app on this PC the documented way
//! (<https://docs.discord.com/developers/topics/rpc>): no sign-in, no token,
//! and nothing about anyone is read.
use crate::model::{Check, Config, Game};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Discord may be started after the game.
const RETRY: Duration = Duration::from_secs(60);
/// Discord ignores changes that come much faster.
const UPDATE_GAP: Duration = Duration::from_secs(4);
const FRAME_LIMIT: u32 = 1 << 20;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const PING: u32 = 3;
const PONG: u32 = 4;

/// Ends with the program, or when dropped.
pub struct RichPresence {
    changes: mpsc::Sender<Option<Value>>,
}

impl RichPresence {
    /// None unless a Discord application id is set.
    pub fn new(config: &Config) -> Option<Self> {
        let id = config.discord_app_id.as_deref()?.trim().to_owned();
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (changes, rx) = mpsc::channel();
        thread::spawn(move || keep_shown(&id, &rx));
        Some(Self { changes })
    }

    /// Call when a game starts. Never blocks.
    pub fn show(&self, game: &Game) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let _ = self.changes.send(Some(activity(game, now.as_secs())));
    }

    /// Call when the game has ended. Never blocks.
    pub fn clear(&self) {
        let _ = self.changes.send(None);
    }
}

fn activity(game: &Game, start: u64) -> Value {
    json!({
        "type": 0,
        // Puts the game's title in the member list instead of "onlauncher".
        "status_display_type": 2,
        "details": fitting(&game.title),
        "state": fitting(&game.platform),
        "timestamps": { "start": start },
    })
}

/// Discord wants 2 to 128 characters.
fn fitting(text: &str) -> String {
    let short: String = text.trim().chars().take(128).collect();
    format!("{short:<2}")
}

fn keep_shown(id: &str, changes: &Receiver<Option<Value>>) {
    let mut wanted: Option<Value> = None;
    let mut connection = None;
    let mut settled = true;
    loop {
        let change = if settled {
            changes.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            changes.recv_timeout(RETRY)
        };
        match change {
            Ok(change) => wanted = changes.try_iter().last().unwrap_or(change),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Discord takes the activity down by itself when the connection ends.
        let Some(activity) = &wanted else {
            connection = None;
            settled = true;
            continue;
        };
        if connection.is_none() {
            connection = connect(id);
        }
        let shown = connection.as_mut().is_some_and(|pipe| set_activity(pipe, activity).is_ok());
        if !shown {
            connection = None;
        }
        settled = shown;
        thread::sleep(UPDATE_GAP);
    }
}

fn connect(id: &str) -> Option<Pipe> {
    pipes().into_iter().find_map(|path| {
        let mut pipe = open(&path).ok()?;
        handshake(&mut pipe, id).ok()?;
        Some(pipe)
    })
}

/// Whether Discord on this computer knows the application id. Blocking.
pub fn check_discord(config: &Config) -> Check {
    let id = config.discord_app_id.as_deref().unwrap_or_default().trim();
    let unknown = || Check::Refused("Discord does not know this application ID.".into());
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return unknown();
    }
    let Some(mut pipe) = pipes().iter().find_map(|path| open(path).ok()) else {
        return Check::Unsure("Discord is not open, so this is not checked yet.".into());
    };
    match handshake(&mut pipe, id) {
        Ok(()) => Check::Works,
        Err(error) if error.to_string() == refused().to_string() => unknown(),
        Err(_) => Check::Unsure("Discord did not answer.".into()),
    }
}

fn handshake(pipe: &mut (impl Read + Write), id: &str) -> io::Result<()> {
    write_frame(pipe, HANDSHAKE, &json!({ "v": 1, "client_id": id }))?;
    let answer = read_answer(pipe)?;
    if answer["evt"] == "READY" { Ok(()) } else { Err(refused()) }
}

fn set_activity(pipe: &mut (impl Read + Write), activity: &Value) -> io::Result<()> {
    let args = json!({ "pid": std::process::id(), "activity": activity });
    write_frame(pipe, FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": "onlauncher" }))?;
    let answer = read_answer(pipe)?;
    if answer["evt"] == "ERROR" { Err(refused()) } else { Ok(()) }
}

fn refused() -> io::Error {
    io::Error::other("Discord refused")
}

// ---- Frames ----

/// Kind and length, both little-endian, then JSON.
fn write_frame(pipe: &mut impl Write, kind: u32, body: &Value) -> io::Result<()> {
    let body = body.to_string();
    let length = u32::try_from(body.len()).map_err(io::Error::other)?;
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend(kind.to_le_bytes());
    frame.extend(length.to_le_bytes());
    frame.extend(body.as_bytes());
    pipe.write_all(&frame)?;
    pipe.flush()
}

fn read_frame(pipe: &mut impl Read) -> io::Result<(u32, Value)> {
    let mut number = || -> io::Result<u32> {
        let mut bytes = [0; 4];
        pipe.read_exact(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    };
    let (kind, length) = (number()?, number()?);
    if length > FRAME_LIMIT {
        return Err(io::Error::other("Too long"));
    }
    let mut body = vec![0; length as usize];
    pipe.read_exact(&mut body)?;
    Ok((kind, serde_json::from_slice(&body)?))
}

fn read_answer(pipe: &mut (impl Read + Write)) -> io::Result<Value> {
    loop {
        match read_frame(pipe)? {
            (FRAME, body) => return Ok(body),
            (PING, body) => write_frame(pipe, PONG, &body)?,
            (PONG, _) => {}
            _ => return Err(refused()),
        }
    }
}

// ---- Finding Discord ----

#[cfg(unix)]
type Pipe = std::os::unix::net::UnixStream;
#[cfg(windows)]
type Pipe = std::fs::File;

#[cfg(unix)]
fn open(path: &std::path::Path) -> io::Result<Pipe> {
    let pipe = Pipe::connect(path)?;
    let patience = Some(Duration::from_secs(10));
    pipe.set_read_timeout(patience)?;
    pipe.set_write_timeout(patience)?;
    Ok(pipe)
}

#[cfg(windows)]
fn open(path: &std::path::Path) -> io::Result<Pipe> {
    std::fs::OpenOptions::new().read(true).write(true).open(path)
}

#[cfg(unix)]
fn pipes() -> Vec<PathBuf> {
    let set = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].into_iter().find_map(std::env::var_os);
    let base = set.map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    // Flatpak and Snap give Discord a folder of its own.
    let folders = ["", "app/com.discordapp.Discord", "snap.discord"];
    numbered(folders.map(|folder| base.join(folder).join("discord-ipc-")))
}

#[cfg(windows)]
fn pipes() -> Vec<PathBuf> {
    numbered([PathBuf::from(r"\\?\pipe\discord-ipc-")])
}

fn numbered<const N: usize>(prefixes: [PathBuf; N]) -> Vec<PathBuf> {
    let with_number = |prefix: &PathBuf, n: u32| {
        let mut path = prefix.clone().into_os_string();
        path.push(n.to_string());
        PathBuf::from(path)
    };
    prefixes.iter().flat_map(|prefix| (0..10).map(move |n| with_number(prefix, n))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LaunchTarget, Source};
    use std::collections::VecDeque;

    /// Answers with what was prepared and keeps what was sent.
    #[derive(Default)]
    struct Fake {
        answers: VecDeque<u8>,
        sent: Vec<u8>,
    }

    impl Fake {
        fn answering(frames: &[(u32, Value)]) -> Self {
            let mut bytes = Vec::new();
            for (kind, body) in frames {
                write_frame(&mut bytes, *kind, body).unwrap();
            }
            Self { answers: bytes.into(), sent: Vec::new() }
        }

        fn sent(&self) -> Vec<(u32, Value)> {
            let mut rest = self.sent.as_slice();
            std::iter::from_fn(|| read_frame(&mut rest).ok()).collect()
        }
    }

    impl Read for Fake {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.answers.read(buffer)
        }
    }

    impl Write for Fake {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.sent.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn game() -> Game {
        Game {
            id: "rom:1".into(),
            title: "X".into(),
            source: Source::Emulated,
            platform: "PlayStation 2".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
        }
    }

    #[test]
    fn frames_look_as_documented() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, HANDSHAKE, &json!({"v": 1})).unwrap();
        assert_eq!(bytes, b"\0\0\0\0\x07\0\0\0{\"v\":1}");
        assert!(read_frame(&mut [1u8, 0, 0, 0, 255, 255, 255, 255].as_slice()).is_err());
        assert!(read_frame(&mut [1u8, 0].as_slice()).is_err());
    }

    #[test]
    fn shows_a_game() {
        let ready = json!({"cmd": "DISPATCH", "evt": "READY"});
        let done = json!({"cmd": "SET_ACTIVITY", "evt": null});
        let mut pipe = Fake::answering(&[(FRAME, ready), (PING, json!({"a": 1})), (FRAME, done)]);
        handshake(&mut pipe, "123").unwrap();
        set_activity(&mut pipe, &activity(&game(), 5)).unwrap();
        let sent = pipe.sent();
        assert_eq!(sent[0], (HANDSHAKE, json!({"v": 1, "client_id": "123"})));
        let shown = &sent[1].1["args"]["activity"];
        // Titles of one letter are too short for Discord.
        assert_eq!((&shown["details"], &shown["state"]), (&json!("X "), &json!("PlayStation 2")));
        assert_eq!(shown["timestamps"]["start"], 5);
        assert_eq!(sent[2], (PONG, json!({"a": 1})));
    }

    #[test]
    fn a_refusal_is_an_error() {
        let error = json!({"evt": "ERROR", "data": {"code": 4000}});
        assert!(set_activity(&mut Fake::answering(&[(FRAME, error)]), &json!({})).is_err());
        assert!(handshake(&mut Fake::answering(&[(2, json!({"code": 4000}))]), "1").is_err());
        assert!(handshake(&mut Fake::default(), "1").is_err());
    }

    #[test]
    fn needs_a_valid_application_id() {
        for id in [None, Some(""), Some("abc")] {
            let config = Config { discord_app_id: id.map(Into::into), ..Config::default() };
            assert!(RichPresence::new(&config).is_none());
        }
    }
}
