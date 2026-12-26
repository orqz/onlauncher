//! Finds the game that somebody means, for `onlauncher --play`.
use crate::meta::match_key;
use crate::model::Game;

/// By id, or by title: the exact one, else the only one that starts with these words, else the only one that has
/// them. The error is a sentence for the user.
pub fn pick<'a>(games: &'a [Game], wanted: &str) -> Result<&'a Game, String> {
    if let Some(game) = games.iter().find(|game| game.id == wanted) {
        return Ok(game);
    }
    let key = match_key(wanted);
    let none = || format!("There is no game called \"{}\".", wanted.trim());
    if key.is_empty() {
        return Err(none());
    }
    let fits: [fn(&str, &str) -> bool; 3] =
        [|title, key| title == key, |title, key| title.starts_with(key), |title, key| title.contains(key)];
    for fits in fits {
        let named =
            |game: &&Game| [&game.title, game.original_title()].iter().any(|title| fits(&match_key(title), &key));
        let found: Vec<_> = games.iter().filter(named).collect();
        match found[..] {
            [] => {}
            [game] => return Ok(game),
            // The same game from two stores.
            [first, ..] if found.iter().all(|game| match_key(&game.title) == match_key(&first.title)) => {
                return Ok(first);
            }
            _ => {
                let names: Vec<_> = found.iter().take(5).map(|game| game.title.as_str()).collect();
                return Err(format!("Several games fit \"{}\": {}.", wanted.trim(), names.join(", ")));
            }
        }
    }
    Err(none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LaunchTarget, Source};

    #[test]
    fn finds_what_is_meant_or_asks() {
        let game = |id: &str, title: &str| Game {
            id: id.into(),
            title: title.into(),
            source: Source::Local,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let games = [
            game("steam:1", "Cake"),
            game("steam:2", "Cake 2"),
            game("epic:3", "Pokémon Tea"),
            game("gog:4", "Cake 2"),
        ];
        let id = |wanted: &str| pick(&games, wanted).map(|game| game.id.as_str());
        assert_eq!((id("gog:4"), id("cake"), id("CAKE-2")), (Ok("gog:4"), Ok("steam:1"), Ok("steam:2")));
        assert_eq!((id("pokemon"), id("tea")), (Ok("epic:3"), Ok("epic:3")));
        assert!(id("ca").unwrap_err().contains("Several") && id("ake2").is_ok());
        assert!(id("pie").is_err() && id("").is_err() && id("!").is_err());
    }
}
