//! The user's Steam account, through the official Web API with their own key.
//!
//! <https://partner.steamgames.com/doc/webapi/IPlayerService#GetOwnedGames>
use crate::library::stores::SteamApp;
use crate::model::Secret;
use crate::steam_web::{BAD_KEY, Trouble, account, ask};
use serde_json::Value;

const PRIVATE: &str = "Steam keeps your game list private. Set \"Game details\" to public in Steam's privacy settings, \
                       or use a key from the same account.";

/// Blocking.
pub(super) fn fetch(key: &Secret, profile: &str) -> Result<Vec<SteamApp>, Trouble> {
    let id = account(key, profile)?;
    let query = format!("steamid={id}&include_appinfo=1&include_played_free_games=1");
    let answer = ask(&format!("IPlayerService/GetOwnedGames/v1/?{query}"), key, BAD_KEY)?;
    parse_games(&answer).ok_or_else(|| Trouble::Lasting(PRIVATE.into()))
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
}
