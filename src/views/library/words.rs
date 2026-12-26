//! Turns numbers and long titles into something nice to read.
use onlauncher_core::{Details, Game, Shelf, Source};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Known at once, so these stay put when the details arrive.
pub fn facts(game: &Game, shelf: Shelf, now: u64) -> Vec<String> {
    let place = match game.source {
        Source::Emulated => game.platform.clone(),
        source => source.label().into(),
    };
    let shelf = match shelf {
        Shelf::None => None,
        Shelf::Backlog => Some("In your backlog"),
        Shelf::Playing => Some("Playing now"),
        Shelf::Finished => Some("Finished"),
    };
    [Some(place), game.playtime.and_then(played), game.last_played.and_then(|t| ago(t, now)), shelf.map(String::from)]
        .into_iter()
        .flatten()
        .collect()
}

pub fn details(details: &Details) -> Vec<String> {
    let genres = details.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    year(&details.release_date).into_iter().chain((!genres.is_empty()).then_some(genres)).collect()
}

fn played(minutes: u32) -> Option<String> {
    match minutes {
        0 => None,
        1..=59 => Some(format!("{} played", count(minutes as u64, "minute"))),
        _ => Some(format!("{} played", count(minutes as u64 / 60, "hour"))),
    }
}

fn ago(then: u64, now: u64) -> Option<String> {
    if then == 0 {
        return None;
    }
    let past = now.saturating_sub(then);
    let time = match past {
        _ if past < HOUR => return Some("Played just now".into()),
        _ if past < DAY => count(past / HOUR, "hour"),
        _ if past < 14 * DAY => count(past / DAY, "day"),
        _ if past < 60 * DAY => count(past / (7 * DAY), "week"),
        _ if past < 730 * DAY => count(past / (30 * DAY), "month"),
        _ => count(past / (365 * DAY), "year"),
    };
    Some(format!("Last played {time} ago"))
}

fn count(n: u64, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

fn year(date: &str) -> Option<String> {
    date.split(|c: char| !c.is_ascii_digit()).find(|part| part.len() == 4).map(String::from)
}

/// Rough width of a character for a font size of 1. Fonts differ, so it leans wide.
fn width(c: char) -> f32 {
    match c {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | '\'' | '!' | '|' => 0.32,
        'm' | 'w' | 'M' | 'W' | '@' => 0.92,
        ' ' => 0.28,
        c if c.is_uppercase() => 0.70,
        c if (c as u32) >= 0x2E80 => 1.0,
        _ => 0.59,
    }
}

fn measure(text: &str) -> f32 {
    text.chars().map(width).sum()
}

/// The number of lines needed, or None when a single word is too wide.
fn lines(text: &str, room: f32) -> Option<usize> {
    let (mut lines, mut used) = (1, 0.0);
    for word in text.split_whitespace() {
        let wide = measure(word);
        if wide > room {
            return None;
        }
        if used > 0.0 && used + width(' ') + wide > room {
            lines += 1;
            used = wide;
        } else {
            used += if used > 0.0 { width(' ') } else { 0.0 } + wide;
        }
    }
    Some(lines)
}

/// Picks the largest size at which the title fits, and shortens it when none does.
/// Every size comes with the number of lines it may take.
pub fn fit(title: &str, room: f32, sizes: &[(f32, usize)]) -> (String, f32) {
    let fits = |text: &str, (size, max): (f32, usize)| lines(text, room / size).is_some_and(|n| n <= max);
    if let Some(&(size, _)) = sizes.iter().find(|&&size| fits(title, size)) {
        return (title.into(), size);
    }
    let Some(&smallest) = sizes.last() else { return (title.into(), 24.0) };
    let mut short: Vec<char> = title.chars().take(200).collect();
    while short.pop().is_some() {
        let text = short.iter().collect::<String>().trim_end().to_owned() + "…";
        // A word wider than the line may break anywhere, so judge it by total width.
        let broken =
            lines(&text, room / smallest.0).is_none() && measure(&text) < room / smallest.0 * smallest.1 as f32 * 0.85;
        if broken || fits(&text, smallest) {
            return (text, smallest.0);
        }
    }
    (title.into(), smallest.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playtime_is_plain() {
        assert_eq!(played(0), None);
        assert_eq!(played(1).unwrap(), "1 minute played");
        assert_eq!(played(119).unwrap(), "1 hour played");
        assert_eq!(played(12840).unwrap(), "214 hours played");
    }

    #[test]
    fn last_played_handles_odd_clocks() {
        let now = 1_800_000_000;
        assert_eq!(ago(0, now), None);
        assert_eq!(ago(now + 500, now).unwrap(), "Played just now");
        assert_eq!(ago(now - DAY, now).unwrap(), "Last played 1 day ago");
        assert_eq!(ago(now - 800 * DAY, now).unwrap(), "Last played 2 years ago");
    }

    #[test]
    fn year_from_any_date() {
        assert_eq!(year("10 Nov, 2023").unwrap(), "2023");
        assert_eq!(year("Coming soon"), None);
    }

    #[test]
    fn titles_always_fit() {
        let sizes = [(40.0, 5), (20.0, 3)];
        assert_eq!(fit("Tetris", 212.0, &sizes), ("Tetris".into(), 40.0));
        let (text, size) = fit(&"Long words again ".repeat(20), 212.0, &sizes);
        assert!(size == 20.0 && text.ends_with('…') && text.chars().count() < 80);
        assert!(fit(&"x".repeat(500), 212.0, &sizes).0.chars().count() < 80);
    }
}
