//! Trailers from Steam's store, and how ffmpeg is asked to turn them into raw frames.
//!
//! Steam gives each trailer as a list of versions (HLS, H.264 with AAC), each cut into pieces of a few seconds.
use super::{fetch, list, text};
use crate::emulators::host::Host;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Frames per second of the sound that [`Stream::sound`] gives. Each has two 32-bit floats.
pub const SOUND_RATE: u32 = 48_000;
/// Taller ones only cost time.
const TALLEST: u32 = 1080;
const PLAYLIST_LIMIT: u64 = 1 << 20;
const USUAL_RATE: f64 = 30.0;

/// One version of a trailer, ready to be played.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    video: String,
    audio: Option<String>,
    /// Size of the frames that [`Stream::frames`] gives.
    pub width: u32,
    pub height: u32,
    /// Frames per second.
    pub rate: f64,
    pub seconds: f64,
}

/// The ffmpeg program, if it is installed.
pub fn ffmpeg() -> Option<PathBuf> {
    Host::current().which("ffmpeg")
}

/// Finds the version of a trailer that suits a place `height` pixels tall. Blocking.
pub fn trailer(address: &str, height: u32) -> Result<Stream, String> {
    let read = |address: &str| -> Result<String, String> {
        if !is_steam(address) {
            return Err("This trailer is not on Steam's own servers.".into());
        }
        Ok(String::from_utf8_lossy(&fetch(address, PLAYLIST_LIMIT)?).into_owned())
    };
    let strange = || "Steam sent a trailer that can't be read.".to_owned();
    let mut stream = choose(&read(address)?, address, height).ok_or_else(strange)?;
    // ffmpeg reads these again, so what they lead to is checked first.
    stream.seconds = length(&read(&stream.video)?, &stream.video).ok_or_else(strange)?;
    if let Some(audio) = &stream.audio {
        length(&read(audio)?, audio).ok_or_else(strange)?;
    }
    Ok(stream)
}

impl Stream {
    pub fn has_sound(&self) -> bool {
        self.audio.is_some()
    }

    /// Writes the picture to its output at an even rate, as four bytes per pixel.
    pub fn frames(&self, ffmpeg: &Path) -> Command {
        // Large pictures are BT.709, also when they don't say so.
        let filter =
            format!("fps={}:start_time=0,scale={}:{}:in_color_matrix=bt709", self.rate, self.width, self.height);
        let mut command = reader(ffmpeg, &self.video, "h264");
        command.args(["-map", "0:v:0", "-vf", &filter]);
        command.args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
        command
    }

    /// Writes the sound to its output, beginning together with the first frame.
    pub fn sound(&self, ffmpeg: &Path) -> Option<Command> {
        let mut command = reader(ffmpeg, self.audio.as_ref()?, "aac");
        let filter = format!("aresample={SOUND_RATE}:async=1:first_pts=0");
        command.args(["-map", "0:a:0", "-af", &filter]);
        command.args(["-ac", "2", "-f", "f32le", "pipe:1"]);
        Some(command)
    }
}

/// Every limit is on what is read, so they come before the address.
fn reader(ffmpeg: &Path, address: &str, codec: &str) -> Command {
    let mut command = Command::new(ffmpeg);
    command
        .args(["-nostdin", "-loglevel", "quiet"])
        .args(["-protocol_whitelist", "https,tls,tcp"])
        .args(["-format_whitelist", "hls,mov"])
        .args(["-codec_whitelist", codec])
        // In microseconds.
        .args(["-rw_timeout", "10000000"])
        .args(["-threads", "2", "-f", "hls", "-i", address])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The list of versions of the first trailer in Steam's answer, preferring those the store shows first.
pub(super) fn address(app: &Value) -> Option<String> {
    let movies = list(&app["movies"]);
    let known = |movie: &&Value| is_steam(&text(&movie["hls_h264"]));
    let first = movies.iter().filter(|movie| movie["highlight"] == true).find(known);
    first.or_else(|| movies.iter().find(known)).map(|movie| text(&movie["hls_h264"]))
}

/// Whether an address belongs to Steam's own servers and is encrypted.
fn is_steam(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // A name or port in front or behind would need characters that are not allowed here.
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-';
    host.ends_with(".steamstatic.com")
        && host.bytes().all(plain)
        && address.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
}

/// The full address of something named in the playlist at `base`. None if it leads away from Steam.
fn resolve(base: &str, name: &str) -> Option<String> {
    let full = if name.contains("://") {
        name.to_owned()
    } else if name.starts_with('/') || name.contains(':') {
        return None;
    } else {
        let folder = base.split(['?', '#']).next()?.rsplit_once('/')?.0;
        format!("{folder}/{name}")
    };
    is_steam(&full).then_some(full)
}

/// The value of `KEY=value` or `KEY="value"` in a line of a playlist.
fn attribute<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = line.split_once(':')?.1;
    loop {
        let (name, after) = rest.split_once('=')?;
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => after.split_at(after.find(',').unwrap_or(after.len())),
        };
        if name.trim() == key {
            return Some(value);
        }
        rest = next.strip_prefix(',')?;
    }
}

/// The smallest version that fills `height`, or else the largest there is.
fn choose(playlist: &str, base: &str, height: u32) -> Option<Stream> {
    let lines: Vec<&str> = playlist.lines().map(str::trim).collect();
    if lines.first() != Some(&"#EXTM3U") {
        return None;
    }
    let height = height.clamp(2, TALLEST);
    let versions = lines.windows(2).filter_map(|pair| {
        let about = pair[0].strip_prefix("#EXT-X-STREAM-INF").map(|_| pair[0])?;
        let (wide, tall) = attribute(about, "RESOLUTION")?.split_once('x')?;
        let (wide, tall): (u32, u32) = (wide.parse().ok()?, tall.parse().ok()?);
        let sane = (16..=7680).contains(&wide) && (16..=4320).contains(&tall);
        if !sane || !attribute(about, "CODECS").is_none_or(|codecs| codecs.contains("avc1")) {
            return None;
        }
        let rate = attribute(about, "FRAME-RATE").and_then(|rate| rate.parse().ok());
        let rate = rate.filter(|rate: &f64| (1.0..=240.0).contains(rate));
        Some((resolve(base, pair[1])?, wide, tall, rate.unwrap_or(USUAL_RATE).min(60.0)))
    });
    let versions: Vec<_> = versions.collect();
    let enough = versions.iter().filter(|v| v.2 >= height).min_by_key(|v| v.2);
    let (video, wide, tall, rate) = enough.or_else(|| versions.iter().max_by_key(|v| v.2))?.clone();

    // Never larger than it is shown, and never made larger than it is.
    let tall_shown = tall.min(height);
    let wide_shown = (f64::from(wide) * f64::from(tall_shown) / f64::from(tall)).round() as u32;
    let audio = lines
        .iter()
        .filter(|line| line.starts_with("#EXT-X-MEDIA") && attribute(line, "TYPE") == Some("AUDIO"))
        .find_map(|line| resolve(base, attribute(line, "URI")?));
    Some(Stream { video, audio, width: wide_shown.clamp(2, 4096), height: tall_shown, rate, seconds: 0.0 })
}

/// How many seconds the pieces of a playlist last together. None if any of them is not on Steam's servers.
fn length(playlist: &str, base: &str) -> Option<f64> {
    let mut seconds = 0.0;
    let mut lines = playlist.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return None;
    }
    for line in lines {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            seconds += rest.split(',').next()?.parse::<f64>().ok().filter(|s| (0.0..3600.0).contains(s))?;
        } else if !line.starts_with('#') {
            resolve(base, line)?;
        } else if let Some(address) = attribute(line, "URI") {
            resolve(base, address)?;
        }
    }
    (seconds > 0.0).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BASE: &str = "https://video.akamai.steamstatic.com/store_trailers/1/2/abc/3/hls_264_master.m3u8?t=17";
    const FOLDER: &str = "https://video.akamai.steamstatic.com/store_trailers/1/2/abc/3";
    // As Steam sent it in December 2026.
    const MASTER: &str = r#"#EXTM3U
#EXT-X-VERSION:7
#EXT-X-INDEPENDENT-SEGMENTS
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="audio",NAME="Default",AUTOSELECT=YES,DEFAULT=YES,URI="hls_264_4_audio.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=5800000,CODECS="avc1.640029,mp4a.40.2",RESOLUTION=1920x1080,FRAME-RATE=30,AUDIO="audio"
hls_264_0_video.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2600000,CODECS="avc1.640029,mp4a.40.2",RESOLUTION=1280x720,FRAME-RATE=60,AUDIO="audio"
hls_264_1_video.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=1400000,CODECS="avc1.640029,mp4a.40.2",RESOLUTION=854x480,FRAME-RATE=30,AUDIO="audio"
hls_264_2_video.m3u8
"#;

    #[test]
    fn takes_the_first_trailer_the_store_shows() {
        let movie =
            |name: &str, highlight: bool| json!({"hls_h264": format!("{FOLDER}/{name}"), "highlight": highlight});
        let app = json!({"movies": [movie("a", false), movie("b", true), movie("c", true)]});
        assert_eq!(address(&app), Some(format!("{FOLDER}/b")));
        assert_eq!(address(&json!({"movies": [movie("a", false)]})), Some(format!("{FOLDER}/a")));
        // The format before 2025, and nonsense.
        let old = json!({"movies": [{"webm": {"max": "http://cdn.akamai.steamstatic.com/a.webm"}}, 5, null]});
        assert_eq!((address(&old), address(&json!({"movies": 3}))), (None, None));
    }

    #[test]
    fn trusts_only_steam_over_https() {
        assert!(is_steam(BASE));
        for bad in [
            "http://video.akamai.steamstatic.com/a.m3u8",
            "https://steamstatic.com.example.org/a.m3u8",
            "https://evilsteamstatic.com/a",
            "https://user@video.akamai.steamstatic.com/a",
            "https://example.org#.steamstatic.com/a",
            "https://example.org\\.steamstatic.com/a",
            "https://video.akamai.steamstatic.com:81/a",
            "https://video.akamai.steamstatic.com/a b",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!is_steam(bad), "{bad}");
        }
        assert_eq!(resolve(BASE, "x/y.m4s"), Some(format!("{FOLDER}/x/y.m4s")));
        for bad in
            ["https://example.org/a", "file:/etc/passwd", "//example.org/a", "concat:a|b", "http://a.steamstatic.com/a"]
        {
            assert_eq!(resolve(BASE, bad), None, "{bad}");
        }
    }

    #[test]
    fn chooses_a_version_that_fits() {
        let of = |height| choose(MASTER, BASE, height).map(|s| (s.video, s.width, s.height, s.rate)).unwrap();
        assert_eq!(of(1392), (format!("{FOLDER}/hls_264_0_video.m3u8"), 1920, 1080, 30.0));
        assert_eq!(of(1044), (format!("{FOLDER}/hls_264_0_video.m3u8"), 1856, 1044, 30.0));
        assert_eq!(of(700), (format!("{FOLDER}/hls_264_1_video.m3u8"), 1244, 700, 60.0));
        assert_eq!(of(0).2, 2);
        assert_eq!(choose(MASTER, BASE, 900).unwrap().audio, Some(format!("{FOLDER}/hls_264_4_audio.m3u8")));
        assert_eq!(choose("<html>", BASE, 900), None);
        assert_eq!(choose("", BASE, 900), None);
        assert_eq!(choose(&MASTER.replace("hls_264_", "https://example.org/"), BASE, 900), None);
    }

    #[test]
    fn adds_up_the_pieces_and_checks_each() {
        let list = "#EXTM3U\n#EXT-X-MAP:URI=\"init.m4s\"\n#EXTINF:3\na.m4s\n#EXTINF:2.5,\nb.m4s\n#EXT-X-ENDLIST";
        assert_eq!(length(list, BASE), Some(5.5));
        assert_eq!(length(&list.replace("b.m4s", "https://example.org/b.m4s"), BASE), None);
        assert_eq!(length(&list.replace("init.m4s", "file:/etc/passwd"), BASE), None);
        assert_eq!(length(&list.replace("2.5", "NaN"), BASE), None);
        assert_eq!(length("#EXTM3U", BASE), None);
    }

    #[test]
    fn ffmpeg_may_only_read_from_the_web() {
        let stream = choose(MASTER, BASE, 1080).unwrap();
        for command in [stream.frames(Path::new("ffmpeg")), stream.sound(Path::new("ffmpeg")).unwrap()] {
            let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
            let input = args.iter().position(|arg| arg == "-i").unwrap();
            let limit = args.iter().position(|arg| arg == "-protocol_whitelist").unwrap();
            assert!(limit < input && args[limit + 1] == "https,tls,tcp" && args[input + 1].starts_with(FOLDER));
        }
    }

    #[test]
    #[ignore = "asks Steam"]
    fn finds_a_real_trailer() {
        let app = super::super::steam_app(1_245_620).unwrap();
        let stream = trailer(&address(&app).unwrap(), 1392).unwrap();
        assert!(stream.height == 1080 && stream.has_sound() && stream.seconds > 10.0, "{stream:?}");
    }
}
