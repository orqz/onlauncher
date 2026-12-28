//! Pictures from Steam for games without any, such as programs that the user added. Each game is looked up once, and
//! the result is kept.
use super::*;
use crate::files::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const INDEX: &str = "found.json";
/// Similar games to choose from when none is surely the same.
const CHOICES: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Found {
    /// The title that was looked up. A new title is looked up again.
    title: String,
    /// None when no game on Steam is surely the same.
    appid: Option<u32>,
    art: OwnArt,
}

/// By game id.
type Index = BTreeMap<String, Found>;

#[derive(Clone, Debug, PartialEq)]
pub struct Alike {
    pub appid: u32,
    pub title: String,
    pub cover: Option<PathBuf>,
}

fn load() -> Index {
    let text = fs::read(cache_dir().join(INDEX)).ok();
    text.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn dir() -> PathBuf {
    cache_dir().join("found")
}

/// The Steam id that was found or chosen for a game, or None in it when it is not on Steam.
pub(super) fn known(game: &Game) -> Option<Option<u32>> {
    let index = load();
    index.get(&game.id).filter(|found| found.title == game.original_title()).map(|found| found.appid)
}

/// The saved result for a game, if its title is still the one that was looked up.
fn answer<'a>(index: &'a Index, game: &Game, config: &Config) -> Option<&'a Found> {
    let said = config.library.on_steam.get(&game.id).map(|appid| Some(*appid).filter(|appid| *appid > 0));
    let found = index.get(&game.id).filter(|found| found.title == game.original_title());
    found.filter(|found| said.is_none_or(|said| said == found.appid))
}

fn add_found(game: &mut Game, found: &Found) {
    let there = |path: &Option<PathBuf>| path.clone().filter(|path| path.is_file());
    game.steam_appid = game.steam_appid.or(found.appid);
    // Pictures beside the game win.
    game.cover = game.cover.take().or_else(|| there(&found.art.cover));
    game.hero = game.hero.take().or_else(|| there(&found.art.hero));
    game.logo = game.logo.take().or_else(|| there(&found.art.logo));
}

/// Gives games the pictures that were found before.
pub(crate) fn add_saved(games: &mut [Game], config: &Config) {
    let index = load();
    for game in games {
        if let Some(found) = answer(&index, game, config) {
            add_found(game, found);
        }
    }
}

/// The games that were not looked up yet.
pub fn missing<'a>(games: &'a [Game], config: &Config) -> Vec<&'a Game> {
    let index = load();
    let bare = games.iter().filter(|game| {
        game.steam_appid.is_none()
            && (game.cover.is_none() || game.hero.is_none())
            && !matches!(game.source, Source::Steam | Source::Minecraft | Source::Roblox)
    });
    bare.filter(|game| answer(&index, game, config).is_none()).collect()
}

/// Looks for the pictures of a game and sets them. An error means that Steam did not answer. Blocking.
pub fn find(game: &mut Game, config: &Config) -> Result<(), String> {
    let appid = match config.library.on_steam.get(&game.id) {
        Some(0) => None,
        Some(appid) => Some(*appid),
        None => details::look_on_steam(game)?,
    };
    let art = appid.map(pictures).unwrap_or_default();
    let found = Found { title: game.original_title().to_owned(), appid, art };
    add_found(game, &found);
    // One thread at a time, as the other one may be looking for another game.
    static WRITING: Mutex<()> = Mutex::new(());
    let _turn = WRITING.lock();
    let mut index = load();
    index.insert(game.id.clone(), found);
    let text = serde_json::to_vec(&index).map_err(|error| error.to_string())?;
    write_atomic(&cache_dir().join(INDEX), &text).map_err(|_| "The pictures could not be saved.".to_owned())
}

/// In the usual size. The [`Sharpener`] fetches larger ones when they are needed.
fn pictures(appid: u32) -> OwnArt {
    let addresses = sharp::addresses(&[appid]).remove(&appid).unwrap_or_default();
    let small = |urls: Vec<String>| urls.into_iter().rev().collect();
    let wanted = [small(addresses.cover), small(addresses.hero), small(sharp::logo_urls(appid, None))];
    let mut pictures = download_to(&dir(), &wanted).into_iter();
    let mut next = || pictures.next().flatten();
    OwnArt { cover: next(), hero: next(), logo: next() }
}

/// Games on Steam with a title like that of this game, for the user to choose from. Blocking.
pub fn alike(game: &Game) -> Result<Vec<Alike>, String> {
    let found = if details::is_personal(game, &game.title) { vec![] } else { details::search(&game.title)? };
    let found = suitable(game, found);
    let ids: Vec<u32> = found.iter().map(|(appid, _)| *appid).take(CHOICES).collect();
    let mut known = sharp::addresses(&ids);
    let wanted: Vec<Vec<String>> = ids
        .iter()
        .map(|id| known.remove(id).map(|urls| urls.cover.into_iter().rev().collect()).unwrap_or_default())
        .collect();
    let covers = download_to(&dir(), &wanted);
    let alike = found.into_iter().zip(covers).map(|((appid, title), cover)| Alike { appid, title, cover });
    Ok(alike.filter(|one| one.cover.is_some()).collect())
}

/// Without soundtracks and add-ons, and without games for adults unless this is one.
fn suitable(game: &Game, mut found: Vec<(u32, String)>) -> Vec<(u32, String)> {
    let ids: Vec<u32> = found.iter().map(|(appid, _)| *appid).collect();
    let about = browse::look_up(
        &ids,
        "kind",
        &serde_json::json!({}),
        |item| serde_json::json!({ "type": item["type"], "for": item["content_descriptorids"] }),
    );
    found.retain(|(appid, title)| {
        about.get(appid).is_none_or(|about| is_suitable(about, match_key(title) == match_key(&game.title)))
    });
    found
}

fn is_suitable(about: &Value, same_title: bool) -> bool {
    // Steam's numbers for games and programs.
    let whole = matches!(number(&about["type"]), None | Some(0.0 | 6.0));
    whole && (same_title || !listing::is_adult(&about["for"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, titled};

    #[test]
    fn offers_only_what_could_be_meant() {
        let about = |kind: u32, ids: &[u32]| serde_json::json!({ "type": kind, "for": ids });
        assert!(is_suitable(&about(0, &[1, 5]), false) && is_suitable(&about(6, &[]), false));
        assert!(!is_suitable(&about(11, &[]), true) && !is_suitable(&about(4, &[]), true));
        assert!(!is_suitable(&about(0, &[3]), false) && is_suitable(&about(0, &[3]), true));
        assert!(is_suitable(&Value::Null, false));
    }

    #[test]
    fn what_was_found_stays_and_nothing_replaces_the_users_own() {
        let dir = TempDir::new("found");
        let own = dir.file("cover.png", "x");
        let (cover, hero) = (dir.file("a.jpg", "x"), dir.file("b.jpg", "x"));
        let art = OwnArt { cover: Some(cover.clone()), hero: Some(hero.clone()), logo: Some(dir.0.join("gone.png")) };
        let found = Found { title: "Cake".into(), appid: Some(7), art };
        let mut config = Config::default();
        let index = Index::from([("test".to_owned(), found.clone())]);
        let game = titled("Cake", Source::Local, "PC", None);
        let known = |game: &Game, config: &Config| answer(&index, game, config).is_some();
        assert!(known(&game, &config));
        // The user's own name for a game does not lead to another look, but another program in its place does.
        assert!(known(&Game { title: "Mine".into(), original: Some("Cake".into()), ..game.clone() }, &config));
        assert!(!known(&titled("Bread", Source::Local, "PC", None), &config));
        config.library.on_steam.insert("test".into(), 0);
        assert!(!known(&game, &config), "the user said that it is another one");
        config.library.on_steam.insert("test".into(), 7);
        assert!(known(&game, &config));

        let mut bare = game.clone();
        add_found(&mut bare, &found);
        assert_eq!(
            (bare.steam_appid, bare.cover, bare.hero, bare.logo),
            (Some(7), Some(cover), Some(hero.clone()), None)
        );
        let mut game_with_art = Game { cover: Some(own.clone()), ..game };
        add_found(&mut game_with_art, &found);
        assert_eq!((game_with_art.cover, game_with_art.hero), (Some(own), Some(hero)));
    }
}
