//! Where games keep their saves, as collected by the players of PCGamingWiki and compiled by the Ludusavi project:
//! <https://github.com/mtkennerly/ludusavi-manifest>. Downloaded only when somebody looks for saves.
//!
//! The file has 18 MB of YAML that a program wrote, so it is read line by line for the one game that matters.
use crate::meta;
use crate::model::*;
use std::time::Duration;

const URL: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/refs/heads/data/data/manifest.yaml";
const NAME: &str = "saves.yaml";
const AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const LIMIT: u64 = 64 << 20;

/// One place where a game keeps saves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// Starts with a placeholder such as `<home>`, and can hold `*`.
    pub path: String,
    /// It only counts where one of these fits. Without any it always does.
    pub when: Vec<When>,
    pub save: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct When {
    pub os: Option<String>,
    pub store: Option<String>,
}

/// Blocking. In a `hurry`, as when a game is about to start, only what was downloaded before is used.
pub fn places(game: &Game, hurry: bool) -> Result<Vec<Place>, String> {
    if hurry && !meta::cache_dir().join(NAME).is_file() {
        return Err("onlauncher has not looked for the saves of this game yet.".into());
    }
    let age = if hurry { Duration::MAX } else { AGE };
    // An answer that is far too short is an error page.
    let whole = |text: &str| text.len() > 1 << 20 && text.contains("\n  files:\n");
    let text = meta::cached_text(NAME, age, URL, LIMIT, whole)?;
    Ok(look_up(&text, game.steam_appid, game.original_title()))
}

/// By Steam number, or else by a title that only one game has.
fn look_up(text: &str, appid: Option<u32>, title: &str) -> Vec<Place> {
    let entries = || Entries(text);
    let by_number = appid.and_then(|appid| entries().find(|(_, body)| steam_id(body) == Some(appid)));
    let body = match by_number {
        Some((_, body)) => Some(body),
        None => {
            let wanted = meta::match_key(title);
            let mut same =
                entries().filter(|(name, _)| !wanted.is_empty() && meta::match_key(&unquote(name)) == wanted);
            match (same.next(), same.next()) {
                (Some((_, body)), None) => Some(body),
                _ => None,
            }
        }
    };
    body.map(save_places).unwrap_or_default()
}

/// The name of each game, and the lines about it.
struct Entries<'a>(&'a str);

impl<'a> Iterator for Entries<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.0.is_empty() {
                return None;
            }
            let (line, rest) = self.0.split_once('\n').unwrap_or((self.0, ""));
            self.0 = rest;
            let Some(name) = line.trim_end().strip_suffix(':').filter(|_| !line.starts_with([' ', '#', '-'])) else {
                continue;
            };
            let mut end = 0;
            for line in rest.split_inclusive('\n') {
                if !line.starts_with(' ') && !line.trim().is_empty() {
                    break;
                }
                end += line.len();
            }
            let (body, rest) = rest.split_at(end);
            self.0 = rest;
            return Some((name, body));
        }
    }
}

fn steam_id(body: &str) -> Option<u32> {
    let mut lines = body.lines().skip_while(|line| line.trim_end() != "  steam:").skip(1);
    lines.next()?.strip_prefix("    id:")?.trim().parse().ok()
}

fn save_places(body: &str) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    let lines = body.lines().skip_while(|line| line.trim_end() != "  files:").skip(1);
    let mut list = "";
    for line in lines {
        let text = line.trim();
        match line.len() - line.trim_start().len() {
            _ if text.is_empty() => {}
            0..=2 => break,
            4 => {
                let key = text.strip_suffix(": {}").or(text.strip_suffix(':')).unwrap_or(text);
                places.push(Place { path: unquote(key), ..Place::default() });
                list = "";
            }
            6 => list = text,
            _ => {
                let Some(place) = places.last_mut() else { continue };
                let (item, new) = text.strip_prefix("- ").map_or((text, false), |item| (item, true));
                match list {
                    "tags:" => place.save |= item == "save",
                    "when:" => {
                        if new || place.when.is_empty() {
                            place.when.push(When::default());
                        }
                        if let (Some(when), Some((key, value))) = (place.when.last_mut(), item.split_once(':')) {
                            match key {
                                "os" => when.os = Some(unquote(value.trim())),
                                "store" => when.store = Some(unquote(value.trim())),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    places.retain(|place| place.save);
    places
}

fn unquote(text: &str) -> String {
    if let Some(inner) = text.strip_prefix('\'').and_then(|text| text.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    // In double quotes, this file escapes the way JSON does.
    if text.starts_with('"')
        && let Ok(inner) = serde_json::from_str(text)
    {
        return inner;
    }
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"---
"\"Cake\": The Game":
  steam:
    id: 9
Cake:
  cloud:
    steam: true
  files:
    "<home>/Cake/Saves":
      tags:
        - config
        - save
      when:
        - os: windows
          store: steam
        - os: linux
    "<base>/settings.ini":
      tags:
        - config
    <base>/data:
      tags:
        - save
  installDir:
    Cake: {}
  steam:
    id: 10
"Twin":
  files:
    <base>/one:
      tags:
        - save
'Twin!':
  files:
    <base>/two:
      tags:
        - save
"#;

    #[test]
    fn finds_the_places_of_one_game() {
        let found = look_up(TEXT, Some(10), "Renamed");
        assert_eq!(found, look_up(TEXT, None, "CAKE"));
        assert_eq!(found, look_up(TEXT, Some(77), "Cake"));
        let paths: Vec<_> = found.iter().map(|place| place.path.as_str()).collect();
        assert_eq!(paths, ["<home>/Cake/Saves", "<base>/data"]);
        let when = |os: &str, store: Option<&str>| When { os: Some(os.into()), store: store.map(Into::into) };
        assert_eq!(found[0].when, [when("windows", Some("steam")), when("linux", None)]);
        assert!(found[1].when.is_empty());
    }

    #[test]
    fn does_not_guess() {
        assert!(look_up(TEXT, None, "Twin").is_empty());
        assert!(look_up(TEXT, None, "").is_empty());
        assert!(look_up(TEXT, None, "\"Cake\": The Game").is_empty());
        for cut in (0..TEXT.len()).filter(|at| TEXT.is_char_boundary(*at)) {
            look_up(&TEXT[..cut], Some(10), "Cake");
        }
    }

    /// Reads the real list: `cargo test real_list -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_list() {
        let text = meta::cached_text(NAME, AGE, URL, LIMIT, |text| text.len() > 1 << 20).unwrap();
        let begun = std::time::Instant::now();
        let found = look_up(&text, Some(1_313_140), "");
        println!("{:?} {found:#?}", begun.elapsed());
        assert!(found.iter().any(|place| place.path.ends_with("Cult Of The Lamb/saves")));
        let begun = std::time::Instant::now();
        assert!(look_up(&text, None, "Celeste").iter().any(|place| place.path == "<base>/Saves/*.celeste"));
        println!("By title: {:?}", begun.elapsed());
    }
}
