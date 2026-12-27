//! Says when it has been a while: once after a time the user chose, and gently every two hours.
use std::time::Duration;

/// Eyes and backs want a break about this often.
const BREAK: Duration = Duration::from_secs(2 * 60 * 60);

/// Counts the time of one session.
#[derive(Clone, Debug, Default)]
pub struct Reminder {
    after: Option<Duration>,
    breaks: bool,
    said: Duration,
}

impl Reminder {
    /// `after` holds the minutes from the options of the game.
    pub fn new(after: Option<u32>, breaks: bool) -> Self {
        let after = after.filter(|minutes| *minutes > 0).map(|minutes| Duration::from_secs(u64::from(minutes) * 60));
        Self { after, breaks, said: Duration::ZERO }
    }

    /// What to tell the user after playing this long, if anything. Each thing is said once.
    pub fn due(&mut self, played: Duration) -> Option<String> {
        let passed = |time: Duration| self.said < time && played >= time;
        let hours = played.as_secs() / BREAK.as_secs();
        let own = self.after.is_some_and(passed);
        let pause = self.breaks && hours > 0 && passed(BREAK * u32::try_from(hours).unwrap_or(u32::MAX));
        if !own && !pause {
            return None;
        }
        self.said = played;
        let time = spoken(played);
        Some(if own {
            format!("You have been playing for {time}.")
        } else {
            format!("{time} already. Time for a short break?")
        })
    }
}

/// A time in words, in hours and minutes.
pub fn spoken(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let count = |number: u64, word: &str| format!("{number} {word}{}", if number == 1 { "" } else { "s" });
    match (minutes / 60, minutes % 60) {
        (0, minutes) => count(minutes, "minute"),
        (hours, 0) => count(hours, "hour"),
        (hours, minutes) => format!("{} and {}", count(hours, "hour"), count(minutes, "minute")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_everything_once() {
        let at = |minutes: u64| Duration::from_secs(minutes * 60 + 1);
        let mut reminder = Reminder::new(Some(90), true);
        assert_eq!((reminder.due(at(0)), reminder.due(at(89))), (None, None));
        assert_eq!(reminder.due(at(90)).unwrap(), "You have been playing for 1 hour and 30 minutes.");
        assert_eq!(reminder.due(at(91)), None);
        assert!(reminder.due(at(120)).unwrap().starts_with("2 hours already"));
        assert_eq!(reminder.due(at(130)), None);
        // The computer slept in between.
        assert!(reminder.due(at(600)).is_some() && reminder.due(at(601)).is_none());
        let mut none = Reminder::new(Some(0), false);
        assert_eq!(none.due(at(6000)), None);
    }
}
