//! Days, lengths and percentages in as few letters as possible.
use onlauncher_core::history::Date;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn day(date: Date, today: Date) -> String {
    let month = MONTHS[usize::from(date.month.clamp(1, 12)) - 1];
    match date {
        _ if date == today => "Today".into(),
        _ if date == today.plus(-1) => "Yesterday".into(),
        _ if date.year == today.year => format!("{} {month}", date.day),
        _ => format!("{} {month} {}", date.day, date.year),
    }
}

/// The length of one session.
pub fn length(seconds: u64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{} min", minutes.max(1)),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes:02}"),
    }
}

/// The length of all sessions. Minutes do not matter after the first hour.
pub fn total(seconds: u64, sessions: usize) -> String {
    let time = if seconds < 3600 { length(seconds) } else { format!("{} h", seconds / 3600) };
    format!("{time} in {}", crate::words::many(sessions, "session", "sessions"))
}

/// The share of players who have an achievement. Rare ones only differ after the decimal point.
pub fn percent(share: f32) -> String {
    match share {
        share if share >= 9.95 => format!("{share:.0}%"),
        share if share < 0.1 => "<0.1%".into(),
        share => format!("{share:.1}%"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_short() {
        let today = Date { year: 2027, month: 1, day: 1 };
        let on = |days: i64| day(today.plus(-days), today);
        assert_eq!([on(0), on(1), on(2)], ["Today", "Yesterday", "30 Dec 2026"]);
        assert_eq!(day(Date { month: 3, ..today }, Date { month: 9, ..today }), "1 Mar");
    }

    #[test]
    fn lengths_are_short() {
        assert_eq!([0, 50 * 60, 7200, 13_200, 3_900].map(length), ["1 min", "50 min", "2 h", "3 h 40", "1 h 05"]);
        assert_eq!((total(151_300, 31), total(600, 1)), ("42 h in 31 sessions".into(), "10 min in 1 session".into()));
        assert_eq!([95.8, 9.97, 0.84, 0.0].map(percent), ["96%", "10%", "0.8%", "<0.1%"]);
    }
}
