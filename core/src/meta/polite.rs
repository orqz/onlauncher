//! Polite requests to public services: one at a time per service, with a short gap, and a pause for as long as a
//! service that refuses asks for.
use super::*;
use std::sync::Arc;
use std::time::Instant;

const GAP: Duration = Duration::from_millis(250);
/// Steam sometimes stalls for ten seconds in an answer that usually takes one.
const HURRY: Duration = Duration::from_secs(4);
/// Pause when a service does not say how long.
const PAUSE: Duration = Duration::from_secs(10 * 60);
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

const ENOUGH: &str = "Too many requests. Try again in a few minutes.";

#[derive(Default)]
struct Host {
    last: Option<Instant>,
    silent_until: Option<Instant>,
}

type Answer = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

pub(super) fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    receive(ask(url, None)?, limit)
}

/// For answers that somebody is waiting for: one that is late is asked for once more.
pub(super) fn fetch_soon(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    match ask(url, Some(HURRY))? {
        Err(error @ ureq::Error::StatusCode(_)) => receive(Err(error), limit),
        answer => receive(answer, limit).or_else(|_| fetch(url, limit)),
    }
}

/// A page that may not exist, which gives None.
pub(super) fn page(url: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
    match ask(url, None)? {
        Ok(answer) if answer.status().is_redirection() => Ok(None),
        Err(ureq::Error::StatusCode(404 | 410)) => Ok(None),
        answer => receive(answer, limit).map(Some),
    }
}

fn ask(url: &str, patience: Option<Duration>) -> Result<Answer, String> {
    store::may_ask()?;
    let host = host(url);
    let mut host = host.lock().unwrap_or_else(|broken| broken.into_inner());
    if host.silent_until.is_some_and(|until| Instant::now() < until) {
        return Err(ENOUGH.into());
    }
    if let Some(wait) = host.last.and_then(|last| GAP.checked_sub(last.elapsed())) {
        thread::sleep(wait);
    }
    // The headers of a refusal say how long to wait, and an error would not include them.
    let request = agent().get(url).config().http_status_as_error(false);
    let answer = match patience {
        Some(patience) => request.timeout_global(Some(patience)).build().call(),
        None => request.build().call(),
    };
    host.last = Some(Instant::now());
    if let Ok(answer) = &answer {
        let after = answer.headers().get("retry-after").and_then(|value| value.to_str().ok());
        if let Some(pause) = pause(answer.status().as_u16(), after) {
            host.silent_until = Instant::now().checked_add(pause);
        }
    }
    drop(host);
    Ok(answer.and_then(|answer| match answer.status().as_u16() {
        code @ 400.. => Err(ureq::Error::StatusCode(code)),
        _ => Ok(answer),
    }))
}

fn host(url: &str) -> Arc<Mutex<Host>> {
    static HOSTS: OnceLock<Mutex<HashMap<String, Arc<Mutex<Host>>>>> = OnceLock::new();
    let name = url.split('/').nth(2).unwrap_or_default().to_owned();
    let hosts = HOSTS.get_or_init(Mutex::default).lock();
    hosts.unwrap_or_else(|broken| broken.into_inner()).entry(name).or_default().clone()
}

/// How long to pause after this answer.
fn pause(status: u16, retry_after: Option<&str>) -> Option<Duration> {
    let refused = matches!(status, 429 | 503);
    refused.then(|| {
        let seconds = retry_after.and_then(|text| text.trim().parse().ok());
        seconds.map_or(PAUSE, |seconds| Duration::from_secs(seconds).clamp(GAP, LONGEST))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_respected() {
        assert_eq!(pause(200, Some("60")), None);
        assert_eq!(pause(404, None), None);
        assert_eq!(pause(429, Some("90")), Some(Duration::from_secs(90)));
        assert_eq!(pause(429, Some("Wed, 21 Oct 2026 07:28:00 GMT")), Some(PAUSE));
        assert_eq!(pause(503, None), Some(PAUSE));
        assert_eq!(pause(429, Some("99999999999")), Some(LONGEST));

        let url = "https://refused.test/a";
        host(url).lock().unwrap().silent_until = Some(Instant::now() + PAUSE);
        // Without going online.
        assert_eq!(fetch("https://refused.test/b", 10), Err(ENOUGH.into()));
    }
}
