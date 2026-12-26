//! Steam achievements of one game, through the official Web API with the user's own key.
//!
//! <https://partner.steamgames.com/doc/webapi/ISteamUserStats>
//! The key goes to this one address only, in a header, so it is never part of a URL.
use crate::friends::{Profile, parse_profile};
use crate::history::now;
use crate::meta::{agent, cache_dir, download_to, list, prune, write_atomic};
use crate::model::{Config, Game, Secret, Source};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const API: &str = "https://api.steampowered.com";
/// A few games have thousands of achievements.
const ANSWER_LIMIT: u64 = 16 << 20;
const DISK_LIMIT: u64 = 32 << 20;

const MINUTE: u64 = 60;
const DAY: u64 = 24 * 60 * MINUTE;
const LIST_AGE: u64 = 7 * DAY;
const SHARES_AGE: u64 = DAY;
const OWN_AGE: u64 = 10 * MINUTE;
/// The same when the user asks for news.
const SHORTEST_AGE: u64 = MINUTE;
/// How long Steam is left alone after it had trouble.
const REST: u64 = 5 * MINUTE;

const BAD_KEY: &str = "Steam did not accept the Web API key. Check it in the settings.";
const NO_PROFILE: &str = "Steam does not know this profile. Check it in the settings.";
const UNREADABLE: &str = "Steam's answer could not be read.";

#[derive(Clone, Debug, PartialEq)]
pub enum Achievements {
    /// The key or the profile is not set yet.
    NotSetUp,
    /// The key or the profile has to be corrected; one sentence.
    Refused(String),
    /// "Game details" is not public in Steam's privacy settings.
    Private,
    /// The game has no achievements, or is not on Steam.
    None,
    /// Nothing could be found out right now; one sentence.
    Unavailable(String),
    /// Unlocked ones first, newest first, then the others, most common first.
    Known(Vec<Achievement>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Achievement {
    pub name: String,
    /// Empty when Steam keeps it secret or there is none.
    pub description: String,
    /// Address of the picture, which is another one once it is unlocked.
    pub icon: String,
    /// Steam shows no more than the name until it is unlocked.
    pub hidden: bool,
    pub unlocked: bool,
    /// Unix seconds. Steam does not know it for very old ones.
    pub when: Option<u64>,
    /// Percentage of all players who have it.
    pub share: Option<f32>,
}

/// Blocking; call from a background thread. Answers are kept for a while. With `news`, such as after
/// playing, what the user unlocked is asked again if it is older than a minute.
pub fn achievements(game: &Game, config: &Config, news: bool) -> Achievements {
    let Some(appid) = game.steam_appid.filter(|_| game.source == Source::Steam) else { return Achievements::None };
    let key = config.steam_api_key.as_ref().filter(|key| !key.reveal().trim().is_empty());
    let profile = config.steam_profile.as_deref().map(str::trim).filter(|profile| !profile.is_empty());
    let (Some(key), Some(profile)) = (key, profile) else { return Achievements::NotSetUp };

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner());
    let dir = cache_dir().join("achievements");
    let path = dir.join(format!("{appid}.json"));
    let mut saved = Saved::load(&path);
    let before = saved.clone();
    let found = saved.look(profile, now(), news, |question| ask(question, appid, key, profile));
    if saved != before {
        saved.store(&path);
        prune(&dir, DISK_LIMIT);
    }
    found
}

/// Downloads the pictures, or finds them on disk. One answer per achievement. Blocking.
pub fn achievement_icons(achievements: &[Achievement]) -> Vec<Option<PathBuf>> {
    let dir = cache_dir().join("achievements/icons");
    let wanted: Vec<_> = achievements.iter().map(|achievement| vec![achievement.icon.clone()]).collect();
    prune(&dir, DISK_LIMIT);
    download_to(&dir, &wanted)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Question {
    /// Every achievement of the game.
    List,
    /// What the user unlocked.
    Own,
    /// How many players have each one.
    Shares,
}

#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    /// The user has to change something.
    Refused(String),
    Private,
    /// Worth another try later.
    Passing(String),
}

/// An answer, and when it came in Unix seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept<T> {
    at: u64,
    value: T,
}

impl<T> Kept<T> {
    /// A clock that was set back must not keep it for years.
    fn is_fresh(&self, now: u64, age: u64) -> bool {
        now.checked_sub(self.at).is_some_and(|passed| passed < age)
    }
}

fn is_fresh<T>(kept: &Option<Kept<T>>, now: u64, age: u64) -> bool {
    kept.as_ref().is_some_and(|kept| kept.is_fresh(now, age))
}

/// What is on disk about one game. Holds no key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The profile `own` belongs to.
    profile: String,
    list: Option<Kept<Vec<Listed>>>,
    /// Achievement to when it was unlocked, or 0 when Steam does not know.
    own: Option<Kept<BTreeMap<String, u64>>>,
    shares: Option<Kept<BTreeMap<String, f32>>>,
    trouble: Option<Kept<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Listed {
    id: String,
    name: String,
    description: String,
    icon: String,
    locked_icon: String,
    hidden: bool,
}

impl Saved {
    fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn store(&self, path: &Path) {
        // Without the file Steam is only asked sooner than necessary.
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = write_atomic(path, &bytes);
        }
    }

    /// Asks only for what is missing or old. After trouble, old answers do for a while.
    fn look(
        &mut self,
        profile: &str,
        now: u64,
        news: bool,
        mut ask: impl FnMut(Question) -> Result<Value, Trouble>,
    ) -> Achievements {
        if self.profile != profile {
            *self = Self {
                profile: profile.to_owned(),
                list: self.list.take(),
                shares: self.shares.take(),
                ..Self::default()
            };
        }
        if news || !is_fresh(&self.trouble, now, REST) {
            self.trouble = None;
            match self.refresh(now, if news { SHORTEST_AGE } else { OWN_AGE }, &mut ask) {
                Ok(()) => {}
                Err(Trouble::Refused(problem)) => return Achievements::Refused(problem),
                Err(Trouble::Private) => {
                    self.own = None;
                    return Achievements::Private;
                }
                Err(Trouble::Passing(problem)) => self.trouble = Some(Kept { at: now, value: problem }),
            }
        }
        match (&self.list, &self.own) {
            (Some(list), _) if list.value.is_empty() => Achievements::None,
            (Some(list), Some(own)) => Achievements::Known(self.join(&list.value, &own.value)),
            _ => {
                let problem = self.trouble.as_ref().map(|trouble| trouble.value.clone());
                Achievements::Unavailable(problem.unwrap_or_else(|| UNREADABLE.into()))
            }
        }
    }

    fn refresh(
        &mut self,
        now: u64,
        own_age: u64,
        ask: &mut impl FnMut(Question) -> Result<Value, Trouble>,
    ) -> Result<(), Trouble> {
        let unreadable = || Trouble::Passing(UNREADABLE.into());
        if !is_fresh(&self.list, now, LIST_AGE) {
            let value = parse_list(&ask(Question::List)?).ok_or_else(unreadable)?;
            self.list = Some(Kept { at: now, value });
        }
        if self.list.as_ref().is_some_and(|list| list.value.is_empty()) {
            return Ok(());
        }
        if !is_fresh(&self.own, now, own_age) {
            let value = parse_own(&ask(Question::Own)?).ok_or_else(unreadable)?;
            self.own = Some(Kept { at: now, value });
        }
        if !is_fresh(&self.shares, now, SHARES_AGE) {
            let value = parse_shares(&ask(Question::Shares)?);
            self.shares = Some(Kept { at: now, value });
        }
        Ok(())
    }

    fn join(&self, list: &[Listed], own: &BTreeMap<String, u64>) -> Vec<Achievement> {
        let shares = self.shares.as_ref().map(|shares| &shares.value);
        let mut joined: Vec<_> = list
            .iter()
            .map(|listed| {
                let unlocked = own.get(&listed.id);
                Achievement {
                    name: listed.name.clone(),
                    description: listed.description.clone(),
                    icon: if unlocked.is_some() { &listed.icon } else { &listed.locked_icon }.clone(),
                    hidden: listed.hidden,
                    unlocked: unlocked.is_some(),
                    when: unlocked.copied().filter(|&time| time > 0),
                    share: shares.and_then(|shares| shares.get(&listed.id).copied()),
                }
            })
            .collect();
        joined.sort_by(|a, b| {
            let share = |one: &Achievement| one.share.unwrap_or(0.0);
            (b.unlocked, b.when).cmp(&(a.unlocked, a.when)).then(share(b).total_cmp(&share(a)))
        });
        joined
    }
}

// ---- Network ----

fn ask(question: Question, appid: u32, key: &Secret, profile: &str) -> Result<Value, Trouble> {
    match question {
        Question::List => {
            get(question, &format!("ISteamUserStats/GetSchemaForGame/v2/?appid={appid}&l=english"), Some(key))
        }
        Question::Own => {
            let id = account(key, profile)?;
            let path = format!("ISteamUserStats/GetPlayerAchievements/v1/?steamid={id}&appid={appid}");
            get(question, &path, Some(key))
        }
        // Open to everyone, so it does not get the key.
        Question::Shares => {
            get(question, &format!("ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/?gameid={appid}"), None)
        }
    }
}

/// The number of an account, which is looked up once for a custom name.
fn account(key: &Secret, profile: &str) -> Result<u64, Trouble> {
    static KNOWN: Mutex<Option<(String, u64)>> = Mutex::new(None);
    let unknown = || Trouble::Refused(NO_PROFILE.into());
    let name = match parse_profile(profile).ok_or_else(unknown)? {
        Profile::Id(id) => return Ok(id),
        Profile::Name(name) => name,
    };
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    if let Some((_, id)) = known.as_ref().filter(|(known, _)| *known == name) {
        return Ok(*id);
    }
    let answer = get(Question::List, &format!("ISteamUser/ResolveVanityURL/v1/?vanityurl={name}"), Some(key))?;
    let id = answer["response"]["steamid"].as_str().and_then(|id| id.parse().ok()).ok_or_else(unknown)?;
    *known = Some((name, id));
    Ok(id)
}

/// The error itself is left out, as it could repeat what was sent.
fn get(question: Question, path: &str, key: Option<&Secret>) -> Result<Value, Trouble> {
    // The text of a refusal tells a private profile from a wrong key.
    let mut request = agent().get(format!("{API}/{path}")).config().http_status_as_error(false).build();
    if let Some(key) = key {
        request = request.header("x-webapi-key", key.reveal().trim());
    }
    let offline = |_| Trouble::Passing("Could not reach Steam. Check your internet connection.".into());
    let mut answer = request.call().map_err(offline)?;
    let status = answer.status().as_u16();
    let body = answer.body_mut().with_config().limit(ANSWER_LIMIT).read_to_vec().map_err(offline)?;
    judge(question, status, serde_json::from_slice(&body).ok())
}

fn judge(question: Question, status: u16, body: Option<Value>) -> Result<Value, Trouble> {
    let passing = |problem: &str| Err(Trouble::Passing(problem.into()));
    match (status, question) {
        (200, _) => body.ok_or_else(|| Trouble::Passing(UNREADABLE.into())),
        // Steam has no numbers for this game.
        (403, Question::Shares) => Ok(Value::Null),
        (403, Question::Own) if body.is_some_and(|body| body["playerstats"].is_object()) => Err(Trouble::Private),
        (401 | 403, Question::List | Question::Own) => Err(Trouble::Refused(BAD_KEY.into())),
        (429, _) => passing("Steam is getting too many requests."),
        _ => passing("Steam's service has trouble right now."),
    }
}

/// Empty when the game has no achievements. None when this is no answer to the question.
fn parse_list(answer: &Value) -> Option<Vec<Listed>> {
    let game = answer["game"].as_object()?;
    let achievements = game.get("availableGameStats").map_or(&Value::Null, |stats| &stats["achievements"]);
    Some(list(achievements).iter().filter_map(parse_listed).collect())
}

fn parse_listed(entry: &Value) -> Option<Listed> {
    let text = |key: &str| entry[key].as_str().unwrap_or_default().trim().to_owned();
    // Some old addresses have no encryption, though the same place offers it.
    let icon = |key| text(key).replacen("http://", "https://", 1);
    let id = entry["name"].as_str().filter(|id| !id.is_empty())?.to_owned();
    let name = Some(text("displayName")).filter(|name| !name.is_empty()).unwrap_or_else(|| id.clone());
    Some(Listed {
        id,
        name,
        description: text("description"),
        icon: icon("icon"),
        locked_icon: icon("icongray"),
        hidden: entry["hidden"].as_u64() == Some(1),
    })
}

fn parse_own(answer: &Value) -> Option<BTreeMap<String, u64>> {
    let achievements = answer["playerstats"]["achievements"].as_array()?;
    let unlocked = achievements.iter().filter(|entry| entry["achieved"].as_u64() == Some(1));
    Some(
        unlocked
            .filter_map(|entry| {
                Some((entry["apiname"].as_str()?.to_owned(), entry["unlocktime"].as_u64().unwrap_or(0)))
            })
            .collect(),
    )
}

fn parse_shares(answer: &Value) -> BTreeMap<String, f32> {
    let share = |entry: &Value| {
        // Steam sends the number as text, and did not always do so.
        let percent = &entry["percent"];
        let share = percent.as_f64().or_else(|| percent.as_str()?.parse().ok())?;
        (0.0..=100.0).contains(&share).then_some((entry["name"].as_str()?.to_owned(), share as f32))
    };
    list(&answer["achievementpercentages"]["achievements"]).iter().filter_map(share).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;
    use crate::history::tests::game;
    use serde_json::json;

    const NOW: u64 = 1_800_000_000;

    fn answer(question: Question) -> Result<Value, Trouble> {
        Ok(match question {
            Question::List => json!({"game": {"gameName": "Cake", "availableGameStats": {"achievements": [
                {"name": "END", "displayName": "The end", "hidden": 1, "icon": "http://a.example/end.jpg",
                 "icongray": "https://a.example/end-gray.jpg"},
                {"name": "START", "displayName": "The start", "hidden": 0, "description": "Begin",
                 "icon": "https://a.example/start.jpg", "icongray": "https://a.example/start-gray.jpg"},
                {"name": "OLD", "displayName": "", "icon": "https://a.example/old.jpg"},
                {"name": "MIDDLE", "displayName": "Half", "icongray": "https://a.example/half-gray.jpg"},
                {"displayName": "Broken"},
            ]}}}),
            Question::Own => json!({"playerstats": {"success": true, "achievements": [
                {"apiname": "START", "achieved": 1, "unlocktime": 1_700_000_000},
                {"apiname": "OLD", "achieved": 1, "unlocktime": 0},
                {"apiname": "END", "achieved": 0, "unlocktime": 0},
                {"apiname": "MIDDLE", "achieved": 0, "unlocktime": 0},
            ]}}),
            Question::Shares => json!({"achievementpercentages": {"achievements": [
                {"name": "START", "percent": "73.9"}, {"name": "END", "percent": 4.5},
                {"name": "MIDDLE", "percent": "31"}, {"name": "OLD", "percent": "many"},
            ]}}),
        })
    }

    fn names(found: &Achievements) -> Vec<&str> {
        let Achievements::Known(list) = found else { panic!("{found:?}") };
        list.iter().map(|achievement| achievement.name.as_str()).collect()
    }

    #[test]
    fn joins_what_steam_knows() {
        let found = Saved::default().look("me", NOW, false, answer);
        assert_eq!(names(&found), ["The start", "OLD", "Half", "The end"]);
        let Achievements::Known(list) = found else { unreachable!() };
        assert_eq!((list[0].unlocked, list[0].when, list[0].share), (true, Some(1_700_000_000), Some(73.9)));
        assert_eq!((list[0].description.as_str(), list[0].icon.as_str()), ("Begin", "https://a.example/start.jpg"));
        assert_eq!((list[1].unlocked, list[1].when, list[1].share), (true, None, None));
        assert_eq!((list[3].hidden, list[3].unlocked), (true, false));
        assert_eq!(list[3].icon, "https://a.example/end-gray.jpg");
        assert_eq!(parse_list(&answer(Question::List).unwrap()).unwrap()[0].icon, "https://a.example/end.jpg");
    }

    #[test]
    fn asks_no_more_than_necessary() {
        let mut saved = Saved::default();
        let mut asked = |time, news| {
            let mut asked = vec![];
            saved.look("me", time, news, |question| {
                asked.push(question);
                answer(question)
            });
            asked
        };
        assert_eq!(asked(NOW, false), [Question::List, Question::Own, Question::Shares]);
        assert_eq!(asked(NOW + 30, true), []);
        assert_eq!(asked(NOW + OWN_AGE - 1, false), []);
        assert_eq!(asked(NOW + OWN_AGE - 1, true), [Question::Own]);
        assert_eq!(asked(NOW + DAY, false), [Question::Own, Question::Shares]);
        assert_eq!(asked(NOW - DAY, false).len(), 3, "the clock was set back");
    }

    #[test]
    fn games_without_achievements_are_asked_about_once() {
        for nothing in [json!({"game": {}}), json!({"game": {"availableGameStats": {"stats": []}}})] {
            let mut saved = Saved::default();
            let only_list = |question| {
                assert_eq!(question, Question::List);
                Ok(nothing.clone())
            };
            assert_eq!(saved.look("me", NOW, false, only_list), Achievements::None);
            assert_eq!(saved.look("me", NOW + DAY, true, |_| panic!("known already")), Achievements::None);
        }
    }

    #[test]
    fn tells_a_private_profile_from_a_wrong_key() {
        let private = json!({"playerstats": {"error": "Profile is not public", "success": false}});
        assert_eq!(judge(Question::Own, 403, Some(private)), Err(Trouble::Private));
        let refused = Err(Trouble::Refused(BAD_KEY.into()));
        for (question, status) in [(Question::Own, 403), (Question::Own, 401), (Question::List, 403)] {
            assert_eq!(judge(question, status, None), refused);
        }
        assert_eq!(judge(Question::Shares, 403, Some(json!({}))), Ok(Value::Null));
        for (status, body) in [(200, None), (302, None), (400, Some(json!({}))), (429, None), (500, None)] {
            assert!(matches!(judge(Question::Own, status, body), Err(Trouble::Passing(_))), "{status}");
        }

        let mut saved = Saved::default();
        saved.look("me", NOW, false, answer);
        let hidden = |question| if question == Question::Own { Err(Trouble::Private) } else { answer(question) };
        assert_eq!(saved.look("me", NOW + DAY, false, hidden), Achievements::Private);
        assert_eq!(saved.own, None, "what is private now is not kept");
        let refuse = |_| Err(Trouble::Refused(BAD_KEY.into()));
        assert_eq!(saved.look("me", NOW + DAY, false, refuse), Achievements::Refused(BAD_KEY.into()));
        assert_eq!(names(&saved.look("me", NOW + DAY, false, answer)).len(), 4, "corrected settings work at once");
    }

    #[test]
    fn trouble_leaves_the_old_answer_and_steam_alone() {
        let trouble = |_| Err(Trouble::Passing("Later.".into()));
        let mut saved = Saved::default();
        assert_eq!(saved.look("me", NOW, false, trouble), Achievements::Unavailable("Later.".into()));
        let asleep = |_| panic!("too early");
        assert_eq!(saved.look("me", NOW + REST - 1, false, asleep), Achievements::Unavailable("Later.".into()));
        assert_eq!(names(&saved.look("me", NOW + REST, false, answer)).len(), 4);
        assert_eq!(names(&saved.look("me", NOW + DAY, false, trouble)).len(), 4);
        // Without how rare they are, the rest is still worth showing.
        let mut saved = Saved::default();
        let most = |question| if question == Question::Shares { trouble(question) } else { answer(question) };
        assert_eq!(names(&saved.look("me", NOW, false, most)).len(), 4);
    }

    #[test]
    fn another_profile_starts_over() {
        let mut saved = Saved::default();
        saved.look("me", NOW, false, answer);
        let mut asked = vec![];
        saved.look("you", NOW, false, |question| {
            asked.push(question);
            answer(question)
        });
        assert_eq!(asked, [Question::Own]);
    }

    #[test]
    fn needs_a_steam_game_a_key_and_a_profile() {
        let mut config = Config { steam_profile: Some("me".into()), ..Config::default() };
        let mut game = game("steam:7");
        game.steam_appid = Some(7);
        assert_eq!(achievements(&game, &config, false), Achievements::None);
        game.source = Source::Steam;
        assert_eq!(achievements(&game, &config, false), Achievements::NotSetUp);
        config.steam_api_key = Some(Secret::new(" "));
        assert_eq!(achievements(&game, &config, false), Achievements::NotSetUp);
    }

    #[test]
    fn survives_on_disk() {
        let dir = TempDir::new("achievements");
        let path = dir.0.join("7.json");
        let mut saved = Saved::default();
        saved.look("me", NOW, false, answer);
        saved.store(&path);
        assert_eq!(Saved::load(&path), saved);
        std::fs::write(&path, "{ half").unwrap();
        assert_eq!(Saved::load(&path), Saved::default());
    }
}
