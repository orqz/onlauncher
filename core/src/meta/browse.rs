//! The requests that Steam's own store looks games up with. Valve does not document them.
use super::*;
use crate::files::write_atomic;
use serde_json::json;

const URL: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
/// Games per request.
pub(super) const AT_ONCE: usize = 50;

pub(super) fn games(ids: &[u32]) -> Value {
    ids.iter().map(|id| json!({ "appid": id })).collect()
}

/// `ids` are what [`games`] gives, or bundles.
pub(super) fn address(ids: Value, country: &str, wanted: Value) -> String {
    let input = json!({
        "ids": ids,
        "context": { "language": "english", "country_code": country },
        "data_request": wanted,
    });
    format!("{URL}?input_json={}", encode(&input.to_string()))
}

/// Everything the store answered for, by id.
fn items(answer: &Value) -> impl Iterator<Item = (u32, &Value)> {
    let items = list(&answer["response"]["store_items"]).iter();
    // "appid" is left out for games the store does not show.
    items.filter_map(|item| Some((number(&item["id"])? as u32, item)))
}

fn place(id: u32, name: &str) -> PathBuf {
    cache_dir().join(format!("{name}-{id}.json"))
}

/// Saves what [`look_up`] would have to ask for, when another answer has it already.
pub(super) fn keep(id: u32, name: &str, item: &Value) {
    let _ = write_atomic(&place(id, name), item.to_string().as_bytes());
}

/// What `pick` takes from the answer about each game. Kept for a week in files that start with `name`, and longer when
/// there is no answer.
pub(super) fn look_up(ids: &[u32], name: &str, wanted: &Value, pick: impl Fn(&Value) -> Value) -> HashMap<u32, Value> {
    let path = |id: u32| place(id, name);
    let read = |id: u32| serde_json::from_slice::<Value>(&fs::read(path(id)).ok()?).ok();
    let mut found = HashMap::new();
    let mut old = Vec::new();
    for &id in ids {
        match read(id).filter(|_| is_fresh(&path(id), WEEK)) {
            Some(saved) => drop(found.insert(id, saved)),
            None => old.push(id),
        }
    }
    for batch in old.chunks(AT_ONCE) {
        let answer = polite::fetch_soon(&address(games(batch), "US", wanted.clone()), JSON_LIMIT);
        let Some(answer) = answer.ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()) else { break };
        for (id, item) in items(&answer).filter(|(id, _)| batch.contains(id)) {
            let item = pick(item);
            keep(id, name, &item);
            found.insert(id, item);
        }
    }
    for id in old {
        if !found.contains_key(&id)
            && let Some(saved) = read(id)
        {
            found.insert(id, saved);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_store_answer() {
        let answer = json!({"response": {"store_items": [
            {"id": 7, "appid": 7, "success": 1, "assets": {"library_hero": "a.jpg"}},
            {"id": 8, "success": 15},
            {"success": 1},
        ]}});
        let found: Vec<_> = items(&answer).map(|(id, item)| (id, item["assets"]["library_hero"].as_str())).collect();
        assert_eq!(found, [(7, Some("a.jpg")), (8, None)]);
        assert_eq!(items(&json!([])).count(), 0);
        let address = address(games(&[7]), "PT", json!({}));
        assert!(address.starts_with(URL) && address.contains("%22appid%22%3A7"));
    }
}
