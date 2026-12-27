//! The volume of the PC, in the words of `pactl`, which both PipeWire and PulseAudio understand.
use super::tidy;
use serde_json::Value;

/// What `pactl` calls 100%.
const FULL: u64 = 65536;
/// One press.
const STEP: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speakers {
    /// Of the loudest channel. Can be over 100 when it was set so elsewhere.
    pub percent: u32,
    pub muted: bool,
    /// How loud each channel is, in the system's own numbers.
    pub(super) channels: Vec<u64>,
    /// Which of the outputs is in use.
    pub at: usize,
    pub outputs: Vec<Output>,
}

impl Speakers {
    /// One step louder or softer, on whole steps. It never goes over 100, and doesn't pull down what is over already.
    pub fn step(&self, louder: bool) -> u32 {
        if !louder {
            (self.percent.saturating_sub(1) / STEP) * STEP
        } else if self.percent >= 100 {
            self.percent
        } else {
            ((self.percent / STEP + 1) * STEP).min(100)
        }
    }

    pub fn output(&self) -> Option<&Output> {
        self.outputs.get(self.at)
    }

    /// The new number for each channel, so that one that was softer stays so.
    pub(super) fn scaled(&self, percent: u32) -> Vec<u64> {
        let wanted = u64::from(percent) * FULL / 100;
        let loudest = self.channels.iter().copied().max().unwrap_or(0);
        self.channels.iter().map(|now| (now * wanted).checked_div(loudest).unwrap_or(wanted)).collect()
    }
}

/// Reads the list of sinks, and the name of the one in use.
pub fn read(sinks: &[u8], current: &str) -> Option<Speakers> {
    let sinks: Vec<Value> = serde_json::from_slice(sinks).ok()?;
    let known: Vec<(Output, &Value)> = sinks
        .iter()
        .take(32)
        .filter_map(|sink| {
            let id = sink["name"].as_str().filter(|id| is_safe(id))?;
            let name = friendly(sink["description"].as_str().unwrap_or(id));
            Some((Output { id: id.into(), name }, sink))
        })
        .collect();
    let at = known.iter().position(|(output, _)| output.id == current.trim())?;
    let sink = known[at].1;
    let order = sink["channel_map"].as_str().unwrap_or_default().split(',');
    let mut channels: Vec<u64> = order.filter_map(|side| sink["volume"][side.trim()]["value"].as_u64()).collect();
    // Without a map every channel gets the same.
    if channels.is_empty() {
        channels = vec![sink["volume"].as_object()?.values().filter_map(|side| side["value"].as_u64()).max()?];
    }
    let loudest = channels.iter().copied().max()?.min(FULL * 10);
    Some(Speakers {
        percent: ((loudest * 100 + FULL / 2) / FULL) as u32,
        muted: sink["mute"].as_bool().unwrap_or(false),
        channels,
        at,
        outputs: known.into_iter().map(|(output, _)| output).collect(),
    })
}

/// It becomes an argument of a command, where a dash in front would mean something else.
pub fn is_safe(id: &str) -> bool {
    !id.is_empty() && id.len() < 300 && !id.starts_with(['-', '@']) && !id.chars().any(|c| c.is_control() || c == ' ')
}

/// The words people use, without what only a technician needs. A screen is called by its own name.
fn friendly(description: &str) -> String {
    let text = tidy(description);
    if let Some((_, screen)) =
        text.strip_suffix(']').and_then(|text| text.rsplit_once('[')).filter(|(_, s)| !s.is_empty())
    {
        return screen.into();
    }
    let endings = [
        " Analog Stereo",
        " Digital Stereo (HDMI)",
        " Digital Stereo (IEC958)",
        " Digital Stereo",
        " Stereo",
        " Mono",
        " Pro",
    ];
    match endings.iter().find_map(|end| text.strip_suffix(end)) {
        Some(short) if !short.trim().is_empty() => short.trim().into(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINKS: &str = r#"[
        {"name":"usb.headset","description":"PRO X 2 LIGHTSPEED Analog Stereo","mute":false,
         "channel_map":"front-right,front-left",
         "volume":{"front-left":{"value":32768,"value_percent":"50%"},"front-right":{"value":16384}}},
        {"name":"pci.hdmi","description":"GA104 High Definition Audio Controller Digital Stereo (HDMI) [27B3HA2]",
         "mute":true,"volume":{"front-left":{"value":98304},"front-right":{"value":98304}}},
        {"name":"--help","description":"Trouble"}, 7, {}]"#;

    #[test]
    fn reads_what_is_in_use() {
        let speakers = read(SINKS.as_bytes(), "usb.headset\n").unwrap();
        assert_eq!((speakers.percent, speakers.muted, speakers.at), (50, false, 0));
        let names: Vec<_> = speakers.outputs.iter().map(|output| &*output.name).collect();
        assert_eq!(names, ["PRO X 2 LIGHTSPEED", "27B3HA2"]);
        // Right is half as loud as left, and in the order of the map.
        assert_eq!(speakers.scaled(100), [32768, 65536]);
        let screen = read(SINKS.as_bytes(), "pci.hdmi").unwrap();
        assert_eq!((screen.percent, screen.muted), (150, true));
        assert_eq!(read(SINKS.as_bytes(), "gone"), None);
        assert_eq!(read(b"not json", "x"), None);
    }

    #[test]
    fn steps_are_whole_and_stop_at_full() {
        let at = |percent| Speakers { percent, muted: false, channels: vec![], at: 0, outputs: vec![] };
        assert_eq!([0, 52, 55, 97, 100, 138].map(|now| at(now).step(true)), [5, 55, 60, 100, 100, 138]);
        assert_eq!([0, 3, 52, 55, 138].map(|now| at(now).step(false)), [0, 0, 50, 50, 135]);
        let silent = Speakers { channels: vec![0, 0], ..at(0) };
        assert_eq!(silent.scaled(50), [32768, 32768]);
    }

    #[test]
    fn names_are_no_options() {
        assert!(is_safe("alsa_output.usb-Focusrite-00.HiFi__Line1__sink"));
        assert!(!["", "-1", "@DEFAULT_SINK@", "a b", "a\nb"].iter().any(|id| is_safe(id)));
    }
}
