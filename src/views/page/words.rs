//! Turns facts into the short texts on the page.

/// Halves only matter for short games.
pub fn hours(hours: f32) -> String {
    if hours < 10.0 { ((hours * 2.0).round() / 2.0).max(0.5).to_string() } else { hours.round().to_string() }
}

/// Cuts between words, so long text never needs more than its space.
pub fn shorten(text: &str, max: usize) -> String {
    let Some((cut, _)) = text.char_indices().nth(max) else { return text.into() };
    let kept = text[..cut].rfind(' ').map_or(&text[..cut], |space| &text[..space]);
    format!("{}…", kept.trim_end_matches([' ', ',', '.', ';', ':', '-']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording() {
        assert_eq!(hours(26.6), "27");
        assert_eq!(hours(2.4), "2.5");
        assert_eq!(hours(0.1), "0.5");
        assert_eq!(shorten("one two, three", 10), "one two…");
        assert_eq!(shorten("né", 2), "né");
    }
}
