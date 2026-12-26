//! The user's Steam account, through the official Web API with their own key.
//!
//! <https://partner.steamgames.com/doc/webapi/IPlayerService#GetOwnedGames>
//! The key goes to this one address only, in a header, so it is never part of a URL.
use super::Trouble;
use crate::friends::{Profile, parse_profile};
use crate::library::stores::SteamApp;
use crate::meta::agent;
use crate::model::Secret;
use serde_json::Value;

const API: &str = "https://api.steampowered.com";
/// Some accounts hold tens of thousands of games.
const ANSWER_LIMIT: u64 = 32 << 20;

const BAD_KEY: &str = "Steam did not accept the Web API key. Check it in the settings.";
const NO_PROFILE: &str = "Steam does not know this profile. Check it in the settings.";
const PRIVATE: &str = "Steam keeps your game list private. Set \"Game details\" to public in Steam's privacy settings, \
                       or use a key from the same account.";

/// Blocking.
pub(super) fn fetch(key: &Secret, profile: &str) -> Result<Vec<SteamApp>, Trouble> {
    let unknown = || Trouble::Lasting(NO_PROFILE.into());
    let id = match parse_profile(profile).ok_or_else(unknown)? {
        Profile::Id(id) => id,
        Profile::Name(name) => {
            let answer = ask(key, &format!("ISteamUser/ResolveVanityURL/v1/?vanityurl={name}"))?;
            answer["response"]["steamid"].as_str().and_then(|id| id.parse().ok()).ok_or_else(unknown)?
        }
    };
    let query = format!("steamid={id}&include_appinfo=1&include_played_free_games=1");
    let answer = ask(key, &format!("IPlayerService/GetOwnedGames/v1/?{query}"))?;
    parse_games(&answer).ok_or_else(|| Trouble::Lasting(PRIVATE.into()))
}

fn ask(key: &Secret, path: &str) -> Result<Value, Trouble> {
    let request = agent().get(format!("{API}/{path}")).header("x-webapi-key", key.reveal().trim());
    let mut answer = request.call().map_err(|error| trouble(&error))?;
    let body = answer.body_mut().with_config().limit(ANSWER_LIMIT).read_to_vec();
    body.ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(|| Trouble::Passing("Steam's answer could not be read.".into()))
}

/// The error itself is left out, as it could repeat what was sent.
fn trouble(error: &ureq::Error) -> Trouble {
    match error {
        ureq::Error::StatusCode(401 | 403) => Trouble::Lasting(BAD_KEY.into()),
        ureq::Error::StatusCode(429) => Trouble::Passing("Steam is getting too many requests.".into()),
        ureq::Error::StatusCode(_) => Trouble::Passing("Steam's service has trouble right now.".into()),
        _ => Trouble::Passing("Could not reach Steam. Check your internet connection.".into()),
    }
}

/// None when Steam keeps the list to itself: the answer is then empty, while an
/// account without games still has a count.
fn parse_games(answer: &Value) -> Option<Vec<SteamApp>> {
    let response = &answer["response"];
    let Some(games) = response["games"].as_array() else {
        return (response["game_count"].as_u64() == Some(0)).then(Vec::new);
    };
    Some(games.iter().filter_map(parse_game).collect())
}

fn parse_game(game: &Value) -> Option<SteamApp> {
    /// Steam says the second day of 1970 when it does not know.
    const UNKNOWN: u64 = 86_400;
    Some(SteamApp {
        id: game["appid"].as_u64()?.try_into().ok()?,
        name: game["name"].as_str().map(str::trim).filter(|name| !name.is_empty())?.to_owned(),
        minutes: game["playtime_forever"].as_u64().and_then(|minutes| minutes.try_into().ok()),
        last_played: game["rtime_last_played"].as_u64().filter(|&time| time > UNKNOWN),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_owned_games() {
        let answer = json!({"response": {"game_count": 4, "games": [
            {"appid": 30, "name": "Quail Quest", "playtime_forever": 90, "rtime_last_played": 1_700_000_000},
            {"appid": 31, "name": "Never Played", "playtime_forever": 0, "rtime_last_played": 86_400},
            {"appid": 32},
            {"appid": "33", "name": "Broken"},
        ]}});
        let games = parse_games(&answer).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!((games[0].id, games[0].name.as_str()), (30, "Quail Quest"));
        assert_eq!((games[0].minutes, games[0].last_played), (Some(90), Some(1_700_000_000)));
        assert_eq!((games[1].minutes, games[1].last_played), (Some(0), None));
    }

    #[test]
    fn tells_a_private_list_from_an_empty_one() {
        assert_eq!(parse_games(&json!({"response": {}})), None);
        assert_eq!(parse_games(&json!([])), None);
        assert_eq!(parse_games(&json!({"response": {"game_count": 0}})), Some(vec![]));
    }

    #[test]
    fn only_a_refusal_is_lasting() {
        let of = |code| trouble(&ureq::Error::StatusCode(code));
        assert_eq!(of(401), Trouble::Lasting(BAD_KEY.into()));
        assert_eq!(of(403), Trouble::Lasting(BAD_KEY.into()));
        assert!(matches!(of(429), Trouble::Passing(_)));
        assert!(matches!(of(503), Trouble::Passing(_)));
    }
}
