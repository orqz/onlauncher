//! Games installed by the Epic Games Launcher.
use super::{env_dir, home, json_text, read_json};
use crate::meta::encode;
use crate::model::*;
use serde_json::Value;
use std::path::PathBuf;

pub fn scan() -> Vec<Game> {
    std::fs::read_dir(manifest_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "item"))
        .filter_map(|path| game(&read_json(&path)?))
        .collect()
}

fn manifest_dir() -> PathBuf {
    let base = if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Epic")
    } else {
        env_dir("ProgramData", r"C:\ProgramData").join("Epic")
    };
    base.join("EpicGamesLauncher/Data/Manifests")
}

fn game(item: &Value) -> Option<Game> {
    let app = json_text(item, "AppName")?;
    let namespace = json_text(item, "CatalogNamespace");
    let is_dlc = json_text(item, "MainGameAppName").is_some_and(|main| main != app);
    let is_unreal = namespace == Some("ue") || app.starts_with("UE_");
    let is_partial = item.get("bIsIncompleteInstall").and_then(Value::as_bool) == Some(true);
    if is_dlc || is_unreal || is_partial || !is_game_category(item) {
        return None;
    }
    // Epic's own shortcuts name all three parts; the last alone also works.
    let target = match (namespace, json_text(item, "CatalogItemId")) {
        (Some(namespace), Some(item)) => encode(&format!("{namespace}:{item}:{app}")),
        _ => encode(app),
    };
    let mut game = Game::new(
        format!("epic:{app}"),
        json_text(item, "DisplayName")?.to_owned(),
        Source::Epic,
        LaunchTarget::Uri(format!("com.epicgames.launcher://apps/{target}?action=launch&silent=true")),
    );
    game.install_dir = json_text(item, "InstallLocation").map(PathBuf::from);
    Some(game)
}

/// Manifests without categories are given the benefit of the doubt.
fn is_game_category(item: &Value) -> bool {
    match item.get("AppCategories").and_then(Value::as_array) {
        Some(categories) if !categories.is_empty() => categories.iter().any(|c| c == "games"),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item() -> Value {
        json!({
            "AppName": "Quail", "DisplayName": "Quail Quest", "InstallLocation": "D:/Epic/Quail",
            "CatalogNamespace": "ns", "CatalogItemId": "item", "MainGameAppName": "Quail",
            "AppCategories": ["public", "games", "applications"], "bIsIncompleteInstall": false,
        })
    }

    #[test]
    fn reads_a_game() {
        let game = game(&item()).unwrap();
        assert_eq!(game.id, "epic:Quail");
        assert_eq!(game.title, "Quail Quest");
        assert_eq!(game.install_dir, Some("D:/Epic/Quail".into()));
        let uri = "com.epicgames.launcher://apps/ns%3Aitem%3AQuail?action=launch&silent=true";
        assert_eq!(game.launch, LaunchTarget::Uri(uri.into()));
    }

    #[test]
    fn skips_what_is_not_a_game() {
        for (key, value) in [
            ("MainGameAppName", json!("Other")),
            ("CatalogNamespace", json!("ue")),
            ("AppName", json!("UE_5.4")),
            ("AppCategories", json!(["public", "engines"])),
            ("bIsIncompleteInstall", json!(true)),
            ("DisplayName", json!(7)),
        ] {
            let mut item = item();
            item[key] = value;
            assert!(game(&item).is_none(), "{key}");
        }
    }
}
