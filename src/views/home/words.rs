//! Fits titles of any length into the room there is.
use crate::words;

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

/// The width and the number of lines of a text that may be `room` wide. It has to be in the language of the user already.
pub fn wrapped(said: &str, size: f32, room: f32) -> Option<(f32, usize)> {
    Some(((measure(said) * size).min(room), lines(said, room / size)?))
}

/// Picks the largest size at which the title fits, and shortens it when none does.
/// Every size comes with the number of lines it may take.
/// It is measured in the language of the user.
pub fn fit(title: &str, room: f32, sizes: &[(f32, usize)]) -> (String, f32) {
    let said = words::say(title);
    let (text, size) = fitted(&said, room, sizes);
    // What was made shorter must not be looked up again.
    (if text == said { title.to_owned() } else { words::name(&text) }, size)
}

fn fitted(title: &str, room: f32, sizes: &[(f32, usize)]) -> (String, f32) {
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
    fn titles_always_fit() {
        let sizes = [(40.0, 5), (20.0, 3)];
        assert_eq!(fit("Tetris", 212.0, &sizes), ("Tetris".into(), 40.0));
        let (text, size) = fit(&"Long words again ".repeat(20), 212.0, &sizes);
        let text = words::say(&text);
        assert!(size == 20.0 && text.ends_with('…') && text.chars().count() < 80);
        assert!(fit(&"x".repeat(500), 212.0, &sizes).0.chars().count() < 80);
    }
}
