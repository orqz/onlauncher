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
    pub clock: Clock,
    /// Minutes without input until the art takes over. 0 is never.
    pub screensaver: u32,
    /// Darker art late in the evening.
    pub dim_at_night: bool,
    pub contrast: bool,
    /// The first start was gone through or skipped.
    pub welcomed: bool,
}

impl Default for Comfort {
    fn default() -> Self {
        Self {
            swap: false,
            buttons: BTreeMap::new(),
            rumble: true,
            clock: Clock::Automatic,
            screensaver: 5,
            dim_at_night: false,
            contrast: false,
            welcomed: false,
        }
    }
}

impl Comfort {
    pub const MINUTES: [u32; 4] = [0, 5, 10, 30];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clock {
    /// As people in this country write it.
    #[default]
    Automatic,
    Hours24,
    Hours12,
}

impl Clock {
    /// `country` is two letters, such as "PT". The language says little: many use English far from America.
    pub fn text(self, hour: u32, minute: u32, country: &str) -> String {
        let twelve = match self {
            Clock::Automatic => matches!(country, "US" | "CA" | "AU" | "NZ" | "PH" | "IN"),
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
    fn both_clocks() {
        let at = |clock: Clock, hour, country| clock.text(hour, 5, country);
        assert_eq!(at(Clock::Automatic, 18, "PT"), "18:05");
        assert_eq!(at(Clock::Automatic, 18, "US"), "6:05 PM");
        assert_eq!(at(Clock::Automatic, 18, ""), "18:05");
        assert_eq!([0, 12].map(|hour| at(Clock::Hours12, hour, "")), ["12:05 AM", "12:05 PM"]);
        assert_eq!(at(Clock::Hours24, 0, "US"), "00:05");
    }

    #[test]
    fn the_night_goes_past_midnight() {
        assert_eq!([6, 7, 21, 22, 0].map(is_night), [true, false, false, true, true]);
    }
}
