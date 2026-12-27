//! The music player that is running, through MPRIS, which nearly every player and browser on Linux speaks.
use super::tidy;
use serde_json::Value;
use std::path::PathBuf;

const PREFIX: &str = "org.mpris.MediaPlayer2.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Previous,
    /// Pauses, or goes on.
    Pause,
    Next,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Song {
    /// How the player is called on the bus.
    pub player: String,
    pub title: String,
    pub artist: String,
    pub picture: Option<Picture>,
    pub playing: bool,
    pub can_go_back: bool,
    pub can_go_on: bool,
}

/// Bytes on disk for pictures of songs.
const SLEEVES: u64 = 30 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picture {
    File(PathBuf),
    /// Always https.
    Web(String),
}

/// The picture of a song as a file, downloaded if it has to be. Blocking.
pub fn sleeve(picture: &Picture) -> Option<PathBuf> {
    match picture {
        Picture::File(path) => path.is_file().then(|| path.clone()),
        Picture::Web(address) => {
            let dir = crate::meta::cache_dir().join("music");
            crate::meta::prune(&dir, SLEEVES);
            crate::meta::download_to(&dir, &[vec![address.clone()]]).pop()?
        }
    }
}

/// The players among all names on the bus.
pub fn players(names: &[u8]) -> Vec<String> {
    let names: Value = serde_json::from_slice(names).unwrap_or_default();
    let names = names["data"][0].as_array().into_iter().flatten().filter_map(Value::as_str);
    // It only repeats what the others say.
    names.filter(|name| is_player(name) && !name.ends_with(".playerctld")).take(8).map(String::from).collect()
}

/// It becomes an argument of a command.
pub fn is_player(name: &str) -> bool {
    let own = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    name.len() < 256 && name.strip_prefix(PREFIX).is_some_and(|rest| !rest.is_empty() && rest.chars().all(own))
}

/// What one player says about itself. None when it has nothing on.
pub fn read(player: &str, properties: &[u8]) -> Option<Song> {
    let answer: Value = serde_json::from_slice(properties).ok()?;
    let all = &answer["data"][0];
    let status = all["PlaybackStatus"]["data"].as_str().filter(|status| *status != "Stopped")?;
    let track = &all["Metadata"]["data"];
    let title = tidy(track["xesam:title"]["data"].as_str().unwrap_or_default());
    if title.is_empty() {
        return None;
    }
    let artists = track["xesam:artist"]["data"].as_array().into_iter().flatten().filter_map(Value::as_str).take(4);
    let can = |what: &str| all[what]["data"].as_bool().unwrap_or(false);
    Some(Song {
        player: player.into(),
        title,
        artist: tidy(&artists.collect::<Vec<_>>().join(", ")),
        picture: track["mpris:artUrl"]["data"].as_str().and_then(picture),
        playing: status == "Playing",
        can_go_back: can("CanGoPrevious"),
        can_go_on: can("CanGoNext"),
    })
}

/// One that plays comes before one that is paused, and the one shown before stays if it can.
pub fn pick(songs: Vec<Song>, before: Option<&str>) -> Option<Song> {
    songs.into_iter().max_by_key(|song| (song.playing, Some(&*song.player) == before))
}

fn picture(address: &str) -> Option<Picture> {
    if address.len() > 2000 {
        return None;
    }
    if address.starts_with("https://") {
        return Some(Picture::Web(address.into()));
    }
    let path = PathBuf::from(decode(address.strip_prefix("file://")?)?);
    path.is_absolute().then_some(Picture::File(path))
}

fn decode(text: &str) -> Option<String> {
    let mut bytes = vec![];
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        rest = after;
        if first != b'%' {
            bytes.push(first);
            continue;
        }
        let digits = std::str::from_utf8(rest.get(..2)?).ok()?;
        bytes.push(u8::from_str_radix(digits, 16).ok()?);
        rest = &rest[2..];
    }
    String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_players_on_the_bus() {
        let names = br#"{"type":"as","data":[["org.freedesktop.DBus",":1.7","org.mpris.MediaPlayer2.spotify",
            "org.mpris.MediaPlayer2.firefox.instance_1_23","org.mpris.MediaPlayer2.playerctld",
            "org.mpris.MediaPlayer2.a b","org.mpris.MediaPlayer2."]]}"#;
        assert_eq!(players(names), ["org.mpris.MediaPlayer2.spotify", "org.mpris.MediaPlayer2.firefox.instance_1_23"]);
        assert!(players(b"[]").is_empty() && players(b"\xff").is_empty());
    }

    fn song(status: &str, art: &str) -> Option<Song> {
        let text = format!(
            r#"{{"type":"a{{sv}}","data":[{{"PlaybackStatus":{{"type":"s","data":"{status}"}},
            "CanGoNext":{{"type":"b","data":true}},
            "Metadata":{{"type":"a{{sv}}","data":{{"xesam:title":{{"type":"s","data":"Midnight Drive"}},
            "xesam:artist":{{"type":"as","data":["Kite Club","Someone"]}},
            "mpris:artUrl":{{"type":"s","data":"{art}"}}}}}}}}]}}"#
        );
        read("p", text.as_bytes())
    }

    #[test]
    fn reads_the_song() {
        let playing = song("Playing", "file:///tmp/a%20b.png").unwrap();
        assert_eq!((&*playing.title, &*playing.artist), ("Midnight Drive", "Kite Club, Someone"));
        assert_eq!(playing.picture, Some(Picture::File("/tmp/a b.png".into())));
        assert!(playing.playing && playing.can_go_on && !playing.can_go_back);
        assert_eq!(song("Stopped", ""), None);
        assert_eq!(read("p", br#"{"data":[{"PlaybackStatus":{"data":"Playing"}}]}"#), None);
        assert_eq!(read("p", b"{"), None);
    }

    #[test]
    fn pictures_come_from_safe_places() {
        assert_eq!(picture("https://i.example/x"), Some(Picture::Web("https://i.example/x".into())));
        for address in ["http://i.example/x", "file://relative", "file:///a%2", "file:///a%zz", "file:///%00", "data:x"]
        {
            assert_eq!(picture(address), None, "{address}");
        }
    }

    #[test]
    fn what_plays_comes_first() {
        let song = |player: &str, playing| Song { player: player.into(), playing, ..Song::default() };
        let songs = vec![song("a", false), song("b", true), song("c", true)];
        assert_eq!(pick(songs.clone(), Some("a")).unwrap().player, "c");
        assert_eq!(pick(songs.clone(), Some("b")).unwrap().player, "b");
        assert_eq!(pick(vec![], None), None);
    }
}
