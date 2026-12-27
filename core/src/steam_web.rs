//! Steam's Web API, with the user's own key.
//!
//! <https://partner.steamgames.com/doc/webapi>
//! The key goes to this one address only, in a header, so it is never part of a URL.
use crate::meta::agent;
use crate::model::Secret;
use serde_json::Value;
use std::sync::Mutex;

const API: &str = "https://api.steampowered.com";
/// Some accounts hold tens of thousands of games.
const ANSWER_LIMIT: u64 = 32 << 20;
/// The first id of a normal account. The lower half counts up from here.
pub(crate) const FIRST_ID: u64 = 76_561_197_960_265_728;

pub(crate) const BAD_KEY: &str = "Steam did not accept the Web API key. Check it in the settings.";
pub(crate) const NO_PROFILE: &str = "Steam does not know this profile. Check it in the settings.";
pub(crate) const UNREADABLE: &str = "Steam's answer could not be read.";

/// One sentence each.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Trouble {
    /// Worth another try later.
    Passing(String),
    /// Stays until the user changes something.
    Lasting(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Profile {
    Id(u64),
    /// The custom part of a profile address.
    Name(String),
}

/// The status and the answer, if that could be read. Errors leave out the one from below, as it could repeat what was
/// sent. Blocking.
pub(crate) fn get(path: &str, key: Option<&Secret>) -> Result<(u16, Option<Value>), Trouble> {
    let mut request = agent().get(format!("{API}/{path}")).config().http_status_as_error(false).build();
    if let Some(key) = key {
        request = request.header("x-webapi-key", key.reveal().trim());
    }
    let offline = |_| Trouble::Passing("Could not reach Steam. Check your internet connection.".into());
    let mut answer = request.call().map_err(offline)?;
    let status = answer.status().as_u16();
    let body = answer.body_mut().with_config().limit(ANSWER_LIMIT).read_to_vec().map_err(offline)?;
    Ok((status, serde_json::from_slice(&body).ok()))
}

/// `refused` is the reason when Steam denies access.
pub(crate) fn judge(status: u16, body: Option<Value>, refused: &str) -> Result<Value, Trouble> {
    match status {
        200 => body.ok_or_else(|| Trouble::Passing(UNREADABLE.into())),
        401 | 403 => Err(Trouble::Lasting(refused.into())),
        429 => Err(Trouble::Passing("Steam is getting too many requests.".into())),
        _ => Err(Trouble::Passing("Steam's service has trouble right now.".into())),
    }
}

pub(crate) fn ask(path: &str, key: &Secret, refused: &str) -> Result<Value, Trouble> {
    let (status, body) = get(path, Some(key))?;
    judge(status, body, refused)
}

/// The number of an account, which is looked up once for a custom name.
pub(crate) fn account(key: &Secret, profile: &str) -> Result<u64, Trouble> {
    static KNOWN: Mutex<Option<(String, u64)>> = Mutex::new(None);
    let unknown = || Trouble::Lasting(NO_PROFILE.into());
    let name = match parse_profile(profile).ok_or_else(unknown)? {
        Profile::Id(id) => return Ok(id),
        Profile::Name(name) => name,
    };
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    if let Some((_, id)) = known.as_ref().filter(|(known, _)| *known == name) {
        return Ok(*id);
    }
    let answer = ask(&format!("ISteamUser/ResolveVanityURL/v1/?vanityurl={name}"), key, BAD_KEY)?;
    let id = id_in(&answer["response"]).ok_or_else(unknown)?;
    *known = Some((name, id));
    Ok(id)
}

/// Ids are sent as text, since they are too large for many JSON readers.
pub(crate) fn id_in(value: &Value) -> Option<u64> {
    value["steamid"].as_str()?.parse().ok()
}

/// Accepts an id, a profile address, or the custom name in one.
pub(crate) fn parse_profile(text: &str) -> Option<Profile> {
    let text = text.split(['?', '#']).next()?.trim().trim_end_matches('/');
    let last = text.rsplit('/').next()?;
    if let Some(id) = last.parse::<u64>().ok().filter(|&id| id >= FIRST_ID) {
        return Some(Profile::Id(id));
    }
    let named = !text.contains('/') || text.ends_with(&format!("steamcommunity.com/id/{last}"));
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    (named && !last.is_empty() && last.chars().all(plain)).then(|| Profile::Name(last.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: u64 = FIRST_ID + 42;

    #[test]
    fn reads_profiles_in_any_form() {
        let id = Some(Profile::Id(ID));
        assert_eq!(parse_profile(&ID.to_string()), id);
        assert_eq!(parse_profile(&format!("https://steamcommunity.com/profiles/{ID}/?l=english")), id);
        let name = Some(Profile::Name("some_one-1".into()));
        assert_eq!(parse_profile("some_one-1"), name);
        assert_eq!(parse_profile("steamcommunity.com/id/some_one-1/"), name);
        assert_eq!(parse_profile("123"), Some(Profile::Name("123".into())));
        for wrong in ["", "a b", "https://example.com/id/someone", "https://steamcommunity.com/groups/some"] {
            assert_eq!(parse_profile(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn only_a_refusal_is_lasting() {
        let of = |status, body| judge(status, body, BAD_KEY);
        assert_eq!(of(200, Some(Value::Null)), Ok(Value::Null));
        for status in [401, 403] {
            assert_eq!(of(status, None), Err(Trouble::Lasting(BAD_KEY.into())));
        }
        for (status, body) in [(200, None), (302, None), (400, Some(Value::Null)), (429, None), (503, None)] {
            assert!(matches!(of(status, body), Err(Trouble::Passing(_))), "{status}");
        }
    }
}
