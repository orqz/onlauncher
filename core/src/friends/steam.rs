//! Steam friends, through the official Web API with the user's own key.
//!
//! <https://partner.steamgames.com/doc/webapi/ISteamUser>
//! The key goes to this one address only, in a header, so it is never part of a URL.
use super::{Friend, Playing, Service, Source, Status, Trouble};
use crate::meta::{agent, encode, list};
use crate::model::{Check, Config, Secret};
use serde_json::Value;
use std::time::{Duration, Instant};

const API: &str = "https://api.steampowered.com/ISteamUser";
const ANSWER_LIMIT: u64 = 8 << 20;
/// The most accounts one request may ask about.
const PER_REQUEST: usize = 100;
const PAUSE: Duration = Duration::from_secs(60);
/// Friends come and go far less often than they play.
const LIST_AGE: Duration = Duration::from_secs(30 * 60);
/// The first id of a normal account. The lower half counts up from here.
const FIRST_ID: u64 = 76_561_197_960_265_728;

const BAD_KEY: &str = "Steam did not accept the Web API key. Check it in the settings.";
const PRIVATE: &str =
    "Steam keeps your friends list private. Set it to public in Steam's privacy settings to see it here.";
const NO_PROFILE: &str = "Steam does not know this profile. Check it in the settings.";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Profile {
    Id(u64),
    /// The custom part of a profile address.
    Name(String),
}

pub(super) struct Steam {
    key: Secret,
    profile: Option<Profile>,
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
        Some(Self { key: Secret::new(key), profile: parse_profile(profile), friends: Vec::new(), listed: None })
    }

    fn own_id(&mut self) -> Result<u64, Trouble> {
        let name = match &self.profile {
            None => return Err(Trouble::Lasting(NO_PROFILE.into())),
            Some(Profile::Id(id)) => return Ok(*id),
            Some(Profile::Name(name)) => encode(name),
        };
        let answer = self.ask(&format!("ResolveVanityURL/v1/?vanityurl={name}"), BAD_KEY)?;
        let id = id_in(&answer["response"]).ok_or_else(|| Trouble::Lasting(NO_PROFILE.into()))?;
        self.profile = Some(Profile::Id(id));
        Ok(id)
    }

    fn list_friends(&mut self) -> Result<(), Trouble> {
        let id = self.own_id()?;
        // Steam answers a wrong key and a private list with the same error,
        // so the key is tried on something public first.
        self.summaries(&[id])?;
        let path = format!("GetFriendList/v1/?steamid={id}&relationship=friend");
        self.friends = parse_friend_list(&self.ask(&path, PRIVATE)?);
        self.listed = Some(Instant::now());
        Ok(())
    }

    /// `refused` is the reason when Steam denies access.
    fn ask(&self, path: &str, refused: &str) -> Result<Value, Trouble> {
        let request = agent().get(format!("{API}/{path}"));
        let mut answer =
            request.header("x-webapi-key", self.key.reveal()).call().map_err(|error| trouble(&error, refused))?;
        let body = answer.body_mut().with_config().limit(ANSWER_LIMIT).read_to_vec();
        body.ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| Trouble::Passing("Steam's answer could not be read.".into()))
    }

    fn summaries(&self, ids: &[u64]) -> Result<Vec<Friend>, Trouble> {
        let ids = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let answer = self.ask(&format!("GetPlayerSummaries/v2/?steamids={ids}"), BAD_KEY)?;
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
        // The user is looking at the settings already.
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

/// The error itself is left out, as it could repeat what was sent.
fn trouble(error: &ureq::Error, refused: &str) -> Trouble {
    match error {
        ureq::Error::StatusCode(401 | 403) => Trouble::Lasting(refused.into()),
        ureq::Error::StatusCode(429) => Trouble::Passing("Steam is getting too many requests.".into()),
        ureq::Error::StatusCode(_) => Trouble::Passing("Steam's friends service has trouble right now.".into()),
        _ => Trouble::Passing("Could not reach Steam. Check your internet connection.".into()),
    }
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

/// Ids are sent as text, since they are too large for many JSON readers.
fn id_in(value: &Value) -> Option<u64> {
    value["steamid"].as_str()?.parse().ok()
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
        accounts: vec![id.clone()],
        avatar_url: text("avatarfull"),
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn a_refusal_is_not_retried() {
        let of = |code| trouble(&ureq::Error::StatusCode(code), PRIVATE);
        assert_eq!(of(401), Trouble::Lasting(PRIVATE.into()));
        assert!(matches!(of(429), Trouble::Passing(_)));
        assert!(matches!(of(503), Trouble::Passing(_)));
    }
}
