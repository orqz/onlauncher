//! What the Steam store says about a game, and finding the game there.
use super::*;
use crate::files::hash;

const SCREENSHOTS: usize = 7;

/// Blocking; call from a background thread.
pub fn details(game: &Game) -> Result<Details, String> {
    let appid = sure_appid(game)?;
    let app = steam_app(appid)?;

    let mut details = parse_details(appid, &app);
    if let Some((percent, total)) = steam_reviews(appid) {
        details.steam_positive = Some(percent);
        details.steam_reviews = Some(total);
    }

    // Each entry lists candidates for one picture, best first.
    let art = |keys: &[&str]| keys.iter().map(|k| text(&app[*k])).collect::<Vec<_>>();
    let addresses = sharp::addresses(&[appid]).remove(&appid).unwrap_or_default();
    // The normal size does until the [`Sharpener`] brings the sharp one.
    let mut cover: Vec<_> = addresses.cover.into_iter().rev().collect();
    cover.extend(art(&["header_image"]));
    let mut hero: Vec<_> = addresses.hero.into_iter().rev().collect();
    hero.extend(art(&["background_raw", "background", "header_image"]));
    if on_disk(&game.cover) {
        cover.clear();
    }
    if on_disk(&game.hero) {
        hero.clear();
    }
    let mut wanted = vec![cover, hero];
    wanted.extend(screenshot_urls(&app).into_iter().map(|url| vec![url]));

    let mut images = download_all(&wanted).into_iter();
    details.cover = images.next().flatten();
    details.hero = images.next().flatten();
    details.screenshots = images.flatten().collect();
    Ok(details)
}

/// The Metacritic score of any Steam game and its share of positive reviews. Blocking.
pub fn scores(appid: u32) -> (Option<u32>, Option<u32>) {
    let app = steam_app(appid).unwrap_or_default();
    let positive = steam_reviews(appid).map(|(percent, _)| percent);
    (score(&app["metacritic"]["score"]), positive)
}

fn on_disk(path: &Option<PathBuf>) -> bool {
    path.as_ref().is_some_and(|p| p.is_file())
}

pub(super) fn steam_app(appid: u32) -> Result<Value, String> {
    let key = appid.to_string();
    let url = format!("{STEAM}/api/appdetails?appids={appid}&cc=us&l=en");
    let mut raw = cached_json(&format!("details-{appid}.json"), WEEK, &url, |v| v[&key]["data"].is_object())?;
    Ok(raw[&key]["data"].take())
}

/// Percentage of positive reviews and their total; None if Steam won't say.
fn steam_reviews(appid: u32) -> Option<(u32, u32)> {
    let summary = format!("{STEAM}/appreviews/{appid}?json=1&language=all&purchase_type=all&num_per_page=0");
    let histogram = format!("{STEAM}/appreviewhistogram/{appid}?l=en");
    let name = format!("reviews-{appid}.json");
    let usable = |v: &Value| parse_reviews(v).is_some();
    // The summary is not always served, but the store's review graph adds up to the same.
    cached_json(&name, WEEK, &summary, usable)
        .or_else(|_| cached_json(&name, WEEK, &histogram, usable))
        .ok()
        .and_then(|v| parse_reviews(&v))
}

fn parse_reviews(raw: &Value) -> Option<(u32, u32)> {
    let summary = &raw["query_summary"];
    let (positive, total) = if summary.is_object() {
        (number(&summary["total_positive"])?, number(&summary["total_reviews"])?)
    } else {
        let sum = |key: &str| -> f64 { list(&raw["results"]["rollups"]).iter().filter_map(|r| number(&r[key])).sum() };
        let up = sum("recommendations_up");
        (up, up + sum("recommendations_down"))
    };
    (total > 0.0).then(|| ((positive / total * 100.0).round() as u32, total as u32))
}

fn parse_details(appid: u32, app: &Value) -> Details {
    let release = &app["release_date"];
    Details {
        description: text(&app["short_description"]),
        developer: list(&app["developers"]).iter().map(text).collect::<Vec<_>>().join(", "),
        release_date: match text(&release["date"]) {
            date if date.is_empty() && release["coming_soon"] == true => "Coming soon".into(),
            date => date,
        },
        genres: list(&app["genres"]).iter().map(|g| text(&g["description"])).filter(|g| !g.is_empty()).collect(),
        controller: match text(&app["controller_support"]).as_str() {
            "full" => Some("Full controller support".into()),
            "partial" => Some("Partial controller support".into()),
            _ => None,
        },
        metacritic: score(&app["metacritic"]["score"]),
        trailer_url: (!list(&app["movies"]).is_empty()).then(|| format!("{STEAM}/app/{appid}/")),
        trailer: trailer::address(app),
        ..Details::default()
    }
}

fn screenshot_urls(app: &Value) -> Vec<String> {
    let shots = list(&app["screenshots"]).iter();
    shots.map(|s| text(&s["path_full"])).take(SCREENSHOTS).collect()
}

/// The game's own Steam id, or that of a match found by title and checked.
pub(super) fn sure_appid(game: &Game) -> Result<u32, String> {
    if let Some(id) = game.steam_appid {
        return Ok(id);
    }
    // These are places to play in, with titles of the user's own.
    if matches!(game.source, Source::Minecraft | Source::Roblox) {
        return Err(no_match(game.original_title()));
    }
    let id = find_appid(game)?;
    if is_plausible(game, &steam_app(id)?) { Ok(id) } else { Err(no_match(game.original_title())) }
}

/// Looks a title up in the Steam store, accepting only one unmistakable match.
fn find_appid(game: &Game) -> Result<u32, String> {
    let emulated = game.source == Source::Emulated;
    // ROM names carry region tags such as "(USA)".
    let title = if emulated { without_tags(game.original_title()) } else { game.original_title().to_owned() };
    if match_key(&title).is_empty() {
        return Err(no_match(game.original_title()));
    }
    let url = format!("{STEAM}/api/storesearch/?term={}&cc=us&l=en", encode(&title));
    let name = format!("search-{:016x}.json", hash(&title));
    let found = cached_json(&name, WEEK, &url, |v| v["items"].is_array())?;
    let titles: Vec<String> = list(&found["items"]).iter().map(|i| text(&i["name"])).collect();
    match matching(&title, &titles, emulated)[..] {
        [index] => number(&found["items"][index]["id"]).map(|id| id as u32),
        _ => None,
    }
    .ok_or_else(|| no_match(game.original_title()))
}

fn no_match(title: &str) -> String {
    format!("No sure match for \"{title}\" on Steam, so there are no extra details.")
}

/// Second check on a match found by title alone.
fn is_plausible(game: &Game, app: &Value) -> bool {
    if text(&app["type"]) != "game" {
        return false;
    }
    if game.source != Source::Emulated {
        return true;
    }
    // Remakes often reuse a title: "God of War" on PS2 is not the 2018 game.
    let year = year_in(&text(&app["release_date"]["date"]));
    matches!((year, last_year(&game.platform)), (Some(year), Some(last)) if year <= last)
}

/// Roughly when a console stopped getting games. None for unknown systems.
pub(super) fn last_year(platform: &str) -> Option<u32> {
    // Longer names come before the names they contain.
    const YEARS: &[(&str, u32)] = &[
        ("playstation5", 2100),
        ("playstation4", 2100),
        ("playstation3", 2017),
        ("playstation2", 2013),
        ("playstationvita", 2020),
        ("playstationportable", 2014),
        ("playstation", 2004),
        ("psp", 2014),
        ("switch", 2100),
        ("wiiu", 2017),
        ("wii", 2013),
        ("gamecube", 2007),
        ("3ds", 2020),
        ("nintendods", 2013),
        ("xbox360", 2016),
        ("xbox", 2008),
        ("dreamcast", 2002),
        ("arcade", 2010),
    ];
    let key = match_key(platform);
    // Older systems predate Steam itself, so any match there is a re-release.
    YEARS.iter().find(|(name, _)| key.contains(name)).map(|&(_, year)| year)
}

pub(super) fn year_in(date: &str) -> Option<u32> {
    date.split(|c: char| !c.is_ascii_digit()).find(|part| part.len() == 4)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::titled;
    use serde_json::json;

    #[test]
    fn emulated_matches_must_fit_the_console() {
        let app = |year| json!({"type": "game", "release_date": {"date": format!("Jan 14, {year}")}});
        let ps2 = titled("God of War", Source::Emulated, "PlayStation 2", None);
        assert!(!is_plausible(&ps2, &app(2022)));
        assert!(is_plausible(&ps2, &app(2005)));
        let snes = titled("Chrono Trigger", Source::Emulated, "Super Nintendo", None);
        assert!(!is_plausible(&snes, &app(2018)));
        let local = titled("God of War", Source::Local, "PC", None);
        assert!(is_plausible(&local, &app(2022)));
        assert!(!is_plausible(&local, &json!({"type": "dlc"})));
        assert_eq!(without_tags("Okami (USA) [v1.1]"), "Okami");
    }

    #[test]
    fn parses_details() {
        let app = json!({
            "short_description": "Fast &amp; fun",
            "developers": ["A", "B"],
            "release_date": {"coming_soon": false, "date": "Dec 1, 2015"},
            "genres": [{"id": "1", "description": "Action"}, {"id": 2}],
            "controller_support": "full",
            "metacritic": {"score": 73},
            "movies": [{"id": 1}],
            "screenshots": [{"path_full": "https://example.com/1.jpg"}],
        });
        let details = parse_details(10, &app);
        assert_eq!(details.description, "Fast & fun");
        assert_eq!(details.developer, "A, B");
        assert_eq!(details.release_date, "Dec 1, 2015");
        assert_eq!(details.genres, ["Action"]);
        assert_eq!(details.metacritic, Some(73));
        assert_eq!(details.trailer_url.as_deref(), Some("https://store.steampowered.com/app/10/"));
        assert_eq!(screenshot_urls(&app), ["https://example.com/1.jpg"]);
        // Nonsense must not panic.
        let empty = parse_details(10, &json!({"genres": 5, "metacritic": [], "movies": null}));
        assert!(empty.genres.is_empty() && empty.trailer_url.is_none());
    }

    #[test]
    fn parses_both_review_formats() {
        let summary = json!({"query_summary": {"total_positive": 85, "total_reviews": 100}});
        assert_eq!(parse_reviews(&summary), Some((85, 100)));
        let graph = json!({"results": {"rollups": [
            {"recommendations_up": 3, "recommendations_down": 1},
            {"recommendations_up": 6, "recommendations_down": 0},
        ]}});
        assert_eq!(parse_reviews(&graph), Some((90, 10)));
        assert_eq!(parse_reviews(&json!({"results": []})), None);
    }
}
