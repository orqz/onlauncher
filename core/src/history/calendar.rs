//! Dates and times in the time zone of the user.

const DAY: i64 = 24 * 60 * 60;
/// Days of play start at five in the morning, so that a late night is still the same evening.
const MORNING: i64 = 5 * 60 * 60;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Turns Unix seconds into seconds since 1970 in local time.
pub type Clock = fn(u64) -> i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    Year,
}

impl Date {
    pub fn today() -> Self {
        Self::of(super::now())
    }

    /// The local date of a moment in Unix seconds.
    pub fn of(time: u64) -> Self {
        Self::from_number(day_of(time, local))
    }

    /// Today's day of play. Everything in [`History`](super::History) is counted in these.
    pub fn playing() -> Self {
        Self::of_play(super::now())
    }

    /// The day of play of a moment in Unix seconds. It starts at 05:00.
    pub fn of_play(time: u64) -> Self {
        Self::from_number(day_of(time, evening))
    }

    /// The date this many days later, or earlier.
    pub fn plus(self, days: i64) -> Self {
        Self::from_number(self.number() + days)
    }

    pub fn month_name(self) -> &'static str {
        MONTHS[usize::from(self.month.clamp(1, 12)) - 1]
    }

    /// Such as "12 December", with the year when that is not the one of `today`.
    pub fn text(self, today: Self) -> String {
        let words = format!("{} {}", self.day, self.month_name());
        if self.year == today.year { words } else { format!("{words} {}", self.year) }
    }

    /// Monday is 0 and Sunday 6.
    pub fn weekday(self) -> u8 {
        // The first day of 1970 was a Thursday.
        (self.number() + 3).rem_euclid(7) as u8
    }

    /// The first day of the period this date is in.
    pub fn start_of(self, period: Period) -> Self {
        match period {
            Period::Day => self,
            Period::Week => self.plus(-i64::from(self.weekday())),
            Period::Month => Self { day: 1, ..self },
            Period::Year => Self { month: 1, day: 1, ..self },
        }
    }

    /// The first day of the period before the one that starts here.
    pub(super) fn period_before(self, period: Period) -> Self {
        self.plus(-1).start_of(period)
    }

    /// Days since the start of 1970. See <https://howardhinnant.github.io/date_algorithms.html>.
    pub(crate) fn number(self) -> i64 {
        // Years start in March here, which puts the leap day last.
        let month = i64::from(self.month);
        let year = i64::from(self.year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year = year.rem_euclid(400);
        let day = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468
    }

    pub(crate) fn from_number(days: i64) -> Self {
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let day = days.rem_euclid(146_097);
        let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let date = day - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        Self { year: (year + era * 400 + i64::from(month <= 2)) as i32, month: month as u8, day: date as u8 }
    }
}

pub fn day_of(time: u64, clock: Clock) -> i64 {
    clock(time).div_euclid(DAY)
}

/// Splits a stretch of time at midnight of this clock: days since 1970, and the seconds in each.
pub fn by_day(start: u64, seconds: u64, clock: Clock) -> Vec<(i64, u64)> {
    let end = start + seconds;
    let (mut at, mut days) = (start, vec![]);
    while at < end {
        let day = day_of(at, clock);
        // No day is longer than this, not even when the clocks change.
        let mut after = end.min(at + 26 * 60 * 60);
        if day_of(after - 1, clock) != day {
            let mut before = at;
            while after - before > 1 {
                let middle = before + (after - before) / 2;
                if day_of(middle, clock) == day { before = middle } else { after = middle }
            }
        }
        days.push((day, after - at));
        at = after;
    }
    days
}

/// Like [`local`], for days that start in the morning.
pub fn evening(time: u64) -> i64 {
    local(time) - MORNING
}

/// The local hour and minute of a moment in Unix seconds.
pub fn time_of_day(time: u64) -> (u32, u32) {
    let minutes = local(time).rem_euclid(DAY) / 60;
    ((minutes / 60) as u32, (minutes % 60) as u32)
}

/// Asks the system, which knows the time zone and when its clocks change.
pub fn local(time: u64) -> i64 {
    let Ok(seconds) = libc::time_t::try_from(time) else { return time as i64 };
    // SAFETY: a zeroed `tm` is a valid one, and the call only writes to it.
    let (parts, known) = unsafe {
        let mut parts: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        let known = !libc::localtime_r(&seconds, &mut parts).is_null();
        #[cfg(windows)]
        let known = libc::localtime_s(&mut parts, &seconds) == 0;
        (parts, known)
    };
    if !known {
        return time as i64;
    }
    let date = Date { year: parts.tm_year + 1900, month: parts.tm_mon as u8 + 1, day: parts.tm_mday as u8 };
    date.number() * DAY + i64::from(parts.tm_hour * 3600 + parts.tm_min * 60 + parts.tm_sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn counts_days() {
        for (day, number) in [
            (date(1970, 1, 1), 0),
            (date(1969, 12, 31), -1),
            (date(2000, 2, 29), 11_016),
            (date(2000, 3, 1), 11_017),
            (date(2026, 12, 26), 20_813),
        ] {
            assert_eq!((day.number(), Date::from_number(number)), (number, day));
        }
        for number in -200_000..200_000 {
            assert_eq!(Date::from_number(number).number(), number);
        }
    }

    #[test]
    fn finds_the_start_of_a_period() {
        let day = date(2027, 1, 1);
        assert_eq!(day.weekday(), 4);
        assert_eq!(day.start_of(Period::Week), date(2026, 12, 28));
        assert_eq!(day.start_of(Period::Month).period_before(Period::Month), date(2026, 12, 1));
        assert_eq!(day.start_of(Period::Year).period_before(Period::Year), date(2026, 1, 1));
    }

    #[test]
    fn cuts_at_midnight_where_the_user_is() {
        // 22:30 to 01:30 in a zone two hours ahead.
        let clock: Clock = |time| time as i64 + 7200;
        let start = 10 * 86_400 - 7200 - 5400;
        assert_eq!(by_day(start, 3 * 3600, clock), [(9, 5400), (10, 5400)]);
        assert_eq!(by_day(start, 5400, clock), [(9, 5400)]);
        assert_eq!(by_day(start, 5400 + 2 * 86_400 + 1, clock), [(9, 5400), (10, 86_400), (11, 86_400), (12, 1)]);
        assert!(by_day(start, 0, clock).is_empty());
    }

    #[test]
    fn a_day_can_have_25_hours() {
        // The clock goes back by an hour at 03:00 on the tenth day.
        let clock: Clock = |time| time as i64 - if time >= 10 * 86_400 + 10_800 { 3600 } else { 0 };
        assert_eq!(by_day(10 * 86_400, 86_400 + 7200, clock), [(10, 90_000), (11, 3600)]);
    }

    #[test]
    fn play_after_midnight_counts_for_the_evening() {
        // From 23:00 to 02:00, wherever this runs.
        let day = day_of(1_800_000_000, local);
        let start =
            (1_800_000_000 - 86_400..1_800_086_400).step_by(60).find(|&time| local(time) >= day * DAY + 23 * 3600);
        let start = start.unwrap();
        assert_eq!(by_day(start, 3 * 3600, evening), [(day, 3 * 3600)]);
        assert_eq!(
            (Date::of_play(start + 7200), Date::of(start + 7200)),
            (Date::from_number(day), Date::from_number(day + 1))
        );
    }

    #[test]
    fn the_local_time_is_plausible() {
        let now = super::super::now();
        assert!((local(now) - now as i64).abs() <= 15 * 3600);
    }
}
