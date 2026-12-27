//! What friends get to see, and how Discord wants it written down.
//!
//! Names of files, folders and own programs are private. A title goes out only when it comes from a store.
use crate::meta::Listing;
use crate::model::{Discord, Game, LaunchTarget, Private, Showing, Source};
use serde_json::{Value, json};

/// The name of the logo among the art assets of onlauncher's application on Discord's developer page, such as
/// "logo". While this is None, the small picture is left out.
const LOGO: Option<&str> = None;
/// Discord does not take longer texts, counted the way JavaScript does.
const LONGEST: usize = 128;
/// Longer addresses of pictures are refused.
const LONGEST_ADDRESS: usize = 256;
/// The servers that the pictures of Steam's store are on.
const PICTURES: &str = "https://shared.steamstatic.com/";

/// What friends see on the profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// After the word "Playing".
    pub title: String,
    /// The console or the store.
    pub line: Option<String>,
    /// Web address of the game's cover.
    pub picture: Option<String>,
    /// Words and address of the button that others get to see.
    pub button: Option<(&'static str, String)>,
    /// Whether it says for how long.
    pub timed: bool,
}

impl Shown {
    fn plain(title: impl Into<String>) -> Self {
        Self { title: title.into(), timed: true, ..Self::default() }
    }

    /// While no game runs, for those who want that.
    pub fn browsing() -> Self {
        Self { line: Some("Browsing games".into()), timed: false, ..Self::plain("onlauncher") }
    }
}

/// Programs that nobody else has to know about. Lutris is full of names that people typed themselves, so
/// those count unless a store knows the game too.
fn is_own(game: &Game, listing: Option<&Listing>) -> bool {
    match game.source {
        Source::Local => true,
        // Programs added to Steam by hand.
        Source::Steam => game.steam_appid.is_none(),
        Source::Lutris => listing.is_none(),
        Source::Epic | Source::Gog | Source::Ubisoft | Source::Itch | Source::Amazon | Source::BattleNet => false,
        Source::Emulated | Source::Minecraft | Source::Roblox => false,
    }
}

fn wish(settings: &Discord, game: &Game) -> Showing {
    let kind = if game.source == Source::Emulated { settings.emulated } else { settings.stores };
    settings.games.get(&game.id).copied().unwrap_or(kind)
}

/// Whether the store has to be asked before anything can be said.
pub fn needs_listing(settings: &Discord, game: &Game) -> bool {
    let own = game.source != Source::Lutris && is_own(game, None);
    !own && wish(settings, game) != Showing::Nothing
}

/// None shows nothing at all.
pub fn describe(settings: &Discord, game: &Game, listing: Option<&Listing>) -> Option<Shown> {
    let private = || (settings.private == Private::Neutral).then(|| Shown::plain("a game"));
    let wish = wish(settings, game);
    if wish == Showing::Nothing || is_own(game, listing) {
        return private();
    }
    let chosen = settings.games.contains_key(&game.id);
    let doubtful = match listing {
        Some(listing) => listing.adult,
        // Steam also keeps silent about games for adults, depending on the country.
        None => game.steam_appid.is_some(),
    };
    if doubtful && !chosen {
        return private();
    }
    let title = match (listing, &game.launch) {
        (Some(listing), _) => listing.title.as_str(),
        // The title of a ROM is the name of its file, so only the console is safe to tell.
        (None, LaunchTarget::Rom { system, .. }) if system == "unknown" => return private(),
        (None, LaunchTarget::Rom { .. }) => return Some(Shown::plain(&game.platform)),
        (None, _) if game.source == Source::Emulated => return private(),
        // Its title is what the user called the instance.
        (None, _) if game.source == Source::Minecraft => "Minecraft",
        // Never the user's own name for it, which can say anything.
        (None, _) => game.original_title(),
    };
    if wish == Showing::Title {
        return Some(Shown::plain(title));
    }
    let line = if game.source == Source::Emulated { &game.platform } else { game.source.label() };
    Some(Shown {
        title: title.to_owned(),
        line: Some(line.to_owned()),
        picture: listing.and_then(|listing| listing.picture.clone()),
        button: game.steam_appid.map(|id| ("View on Steam", format!("https://store.steampowered.com/app/{id}/"))),
        timed: true,
    })
}

/// The same activity in several ways, best first. The documentation of the local connection does not say
/// which fields it takes, and other programs that speak its language take fewer.
pub fn forms(shown: &Shown, start: Option<u64>) -> Vec<Value> {
    let title = fitting(&shown.title);
    let line = shown.line.as_deref().map(fitting);
    let mut plain = json!({ "type": 0, "details": title });
    if let Some(start) = start {
        plain["timestamps"] = json!({ "start": start });
    }
    let mut full = plain.clone();
    if let Some(line) = &line {
        full["state"] = json!(line);
    }
    // Puts the title in the member list in place of "onlauncher".
    full["status_display_type"] = json!(2);
    let simple = full.clone();

    let picture = shown.picture.as_deref().filter(|url| url.starts_with(PICTURES) && url.len() <= LONGEST_ADDRESS);
    if let Some(assets) = pictures(picture, LOGO, &title) {
        full["assets"] = assets;
    }
    if let Some((label, url)) = &shown.button {
        full["buttons"] = json!([{ "label": label, "url": url }]);
    }

    let mut named = full.clone();
    named["name"] = json!(title);
    named["status_display_type"] = json!(0);
    if let Some(fields) = named.as_object_mut() {
        fields.remove("state");
        fields.remove("details");
        if let Some(line) = line {
            fields.insert("details".into(), json!(line));
        }
    }
    vec![named, full, simple, plain]
}

/// The logo is in the corner of the game's picture, or stands alone.
fn pictures(cover: Option<&str>, logo: Option<&str>, title: &str) -> Option<Value> {
    Some(match (cover, logo) {
        (Some(cover), Some(logo)) => json!({
            "large_image": cover, "large_text": title,
            "small_image": logo, "small_text": "onlauncher",
        }),
        (Some(cover), None) => json!({ "large_image": cover, "large_text": title }),
        (None, Some(logo)) => json!({ "large_image": logo, "large_text": "onlauncher" }),
        (None, None) => return None,
    })
}

/// Whether Discord took over the title as the name. If not, the title would be nowhere to be seen.
pub fn took_name(asked: &Value, answer: &Value) -> bool {
    let name = |value: &Value| value["name"].as_str().map(|name| name.trim().to_owned());
    asked["name"].is_null() || name(asked) == name(answer)
}

/// One line of 2 to 128 characters.
fn fitting(text: &str) -> String {
    let mut length = 0;
    let line = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty());
    let line = line.collect::<Vec<_>>().join(" ");
    let short: String = line
        .chars()
        .take_while(|c| {
            length += c.len_utf16();
            length <= LONGEST
        })
        .collect();
    format!("{short:<2}")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn game(source: Source, title: &str) -> Game {
        let launch = match source {
            Source::Emulated => {
                LaunchTarget::Rom { path: "/home/nobody/secret/Crab (USA).iso".into(), system: "ps2".into() }
            }
            _ => LaunchTarget::Uri(String::new()),
        };
        Game {
            id: "one".into(),
            title: title.into(),
            source,
            platform: if source == Source::Emulated { "PlayStation 2" } else { "PC" }.into(),
            launch,
            install_dir: Some("/home/nobody/secret".into()),
            steam_appid: (source == Source::Steam).then_some(7),
            cover: Some("/home/nobody/secret/cover.png".into()),
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        }
    }

    pub fn listing(title: &str) -> Listing {
        let picture = Some(format!("{PICTURES}store_item_assets/steam/apps/7/library_600x900.jpg"));
        Listing { appid: 7, title: title.into(), adult: false, picture }
    }

    #[test]
    fn a_store_game_shows_everything() {
        let shown = describe(&Discord::default(), &game(Source::Steam, "x"), Some(&listing("Crab Cakes"))).unwrap();
        let forms = forms(&shown, Some(5));
        let best = &forms[0];
        assert_eq!((&best["name"], &best["details"]), (&json!("Crab Cakes"), &json!("Steam")));
        assert_eq!(best["assets"]["large_image"], json!(listing("").picture));
        assert_eq!(best["buttons"][0]["url"], "https://store.steampowered.com/app/7/");
        assert_eq!(best["timestamps"]["start"], 5);
        // Without a name, the title has to stand somewhere else.
        assert_eq!((&forms[1]["details"], &forms[1]["state"]), (&json!("Crab Cakes"), &json!("Steam")));
        assert_eq!((&forms[1]["name"], &forms[1]["status_display_type"]), (&Value::Null, &json!(2)));
        assert_eq!(forms[3], json!({ "type": 0, "details": "Crab Cakes", "timestamps": { "start": 5 } }));
    }

    #[test]
    fn title_only_is_only_the_title() {
        let settings = Discord { stores: Showing::Title, ..Discord::default() };
        let shown = describe(&settings, &game(Source::Steam, "x"), Some(&listing("Crab Cakes")));
        assert_eq!(shown, Some(Shown::plain("Crab Cakes")));
    }

    #[test]
    fn own_names_never_go_out() {
        let everything = Discord { games: [("one".into(), Showing::Everything)].into(), ..Discord::default() };
        for (source, known, title) in [
            (Source::Steam, true, "Crab Cakes"),
            (Source::Steam, false, "Crab"),
            (Source::Epic, false, "Crab"),
            (Source::Emulated, true, "Crab Cakes"),
            (Source::Minecraft, false, "Minecraft"),
        ] {
            let renamed = Game { title: "Secret name".into(), original: Some("Crab".into()), ..game(source, "") };
            let listing = known.then(|| listing("Crab Cakes"));
            let shown = describe(&everything, &renamed, listing.as_ref()).unwrap();
            assert_eq!(shown.title, title);
            assert!(!forms(&shown, None).iter().any(|form| form.to_string().contains("Secret")));
        }
    }

    #[test]
    fn nothing_private_goes_out() {
        let neutral = Discord { private: Private::Neutral, ..Discord::default() };
        let mut shortcut = game(Source::Steam, "Secret tool");
        shortcut.steam_appid = None;
        for own in [shortcut, game(Source::Local, "secret.exe"), game(Source::Lutris, "Secret thing")] {
            assert_eq!(describe(&Discord::default(), &own, None), None);
            assert_eq!(describe(&neutral, &own, None), Some(Shown::plain("a game")));
            // Not even when somebody edits the settings by hand.
            let games = [("one".to_owned(), Showing::Everything)].into();
            assert_eq!(describe(&Discord { games, ..Discord::default() }, &own, None), None);
        }
        assert!(!needs_listing(&neutral, &game(Source::Local, "secret.exe")));

        let rom = describe(&neutral, &game(Source::Emulated, "Crab (USA) secret"), None).unwrap();
        assert_eq!(rom, Shown::plain("PlayStation 2"));
        for form in forms(&rom, None) {
            assert!(!form.to_string().to_lowercase().contains("secret") && !form.to_string().contains("USA"));
        }
        let mut unknown = game(Source::Emulated, "secret");
        unknown.launch = LaunchTarget::Rom { path: "/x".into(), system: "unknown".into() };
        assert_eq!(describe(&neutral, &unknown, None), Some(Shown::plain("a game")));
    }

    #[test]
    fn a_known_rom_goes_by_its_real_name() {
        let shown =
            describe(&Discord::default(), &game(Source::Emulated, "crab (USA)"), Some(&listing("Crab"))).unwrap();
        assert_eq!((shown.title.as_str(), shown.line.as_deref()), ("Crab", Some("PlayStation 2")));
        assert_eq!(shown.button, None);
    }

    #[test]
    fn hides_games_for_adults_and_chosen_games() {
        let steam = game(Source::Steam, "x");
        let adult = Listing { adult: true, ..listing("x") };
        assert_eq!(describe(&Discord::default(), &steam, Some(&adult)), None);
        // Nobody could say what kind of game it is.
        assert_eq!(describe(&Discord::default(), &steam, None), None);
        let with = |showing| Discord { games: [("one".to_owned(), showing)].into(), ..Discord::default() };
        assert!(describe(&with(Showing::Everything), &steam, Some(&adult)).is_some());
        assert_eq!(describe(&with(Showing::Nothing), &steam, Some(&listing("x"))), None);
        assert!(!needs_listing(&with(Showing::Nothing), &steam));
    }

    #[test]
    fn only_public_pictures() {
        for bad in [
            "/home/nobody/cover.png",
            "file:///x.png",
            "http://shared.steamstatic.com/x.png",
            "https://example.com/x.png",
        ] {
            let shown = Shown { picture: Some(bad.into()), ..Shown::plain("Crab") };
            assert!(!forms(&shown, None).iter().any(|form| form.to_string().contains(bad)));
        }
        let both = pictures(Some("cover"), Some("logo"), "Crab").unwrap();
        assert_eq!((&both["large_image"], &both["small_image"]), (&json!("cover"), &json!("logo")));
        assert!(pictures(Some("cover"), None, "Crab").unwrap()["small_image"].is_null());
        assert_eq!(pictures(None, Some("logo"), "Crab").unwrap()["large_image"], "logo");
        assert_eq!(pictures(None, None, "Crab"), None);
    }

    #[test]
    fn texts_fit() {
        assert_eq!(fitting("X"), "X ");
        assert_eq!(fitting(" a\n\tb\0 "), "a b");
        assert_eq!(fitting(&"é".repeat(300)).chars().count(), 128);
        assert_eq!(fitting(&"🦀".repeat(300)).chars().count(), 64);
    }

    #[test]
    fn notices_an_ignored_name() {
        let asked = json!({ "name": "X " });
        assert!(took_name(&asked, &json!({ "name": "X" })));
        assert!(!took_name(&asked, &json!({ "name": "onlauncher" })));
        assert!(!took_name(&asked, &json!({ "name": "" })) && !took_name(&asked, &Value::Null));
        assert!(took_name(&json!({ "details": "X" }), &Value::Null));
    }
}
