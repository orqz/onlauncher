//! The public store page of a game on Steam, for the Discord status.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Listing {
    pub appid: u32,
    /// The title in the store, whatever the game is called on this PC.
    pub title: String,
    /// Mostly nudity or sexual content.
    pub adult: bool,
    /// Address of the cover on Steam's own servers. Not looked up for adult games.
    pub picture: Option<String>,
}

/// None when the game is not on Steam, or when Steam does not answer. Blocking.
pub(crate) fn listing(game: &Game) -> Option<Listing> {
    let appid = sure_appid(game).ok()?;
    let mut listing = parse(appid, &steam_app(appid).ok()?)?;
    if !listing.adult {
        listing.picture = sharp::public_cover(appid);
    }
    Some(listing)
}

fn parse(appid: u32, app: &Value) -> Option<Listing> {
    let title = text(&app["name"]);
    (!title.is_empty()).then(|| Listing {
        appid,
        title,
        adult: is_adult(&app["content_descriptors"]["ids"]),
        picture: None,
    })
}

pub(super) fn is_adult(descriptors: &Value) -> bool {
    // Steam's numbers for "adult only sexual content" and "frequent nudity or sexual content".
    list(descriptors).iter().any(|id| matches!(number(id), Some(3.0 | 4.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn knows_what_is_for_adults() {
        let app = |ids: Value| json!({ "name": "Quail &amp; Quest", "content_descriptors": { "ids": ids } });
        let adult = |ids: Value| parse(7, &app(ids)).unwrap().adult;
        assert_eq!(parse(7, &app(json!([]))).unwrap().title, "Quail & Quest");
        assert!(!adult(json!([1, 2, 5])) && !adult(Value::Null));
        assert!(adult(json!([1, 3])) && adult(json!(["4"])));
        assert_eq!(parse(7, &Value::Null), None);
    }
}
