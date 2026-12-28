//! Steam friends, through the official Web API with the user's own key.
//!
//! <https://partner.steamgames.com/doc/webapi/ISteamUser>
use super::{Friend, Playing, Service, Source, Status};
use crate::meta::list;
use crate::model::{Check, Config, Secret};
use crate::steam_web::{BAD_KEY, Trouble, account, ask, id_in};
use serde_json::Value;
use std::time::{Duration, Instant};

/// The most accounts one request may ask about.
const PER_REQUEST: usize = 100;
const PAUSE: Duration = Duration::from_secs(60);
/// Lists of friends change far less often than what they play.
const LIST_AGE: Duration = Duration::from_secs(30 * 60);

const PRIVATE: &str =
    "Steam keeps your friends list private. Set it to public in Steam's privacy settings to see it here.";

pub(super) struct Steam {
    key: Secret,
    profile: String,
    friends: Vec<u64>,
    listed: Option<Instant>,
}

impl Steam {
    /// None while the key or the profile is not set.
    pub fn new(config: &Config) -> Option<Self> {
        let key = config.steam_api_key.as_ref()?.reveal().trim();
        let profile = config.steam_profile.as_deref()?.trim();
        if key.is_empty() || profile.is_empty() {
            return None;
        }
        Some(Self { key: Secret::new(key), profile: profile.to_owned(), friends: Vec::new(), listed: None })
    }

    fn list_friends(&mut self) -> Result<(), Trouble> {
        let id = account(&self.key, &self.profile)?;
        // Steam answers a wrong key and a private list with the same error,
        // so the key is tried on something public first.
        self.summaries(&[id])?;
        let path = format!("ISteamUser/GetFriendList/v1/?steamid={id}&relationship=friend");
        self.friends = parse_friend_list(&ask(&path, &self.key, PRIVATE)?);
        self.listed = Some(Instant::now());
        Ok(())
    }

    fn summaries(&self, ids: &[u64]) -> Result<Vec<Friend>, Trouble> {
        let ids = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let answer = ask(&format!("ISteamUser/GetPlayerSummaries/v2/?steamids={ids}"), &self.key, BAD_KEY)?;
        Ok(parse_summaries(&answer))
    }
}

/// Whether the key and the profile let friends be seen.
pub(super) fn check(config: &Config) -> Check {
    let Some(mut steam) = Steam::new(config) else {
        return Check::Refused("The key or the profile is missing.".into());
    };
    match steam.list_friends() {
        Ok(()) => Check::Works,
        Err(Trouble::Passing(problem)) => Check::Unsure(problem),
        // The problem is shown in the settings, so it need not name them.
        Err(Trouble::Lasting(problem)) => Check::Refused(problem.replace(" Check it in the settings.", "")),
    }
}

impl Source for Steam {
    fn poll(&mut self) -> Result<Vec<Friend>, Trouble> {
        if self.listed.is_none_or(|at| at.elapsed() >= LIST_AGE) {
            self.list_friends()?;
        }
        let mut friends = Vec::with_capacity(self.friends.len());
        for ids in self.friends.chunks(PER_REQUEST) {
            friends.extend(self.summaries(ids)?);
        }
        Ok(friends)
    }

    fn pause(&self) -> Duration {
        PAUSE
    }
}

fn parse_friend_list(answer: &Value) -> Vec<u64> {
    list(&answer["friendslist"]["friends"]).iter().filter_map(id_in).collect()
}

fn parse_summaries(answer: &Value) -> Vec<Friend> {
    list(&answer["response"]["players"]).iter().filter_map(parse_player).collect()
}

fn parse_player(player: &Value) -> Option<Friend> {
    let id = format!("steam:{}", id_in(player)?);
    let text = |key: &str| player[key].as_str().unwrap_or_default().trim().to_owned();
    // Shortcuts to other programs have ids far too large for an app id.
    let steam_appid = text("gameid").parse::<u32>().ok().filter(|&id| id > 0);
    let title = text("gameextrainfo");
    let playing = (!title.is_empty() || steam_appid.is_some())
        .then(|| Playing { title: if title.is_empty() { "A game".into() } else { title }, steam_appid });
    let status = match player["personastate"].as_u64() {
        // Looking to trade or to play.
        Some(1 | 5 | 6) => Status::Online,
        Some(2) => Status::Busy,
        // Away and snooze.
        Some(3 | 4) => Status::Away,
        _ => Status::Offline,
    };
    Some(Friend {
        name: text("personaname"),
        avatar: None,
        status,
        playing,
        service: Service::Steam,
        avatar_url: text("avatarfull"),
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: u64 = crate::steam_web::FIRST_ID + 42;

    #[test]
    fn needs_both_key_and_profile() {
        let mut config = Config { steam_api_key: Some(Secret::new(" ")), ..Config::default() };
        config.steam_profile = Some("someone".into());
        assert!(Steam::new(&config).is_none());
        config.steam_api_key = Some(Secret::new("KEY"));
        assert!(Steam::new(&config).is_some());
        config.steam_profile = None;
        assert!(Steam::new(&config).is_none());
    }

    #[test]
    fn reads_friends_and_their_games() {
        let answer = json!({"response": {"players": [
            {"steamid": ID.to_string(), "personaname": "Ada &amp; co", "personastate": 1,
             "avatarfull": "https://avatars.example/a.jpg", "gameextrainfo": "Portal 2", "gameid": "620"},
            {"steamid": (ID + 1).to_string(), "personaname": "Bo", "personastate": 4,
             "gameextrainfo": "My emulator", "gameid": "12345678901234567890"},
            {"steamid": (ID + 2).to_string(), "personaname": "Cy", "communityvisibilitystate": 1, "personastate": 0},
            {"steamid": 5, "personaname": "Broken"},
        ]}});
        let friends = parse_summaries(&answer);
        assert_eq!(friends.len(), 3);
        // Names are plain text, not HTML.
        assert_eq!(friends[0].name, "Ada &amp; co");
        assert_eq!(friends[0].id, format!("steam:{ID}"));
        assert_eq!(friends[0].playing, Some(Playing { title: "Portal 2".into(), steam_appid: Some(620) }));
        assert_eq!(friends[1].playing, Some(Playing { title: "My emulator".into(), steam_appid: None }));
        assert_eq!((friends[1].status, friends[2].status), (Status::Away, Status::Offline));
        assert_eq!(friends[2].playing, None);
        assert!(parse_summaries(&json!({"response": 1})).is_empty());
    }

    #[test]
    fn reads_the_friend_list() {
        let answer = json!({"friendslist": {"friends": [
            {"steamid": ID.to_string(), "relationship": "friend", "friend_since": 1},
            {"steamid": "nonsense"},
        ]}});
        assert_eq!(parse_friend_list(&answer), [ID]);
        assert!(parse_friend_list(&json!({})).is_empty());
    }
}
