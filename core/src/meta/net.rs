//! Requests, and reading what comes back.
use super::*;

pub(crate) fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .https_only(true)
            .user_agent(concat!("onlauncher/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(Duration::from_secs(12)))
            // None of these addresses should move; a redirect is a refusal.
            .max_redirects(0)
            .build()
            .into()
    })
}

/// For pictures and films, of which several are fetched at once. Everything else goes through [`polite::fetch`].
pub(super) fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    store::may_ask()?;
    receive(agent().get(url).call(), limit)
}

pub(super) fn receive(
    answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let mut response = answer.map_err(|error| match error {
        ureq::Error::StatusCode(429) => "Too many requests. Try again in a few minutes.".into(),
        ureq::Error::StatusCode(code) => format!("The service answered with error {code}."),
        _ => "Could not connect. Check your internet connection.".to_owned(),
    })?;
    if !response.status().is_success() {
        return Err("The service has nothing at this address.".into());
    }
    let body = response.body_mut().with_config().limit(limit).read_to_vec();
    body.map_err(|_| "The download was interrupted or too large.".into())
}

/// Percent-encodes a query value.
pub(crate) fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn text(value: &Value) -> String {
    decode_entities(value.as_str().unwrap_or_default()).trim().to_owned()
}

/// Reads a number that may be sent as a string.
pub(super) fn number(value: &Value) -> Option<f64> {
    let n = value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())?;
    n.is_finite().then_some(n)
}

/// A review score, where zero means there is none.
pub(super) fn score(value: &Value) -> Option<u32> {
    number(value).filter(|n| (1.0..=100.0).contains(n)).map(|n| n as u32)
}

pub(super) fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let entity = rest.find(';').and_then(|end| Some((entity(&rest[1..end])?, end + 1)));
        let (c, length) = entity.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[length..];
    }
    out + rest
}

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let code = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => code.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "trade" => '™',
        "reg" => '®',
        "copy" => '©',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_entities_once() {
        assert_eq!(decode_entities("Tom &amp; Jerry&#39;s &#x201C;R&amp;D&#x201D;"), "Tom & Jerry's “R&D”");
        assert_eq!(decode_entities("&amp;lt; a & b; &unknown; é&"), "&lt; a & b; &unknown; é&");
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("Ratchet & Clank: é"), "Ratchet%20%26%20Clank%3A%20%C3%A9");
    }
}
