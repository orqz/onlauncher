//! Steam's local cache of store data, read to tell games from tools and apps and
//! to spot anti-cheat. The format is undocumented, so anything unexpected counts
//! as unknown.
use super::vdf::{self, Reader, Value};
use crate::library::facts::{Controller, Facts};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The kind of each app in `wanted`, in lowercase: "game", "tool", "application"...
pub fn kinds(appcache: &Path, wanted: &HashSet<u32>) -> HashMap<u32, String> {
    collect(appcache, wanted, kind)
}

/// Whether Steam's data on the game mentions anti-cheat. None when there is no data.
pub fn mentions_anticheat(appcache: &Path, appid: u32) -> Option<bool> {
    collect(appcache, &HashSet::from([appid]), anticheat).remove(&appid)
}

/// What the store says about each game in `wanted`.
pub fn facts(appcache: &Path, wanted: &HashSet<u32>) -> HashMap<u32, Facts> {
    collect(appcache, wanted, store_facts)
}

fn collect<T>(appcache: &Path, wanted: &HashSet<u32>, pick: Pick<T>) -> HashMap<u32, T> {
    let mut found = HashMap::new();
    if let Ok(bytes) = std::fs::read(appcache.join("appinfo.vdf")) {
        single_file(&bytes, wanted, pick, &mut found);
    }
    // Newer Steam versions split the cache over a folder of files. A single file
    // next to it is a leftover, so the folder has the last word.
    for file in std::fs::read_dir(appcache.join("appinfo")).into_iter().flatten().flatten() {
        if let Ok(bytes) = std::fs::read(file.path()) {
            split_file(&bytes, wanted, pick, &mut found);
        }
    }
    found
}

/// Takes what is needed from the data of one app.
type Pick<T> = fn(&Value) -> Option<T>;

fn kind(info: &Value) -> Option<String> {
    Some(info.at(&["appinfo", "common", "type"])?.as_str()?.to_lowercase())
}

fn anticheat(info: &Value) -> Option<bool> {
    // The number of the store category "Valve Anti-Cheat enabled".
    const VAC: &str = "category_8";
    let common = info.at(&["appinfo", "common"])?;
    let vac = common.get("category").and_then(|list| list.number(VAC)) == Some(1);
    Some(vac || mentions(info))
}

/// Steam keeps numbers here. Whatever is not in this list is no kind of game, such as "Utilities".
fn genre(id: i64) -> Option<&'static str> {
    Some(match id {
        1 => "Action",
        2 => "Strategy",
        3 => "RPG",
        4 => "Casual",
        9 => "Racing",
        18 => "Sports",
        23 => "Indie",
        25 => "Adventure",
        28 => "Simulation",
        29 => "Massively Multiplayer",
        37 => "Free To Play",
        70 => "Early Access",
        _ => return None,
    })
}

fn store_facts(info: &Value) -> Option<Facts> {
    let common = info.at(&["appinfo", "common"])?;
    let genres = common.get("genres").map(Value::entries).unwrap_or_default();
    let released = |key| common.number(key).and_then(|time| u64::try_from(time).ok()).filter(|time| *time > 0);
    let mut facts = Facts {
        genres: genres.iter().filter_map(|(_, id)| genre(id.as_number()?)).map(str::to_owned).collect(),
        released: released("original_release_date").or_else(|| released("steam_release_date")),
        controller: match common.text("controller_support") {
            Some("full") => Some(Controller::Full),
            Some("partial") => Some(Controller::Partial),
            _ => None,
        },
        ..Facts::default()
    };
    let categories = common.get("category").map(Value::entries).unwrap_or_default().iter();
    let set = categories.filter(|(_, value)| value.as_number() == Some(1));
    facts.add_categories(&set.filter_map(|(key, _)| key.strip_prefix("category_")?.parse().ok()).collect::<Vec<_>>());
    Some(facts)
}

/// Start options, test results and versions give anti-cheats away.
fn mentions(value: &Value) -> bool {
    let named = |text: &str| {
        let text = text.to_lowercase().replace([' ', '-', '_'], "");
        text.contains("anticheat") || text.contains("battleye")
    };
    match value {
        Value::Text(text) => named(text),
        Value::Number(_) => false,
        Value::Map(entries) => entries.iter().any(|(key, value)| named(key) || mentions(value)),
    }
}

fn key_table(bytes: &[u8]) -> Vec<&str> {
    // An unreadable key still has to take up its place in the table.
    bytes.split(|&b| b == 0).map(|key| std::str::from_utf8(key).unwrap_or_default()).collect()
}

/// Apps one after the other: id, length, a fixed header, then the data.
fn single_file<T>(bytes: &[u8], wanted: &HashSet<u32>, pick: Pick<T>, found: &mut HashMap<u32, T>) -> Option<()> {
    let mut reader = Reader(bytes);
    let magic = reader.u32()?;
    let _universe = reader.u32()?;
    let (header, keys) = match magic {
        0x0756_4427 => (40, None),
        0x0756_4428 => (60, None),
        0x0756_4429 => {
            let start = usize::try_from(reader.u64()?).ok()?;
            // The table opens with its length, which the split does not need.
            (60, Some(key_table(bytes.get(start..)?.get(4..)?)))
        }
        _ => return None,
    };
    loop {
        let id = reader.u32()?;
        if id == 0 {
            return Some(());
        }
        let len = reader.u32()? as usize;
        let app = reader.take(len)?;
        if wanted.contains(&id)
            && let Some(value) = app.get(header..).and_then(|data| pick(&vdf::parse_binary(data, keys.as_deref())?))
        {
            found.insert(id, value);
        }
    }
}

/// An index of apps, then the key table, then the data the index points into,
/// where each app starts with a checksum.
fn split_file<T>(bytes: &[u8], wanted: &HashSet<u32>, pick: Pick<T>, found: &mut HashMap<u32, T>) -> Option<()> {
    const CHECKSUM: usize = 20;
    let mut reader = Reader(bytes);
    if reader.u32()? != 0x0756_442a {
        return None;
    }
    reader.take(12)?;
    let apps = reader.u32()? as usize;
    let index_len = reader.u32()? as usize;
    let _key_count = reader.u32()?;
    let keys_len = reader.u32()? as usize;
    reader.take(12)?;
    let mut index = Reader(reader.take(index_len)?);
    let keys = key_table(reader.take(keys_len)?);
    let data = reader.0;

    for _ in 0..apps {
        let id = index.u32()?;
        let start = index.u32()? as usize;
        let len = index.u32()? as usize;
        let extra_len = index.u32()? as usize;
        index.take(extra_len)?;
        if wanted.contains(&id)
            && let Some(app) = data.get(start..).and_then(|rest| rest.get(..len))
            && let Some(value) = app.get(CHECKSUM..).and_then(|data| pick(&vdf::parse_binary(data, Some(&keys))?))
        {
            found.insert(id, value);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: &[u8] = b"appinfo\0common\0type\0";

    /// `appinfo { common { type <kind> } }` with keys taken from [`KEYS`].
    fn app_data(kind: &str) -> Vec<u8> {
        let mut data = b"\x00\0\0\0\0\x00\x01\0\0\0\x01\x02\0\0\0".to_vec();
        data.extend(kind.as_bytes());
        data.extend(b"\0\x08\x08\x08");
        data
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn split_fixture() -> Vec<u8> {
        let [game, app] = ["Game", "Application"].map(|kind| [vec![7; 20], app_data(kind)].concat());
        let mut index = Vec::new();
        for (id, start, len, extra) in [(10, 0, game.len(), 68), (20, game.len(), app.len(), 64)] {
            index.extend(words(&[id, start as u32, len as u32, extra as u32]));
            index.extend(vec![0; extra]);
        }
        let data = [game, app].concat();
        let mut file =
            words(&[0x0756_442a, 1, 0, 256, 2, index.len() as u32, 3, KEYS.len() as u32, data.len() as u32, 0, 0]);
        file.extend(index);
        file.extend(KEYS);
        file.extend(data);
        file
    }

    #[test]
    fn reads_split_cache() {
        let mut kinds = HashMap::new();
        split_file(&split_fixture(), &HashSet::from([10, 20, 30]), kind, &mut kinds).unwrap();
        assert_eq!(kinds, HashMap::from([(10, "game".into()), (20, "application".into())]));
    }

    #[test]
    fn reads_single_cache() {
        let mut apps = Vec::new();
        for (id, kind) in [(10, "Game"), (20, "Tool")] {
            let data = app_data(kind);
            apps.extend(words(&[id, 60 + data.len() as u32]));
            apps.extend([0; 60]);
            apps.extend(data);
        }
        apps.extend(words(&[0]));
        let mut file = words(&[0x0756_4429, 1, 16 + apps.len() as u32, 0]);
        file.extend(apps);
        file.extend(words(&[3]));
        file.extend(KEYS);

        let mut kinds = HashMap::new();
        single_file(&file, &HashSet::from([20]), kind, &mut kinds).unwrap();
        assert_eq!(kinds, HashMap::from([(20, "tool".into())]));
    }

    #[test]
    fn notices_anticheat_in_store_data() {
        let game = |more: &str| {
            let text = format!(r#""appinfo" {{ "common" {{ "type" "Game" {more} }} }}"#);
            anticheat(&vdf::parse(&text).unwrap())
        };
        assert_eq!(game(""), Some(false));
        assert_eq!(game(r#""category" { "category_1" "1" }"#), Some(false));
        assert_eq!(game(r#""category" { "category_8" "1" }"#), Some(true));
        assert_eq!(game(r#""launch" { "description" "Without Easy Anti-Cheat" }"#), Some(true));
        assert_eq!(anticheat(&Value::Map(Vec::new())), None);
    }

    #[test]
    fn reads_store_data() {
        let text = r#""appinfo" { "common" { "genres" { "0" "1" "1" "57" "2" "23" } "controller_support" "partial"
            "steam_release_date" "1577836800" "category" { "category_39" "1" "category_28" "0" "x" "1" } } }"#;
        let facts = store_facts(&vdf::parse(text).unwrap()).unwrap();
        assert_eq!((facts.genres.join(" "), facts.year()), ("Action Indie".into(), Some(2020)));
        assert_eq!((facts.controller, facts.coop, facts.couch), (Some(Controller::Partial), true, true));
        assert_eq!(store_facts(&Value::Map(Vec::new())), None);
    }

    #[test]
    fn survives_cut_off_files() {
        let file = split_fixture();
        for len in 0..file.len() {
            split_file(&file[..len], &HashSet::from([10, 20]), kind, &mut HashMap::new());
            single_file(&file[..len], &HashSet::from([10, 20]), kind, &mut HashMap::new());
        }
    }
}
