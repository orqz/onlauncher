//! The connection to the Discord app on this PC, as documented on <https://docs.discord.com/developers/topics/rpc>.
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

const FRAME_LIMIT: u32 = 1 << 20;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const PING: u32 = 3;
const PONG: u32 = 4;

pub fn handshake(pipe: &mut (impl Read + Write), id: &str) -> io::Result<()> {
    write_frame(pipe, HANDSHAKE, &json!({ "v": 1, "client_id": id }))?;
    let answer = read_answer(pipe)?;
    if answer["evt"] == "READY" { Ok(()) } else { Err(refused()) }
}

/// What Discord made of the activity, or None when it does not accept it like this.
pub fn set_activity(pipe: &mut (impl Read + Write), activity: &Value) -> io::Result<Option<Value>> {
    // Discord looks for the game itself by its process. This is only about the one that asks.
    let args = json!({ "pid": std::process::id(), "activity": activity });
    write_frame(pipe, FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": "onlauncher" }))?;
    let mut answer = read_answer(pipe)?;
    Ok((answer["evt"] != "ERROR").then(|| answer["data"].take()))
}

pub fn refused() -> io::Error {
    io::Error::other("Discord refused")
}

// ---- Frames ----

/// Kind and length, both little-endian, then JSON.
pub(super) fn write_frame(pipe: &mut impl Write, kind: u32, body: &Value) -> io::Result<()> {
    let body = body.to_string();
    let length = u32::try_from(body.len()).map_err(io::Error::other)?;
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend(kind.to_le_bytes());
    frame.extend(length.to_le_bytes());
    frame.extend(body.as_bytes());
    pipe.write_all(&frame)?;
    pipe.flush()
}

pub(super) fn read_frame(pipe: &mut impl Read) -> io::Result<(u32, Value)> {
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
pub type Pipe = std::os::unix::net::UnixStream;
#[cfg(windows)]
pub type Pipe = std::fs::File;

#[cfg(unix)]
pub fn open(path: &std::path::Path) -> io::Result<Pipe> {
    use std::os::unix::fs::MetadataExt;
    // Everybody on this computer can put something in /tmp.
    // SAFETY: takes nothing and always succeeds.
    if std::fs::metadata(path)?.uid() != unsafe { libc::getuid() } {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let pipe = Pipe::connect(path)?;
    let patience = Some(Duration::from_secs(10));
    pipe.set_read_timeout(patience)?;
    pipe.set_write_timeout(patience)?;
    Ok(pipe)
}

#[cfg(windows)]
pub fn open(path: &std::path::Path) -> io::Result<Pipe> {
    std::fs::OpenOptions::new().read(true).write(true).open(path)
}

/// Where Discord may be listening. Nowhere in tests and screenshots, so that these never end up on a profile.
pub fn places() -> Vec<PathBuf> {
    let made_up = ["ONLAUNCHER_SHOTS", "ONLAUNCHER_GAMES"].iter().any(|name| std::env::var_os(name).is_some());
    if cfg!(any(test, feature = "throwaway-home")) || made_up {
        return Vec::new();
    }
    #[cfg(windows)]
    return numbered(vec![PathBuf::from(r"\\?\pipe\discord-ipc-")]);
    #[cfg(unix)]
    {
        let set = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].into_iter().find_map(std::env::var_os);
        places_in(&set.map_or_else(|| PathBuf::from("/tmp"), PathBuf::from))
    }
}

/// The normal, PTB and Canary versions share one folder and take the next free number.
/// Flatpak and Snap give every program a folder of its own.
#[cfg(unix)]
pub fn places_in(base: &std::path::Path) -> Vec<PathBuf> {
    const FLATPAKS: [&str; 6] = [
        "com.discordapp.Discord",
        "com.discordapp.DiscordPTB",
        "com.discordapp.DiscordCanary",
        "dev.vencord.Vesktop",
        "io.github.equicord.equibop",
        "app.legcord.Legcord",
    ];
    let mut folders = vec![base.to_owned()];
    folders.extend(FLATPAKS.map(|id| base.join("app").join(id)));
    folders.extend(FLATPAKS.map(|id| base.join(".flatpak").join(id).join("xdg-run")));
    folders.extend(["snap.discord", "snap.discord-ptb", "snap.discord-canary"].map(|name| base.join(name)));
    numbered(folders.into_iter().map(|folder| folder.join("discord-ipc-")).collect())
}

fn numbered(prefixes: Vec<PathBuf>) -> Vec<PathBuf> {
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

    /// Answers with what was prepared and keeps what was sent.
    #[derive(Default)]
    struct Fake {
        answers: std::collections::VecDeque<u8>,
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

    #[test]
    fn frames_look_as_documented() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, HANDSHAKE, &json!({"v": 1})).unwrap();
        assert_eq!(bytes, b"\0\0\0\0\x07\0\0\0{\"v\":1}");
        assert!(read_frame(&mut [1u8, 0, 0, 0, 255, 255, 255, 255].as_slice()).is_err());
        assert!(read_frame(&mut [1u8, 0].as_slice()).is_err());
        assert!(read_frame(&mut [1u8, 0, 0, 0, 2, 0, 0, 0, b'{', b'x'].as_slice()).is_err());
    }

    #[test]
    fn talks_to_discord() {
        let ready = json!({"cmd": "DISPATCH", "evt": "READY"});
        let done = json!({"cmd": "SET_ACTIVITY", "evt": null, "data": {"name": "X"}});
        let mut pipe = Fake::answering(&[(FRAME, ready), (PING, json!({"a": 1})), (FRAME, done)]);
        handshake(&mut pipe, "123").unwrap();
        assert_eq!(set_activity(&mut pipe, &json!({"name": "X"})).unwrap(), Some(json!({"name": "X"})));
        let sent = pipe.sent();
        assert_eq!(sent[0], (HANDSHAKE, json!({"v": 1, "client_id": "123"})));
        assert_eq!(sent[1].1["args"]["activity"], json!({"name": "X"}));
        assert_eq!(sent[2], (PONG, json!({"a": 1})));
    }

    #[test]
    fn a_refusal_is_not_a_lost_connection() {
        let error = json!({"evt": "ERROR", "data": {"code": 4000}});
        assert_eq!(set_activity(&mut Fake::answering(&[(FRAME, error)]), &json!({})).unwrap(), None);
        assert!(set_activity(&mut Fake::default(), &json!({})).is_err());
        assert!(handshake(&mut Fake::answering(&[(2, json!({"code": 4000}))]), "1").is_err());
        assert!(handshake(&mut Fake::default(), "1").is_err());
    }

    #[test]
    fn tests_cannot_reach_discord() {
        assert!(places().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn looks_where_discord_listens() {
        let places = places_in(std::path::Path::new("/run/user/1"));
        for place in [
            "discord-ipc-0",
            "discord-ipc-9",
            "app/com.discordapp.Discord/discord-ipc-0",
            "app/com.discordapp.DiscordCanary/discord-ipc-1",
            ".flatpak/dev.vencord.Vesktop/xdg-run/discord-ipc-0",
            "snap.discord/discord-ipc-0",
        ] {
            assert!(places.contains(&PathBuf::from("/run/user/1").join(place)), "{place}");
        }
    }
}
