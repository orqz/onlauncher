//! Pages about a game that people look for while they play.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub name: &'static str,
    pub url: String,
}

/// Uses only what is known already, so it asks nobody.
pub fn links(game: &Game) -> Vec<Link> {
    let link = |name, url| Link { name, url };
    let title = if game.source == Source::Emulated {
        without_tags(game.original_title())
    } else {
        game.original_title().to_owned()
    };
    let mut links = Vec::new();
    let wiki = "https://www.pcgamingwiki.com";
    match game.steam_appid {
        Some(id) => {
            // The wiki's own address for looking a game up by its Steam number.
            links.push(link("PCGamingWiki", format!("{wiki}/api/appid.php?appid={id}")));
            if cfg!(target_os = "linux") {
                links.push(link("ProtonDB", format!("https://www.protondb.com/app/{id}")));
            }
            links.push(link("Guides", format!("https://steamcommunity.com/app/{id}/guides/")));
            links.push(link("Steam store", format!("{STEAM}/app/{id}/")));
        }
        None if game.source != Source::Emulated && !match_key(&title).is_empty() => {
            links.push(link("PCGamingWiki", format!("{wiki}/w/index.php?search={}", encode(&title))));
        }
        None => {}
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_never_change_the_address() {
        let mut game = Game {
            id: "x".into(),
            title: "Cake & Tea?".into(),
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
        assert_eq!(links(&game)[0].url, "https://www.pcgamingwiki.com/w/index.php?search=Cake%20%26%20Tea%3F");
        game.steam_appid = Some(10);
        assert!(links(&game).iter().all(|link| link.url.starts_with("https://") && link.url.contains("10")));
        (game.steam_appid, game.source) = (None, Source::Emulated);
        assert!(links(&game).is_empty());
    }
}
