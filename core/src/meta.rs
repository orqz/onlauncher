//! Ratings, art and deals from public web services, cached on disk.
//!
//! Only game titles, Steam app ids, the country prices are for (sent to Steam,
//! Epic and IsThereAnyDeal), the user's Steam id (sent to Steam alone) and the
//! user's own keys (each sent only to the service it is for) ever leave the machine.
use crate::model::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use std::{fs, thread};

mod about;
mod beat;
mod browse;
mod cache;
pub mod deals;
mod details;
mod images;
mod links;
mod listing;
mod net;
mod news;
pub mod pictures;
mod polite;
mod price;
mod sharp;
mod store;
mod titles;
pub mod trailer;
pub use about::{About, Extra, Language, Need, Runs, Similar, about, extras, players_online, similar};
pub use beat::{BEAT_SETUP, BeatTimes, beat_link, beat_ready, beat_times, check_beat};
pub(crate) use cache::{cache_dir, cached_text, prune, touch};
use cache::{cached, cached_json, is_fresh, saved_at};
pub use details::{details, scores};
use details::{last_year, steam_app, sure_appid, year_in};
pub use images::forget_image;
use images::{download_all, image};
pub(crate) use images::{download_to, image_extension, saved_image};
pub use links::{Link, links};
pub(crate) use listing::{Listing, listing};
pub(crate) use net::{agent, encode, list};
use net::{decode_entities, fetch, number, receive, score, text};
pub use news::{Line, News, news, news_pictures};
pub use price::{money, price_country};
pub use sharp::{SharpArt, Sharpener, app_key, steam_art};
pub(crate) use store::{offline, requests, store_facts};
pub(crate) use titles::match_key;
use titles::{matching, without_tags};

const STEAM: &str = "https://store.steampowered.com";
const STEAM_ART: &str = "https://shared.steamstatic.com/store_item_assets/steam/apps";
const CHEAPSHARK: &str = "https://www.cheapshark.com";

const JSON_LIMIT: u64 = 8 << 20;
const HOUR: Duration = Duration::from_secs(60 * 60);
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The games known to use anti-cheat, from the AreWeAntiCheatYet community.
pub(crate) fn anticheat_list() -> Result<Value, String> {
    const URL: &str = "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/master/games.json";
    // An answer that is far too short must not pass for "no anti-cheat anywhere".
    let whole = |list: &Value| list.as_array().is_some_and(|games| games.len() > 500);
    cached_json("anticheat.json", WEEK, URL, whole)
}
