//! How onlauncher feels to use.
use crate::pad::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Comfort {
    /// Confirm and back change places on the controller.
    pub swap: bool,
    /// Buttons that were given another job, by [`crate::pad::assign`].
    pub buttons: BTreeMap<Place, Place>,
    pub rumble: bool,
    /// Recordings of games have the voice of the user in them.
    pub microphone: bool,
    pub clock: Clock,
    /// Minutes without input until the art takes over. 0 is never.
    pub screensaver: u32,
    /// Darker art late in the evening.
    pub dim_at_night: bool,
    pub contrast: bool,
    /// Steps above the usual size of small words, up to [`Comfort::SIZES`].
    pub text_size: u32,
    pub language: Language,
    pub start: Start,
    /// In a window instead of the whole screen.
    pub windowed: bool,
    /// The name of a monitor. None is the main one.
    pub monitor: Option<String>,
    /// Frames a second at most. 0 is what the screen can show.
    pub frames: u32,
    /// Less work for a slow graphics card.
    pub light: bool,
    /// The buttons that open the kid lock, and whether it is on.
    pub lock: Vec<Place>,
    pub locked: bool,
    /// The first start was gone through or skipped.
    pub welcomed: bool,
}

impl Default for Comfort {
    fn default() -> Self {
        Self {
            swap: false,
            buttons: BTreeMap::new(),
            rumble: true,
            microphone: false,
            clock: Clock::Automatic,
            screensaver: 5,
            dim_at_night: false,
            contrast: false,
            text_size: 0,
            language: Language::Automatic,
            start: Start::Home,
            windowed: false,
            monitor: None,
            frames: 0,
            light: false,
            lock: vec![],
            locked: false,
            welcomed: false,
        }
    }
}

impl Comfort {
    pub const MINUTES: [u32; 4] = [0, 5, 10, 30];
    pub const SIZES: [u32; 3] = [0, 1, 2];
    pub const FRAMES: [u32; 4] = [0, 120, 60, 30];
}

/// The language of the interface. A name from a newer version counts as automatic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String")]
pub enum Language {
    #[default]
    Automatic,
    English,
    Dutch,
    German,
    French,
    Spanish,
    Greek,
}

impl From<String> for Language {
    fn from(name: String) -> Self {
        Self::ALL.into_iter().find(|language| format!("{language:?}") == name).unwrap_or_default()
    }
}

impl Language {
    /// In the order of the tables with texts.
    pub const ALL: [Language; 6] =
        [Language::English, Language::Dutch, Language::German, Language::French, Language::Spanish, Language::Greek];

    /// What it calls itself, so that everybody can find their own.
    pub fn name(self) -> &'static str {
        match self {
            Language::Automatic => "Automatic",
            Language::English => "English",
            Language::Dutch => "Nederlands",
            Language::German => "Deutsch",
            Language::French => "Français",
            Language::Spanish => "Español",
            Language::Greek => "Ελληνικά",
        }
    }

    pub fn column(self) -> usize {
        (self as usize).saturating_sub(1)
    }

    /// The language of the system instead of "automatic". None when there are no texts in it.
    pub fn or_system(self) -> Option<Self> {
        match self {
            Language::Automatic => of_locale(&system_locale()?),
            chosen => Some(chosen),
        }
    }
}

/// Reads "nl_NL.UTF-8" as well as "de-AT".
fn of_locale(locale: &str) -> Option<Language> {
    let code = locale.split(['_', '-', '.', '@', ':']).next()?.to_ascii_lowercase();
    let codes = ["en", "nl", "de", "fr", "es", "el"];
    codes.iter().position(|known| *known == code).map(|at| Language::ALL[at])
}

#[cfg(windows)]
fn system_locale() -> Option<String> {
    let key = windows_registry::CURRENT_USER.open(r"Control Panel\International").ok()?;
    key.get_string("LocaleName").ok()
}

#[cfg(target_os = "macos")]
fn system_locale() -> Option<String> {
    let command = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLocale"]).output().ok()?;
    String::from_utf8(command.stdout).ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn system_locale() -> Option<String> {
    // The first one set is the one in force.
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}

/// The screen that onlauncher opens with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    #[default]
    Home,
    Games,
    Deals,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clock {
    /// As the system writes it.
    #[default]
    Automatic,
    Hours24,
    Hours12,
}

impl Clock {
    /// `system` is whether the system counts to twelve and says AM or PM.
    pub fn text(self, hour: u32, minute: u32, system: bool) -> String {
        let twelve = match self {
            Clock::Automatic => system,
            Clock::Hours24 => false,
            Clock::Hours12 => true,
        };
        if twelve {
            let half = if hour % 24 < 12 { "AM" } else { "PM" };
            return format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1);
        }
        format!("{hour:02}:{minute:02}")
    }
}

/// When art is easier on the eyes at half its brightness.
pub fn is_night(hour: u32) -> bool {
    !(7..22).contains(&hour)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    #[test]
    fn old_settings_still_load() {
        let config: Config = serde_json::from_str(r#"{ "reduce_motion": true }"#).unwrap();
        assert_eq!(config.comfort, Comfort::default());
        let config: Config =
            serde_json::from_str(r#"{ "comfort": { "swap": true, "buttons": { "Top": "Left" } } }"#).unwrap();
        assert!(config.comfort.swap && config.comfort.rumble);
        assert_eq!(config.comfort.buttons[&Place::Top], Place::Left);
    }

    #[test]
    fn languages_by_name_and_by_system() {
        let config: Config = serde_json::from_str(r#"{ "comfort": { "language": "Klingon", "swap": true } }"#).unwrap();
        assert!(config.comfort.language == Language::Automatic && config.comfort.swap);
        let german = Comfort { language: Language::German, ..Default::default() };
        assert_eq!(serde_json::from_str::<Comfort>(&serde_json::to_string(&german).unwrap()).unwrap(), german);
        assert_eq!(
            ["el_GR.UTF-8", "de-AT", "en", "C", "pt_BR"].map(of_locale),
            [Some(Language::Greek), Some(Language::German), Some(Language::English), None, None]
        );
        assert_eq!(Language::Greek.column(), 5);
    }

    #[test]
    fn both_clocks() {
        let at = |clock: Clock, hour, system| clock.text(hour, 5, system);
        assert_eq!(at(Clock::Automatic, 18, false), "18:05");
        assert_eq!(at(Clock::Automatic, 18, true), "6:05 PM");
        assert_eq!([0, 12].map(|hour| at(Clock::Hours12, hour, false)), ["12:05 AM", "12:05 PM"]);
        assert_eq!(at(Clock::Hours24, 0, true), "00:05");
    }

    #[test]
    fn the_night_goes_past_midnight() {
        assert_eq!([6, 7, 21, 22, 0].map(is_night), [true, false, false, true, true]);
    }
}
