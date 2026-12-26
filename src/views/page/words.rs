//! Turns facts into the short wording shown on the page.
use onlauncher_core::{Game, Source};

/// Where the game runs, e.g. "PC on Steam" or "PlayStation 2".
pub fn place(game: &Game) -> String {
    match game.source {
        Source::Emulated => game.platform.clone(),
        Source::Local => "On this PC".into(),
        store => format!("{} on {}", game.platform, store.label()),
    }
}

pub fn playtime(minutes: u32) -> String {
    match minutes {
        0..60 => format!("{} played", count(minutes.into(), "minute")),
        _ => format!("{} played", count((minutes / 60).into(), "hour")),
    }
}

/// Halves only matter for short games.
pub fn hours(hours: f32) -> String {
    if hours < 10.0 { format!("{} h", ((hours * 2.0).round() / 2.0).max(0.5)) } else { format!("{} h", hours.round()) }
}

/// Both times are Unix seconds.
pub fn last_played(then: u64, now: u64) -> String {
    let days = now.saturating_sub(then) / 86_400;
    let ago = match days {
        0 => return "Last played today".into(),
        1 => return "Last played yesterday".into(),
        2..14 => count(days, "day"),
        14..60 => count(days / 7, "week"),
        60..730 => count(days / 30, "month"),
        _ => count(days / 365, "year"),
    };
    format!("Last played {ago} ago")
}

/// "28 Feb, 2017" becomes "2017"; anything without a year stays as it is.
pub fn year(date: &str) -> &str {
    date.split(|c: char| !c.is_ascii_digit()).find(|part| part.len() == 4).unwrap_or(date)
}

pub fn price(amount: f32) -> String {
    if amount < 0.005 { "Free".into() } else { format!("${amount:.2}") }
}

pub fn count(number: u64, thing: &str) -> String {
    format!("{} {thing}{}", grouped(number), if number == 1 { "" } else { "s" })
}

/// 31204 becomes "31,204".
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Cuts at a word, so long text never runs out of its space.
pub fn shorten(text: &str, max: usize) -> String {
    let Some((cut, _)) = text.char_indices().nth(max) else { return text.into() };
    let kept = text[..cut].rfind(' ').map_or(&text[..cut], |space| &text[..space]);
    format!("{}…", kept.trim_end_matches([' ', ',', '.', ';', ':', '-']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let day = 86_400;
        assert_eq!(playtime(1), "1 minute played");
        assert_eq!(playtime(745), "12 hours played");
        assert_eq!(hours(26.6), "27 h");
        assert_eq!(hours(2.4), "2.5 h");
        assert_eq!(hours(0.1), "0.5 h");
        assert_eq!(last_played(5, day), "Last played today");
        assert_eq!(last_played(0, 3 * day), "Last played 3 days ago");
        assert_eq!(last_played(0, 800 * day), "Last played 2 years ago");
        assert_eq!(last_played(day, 0), "Last played today");
    }

    #[test]
    fn wording() {
        assert_eq!(count(1_231_204, "review"), "1,231,204 reviews");
        assert_eq!(year("28 Feb, 2017"), "2017");
        assert_eq!(year("Coming soon"), "Coming soon");
        assert_eq!(shorten("one two, three", 10), "one two…");
        assert_eq!(shorten("né", 2), "né");
        assert_eq!(price(12.5), "$12.50");
    }
}
