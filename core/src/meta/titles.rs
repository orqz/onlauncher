//! Telling whether two titles mean the same game.

/// Indexes of the candidates that are the same game: exact titles if there are
/// any, otherwise (unless `strict`) those differing only in their edition.
pub(super) fn matching(title: &str, candidates: &[String], strict: bool) -> Vec<usize> {
    let same = |key: fn(&str) -> String| -> Vec<usize> {
        let wanted = key(title);
        let hits = candidates.iter().enumerate().filter(|(_, c)| key(c) == wanted);
        hits.map(|(index, _)| index).collect()
    };
    if match_key(title).is_empty() {
        return Vec::new();
    }
    let exact = same(match_key);
    if exact.is_empty() && !strict { same(edition_key) } else { exact }
}

/// Lowercase letters and digits only, with common accents folded.
pub(crate) fn match_key(title: &str) -> String {
    let mut key = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        match c {
            '&' => key.push_str("and"),
            'à'..='å' => key.push('a'),
            'è'..='ë' => key.push('e'),
            'ì'..='ï' => key.push('i'),
            'ò'..='ö' | 'ō' => key.push('o'),
            'ù'..='ü' | 'ū' => key.push('u'),
            'ç' => key.push('c'),
            'ñ' => key.push('n'),
            c if c.is_alphanumeric() => key.push(c),
            _ => {}
        }
    }
    key
}

/// [`match_key`] without a trailing "Deluxe Edition" and the like.
fn edition_key(title: &str) -> String {
    const EDITIONS: &[&str] = &[
        "gameoftheyear",
        "goty",
        "digitaldeluxe",
        "deluxe",
        "ultimate",
        "complete",
        "gold",
        "standard",
        "premium",
        "definitive",
        "special",
    ];
    let key = match_key(title);
    let base = match key.strip_suffix("edition") {
        Some(rest) => EDITIONS.iter().find_map(|e| rest.strip_suffix(e)),
        None => key.strip_suffix("goty"),
    };
    base.filter(|b| !b.is_empty()).unwrap_or(&key).to_owned()
}

/// Drops "(…)" and "[…]" groups.
pub(super) fn without_tags(title: &str) -> String {
    let mut depth = 0u32;
    let mut out = String::new();
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(title: &str, candidates: &[&str], strict: bool) -> Vec<usize> {
        let candidates: Vec<String> = candidates.iter().map(|c| c.to_string()).collect();
        matching(title, &candidates, strict)
    }

    #[test]
    fn matches_titles_despite_punctuation() {
        assert_eq!(matches("REPO", &["R.E.P.O."], true), [0]);
        assert_eq!(matches("Pokémon & Friends™", &["Pokemon and Friends"], true), [0]);
        assert_eq!(matches("Portal", &["Portal 2", "Portal", "Portal Knights"], false), [1]);
        assert!(matches("Portal", &["Portal 2"], false).is_empty());
        assert!(matches("™", &["®"], false).is_empty());
    }

    #[test]
    fn ignores_editions_only_when_allowed() {
        let sold = ["Control Ultimate Edition"];
        assert_eq!(matches("Control", &sold, false), [0]);
        assert!(matches("Control", &sold, true).is_empty());
        // An exact title wins over another edition.
        assert_eq!(matches("Control", &["Control Gold Edition", "Control"], false), [1]);
        assert_eq!(edition_key("Special Edition"), "specialedition");
    }
}
