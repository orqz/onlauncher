//! Games installed by Battle.net on Windows, from the list of installed programs.
use super::pc_game;
use super::registry::{self, Hive};
use crate::model::*;
use std::path::{Path, PathBuf};

const PROGRAMS: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// What Battle.net calls a game when it installs it, and when it starts it.
const CODES: &[(&str, &str)] = &[
    ("wow", "WoW"),
    // The other Classic versions only get selected by this, not started, so they are left out.
    ("wow_classic", "WoWC"),
    ("diablo3", "D3"),
    ("s2", "S2"),
    ("s1", "S1"),
    ("hs_beta", "WTCG"),
    ("heroes", "Hero"),
    ("prometheus", "Pro"),
    ("viper", "VIPR"),
    ("odin", "ODIN"),
    ("w3", "W3"),
    ("lazarus", "LAZR"),
    ("zeus", "ZEUS"),
    ("wlby", "WLBY"),
    ("osi", "OSI"),
    ("rtro", "RTRO"),
    ("fore", "FORE"),
    ("anbs", "ANBS"),
    ("auks", "AUKS"),
    ("fen", "Fen"),
    ("d1", "D1"),
    ("w1r", "W1R"),
    ("w2r", "W2R"),
    ("w1", "W1"),
    ("w2", "W2"),
    ("gryphon", "GRY"),
    ("aris", "ARIS"),
    ("scorpio", "SCOR"),
    ("arkansas", "ARK"),
    ("libra", "LBRA"),
    ("pinta", "PNTA"),
    ("aqua", "AQUA"),
];

pub fn scan() -> Vec<Game> {
    let value = |key: &str, name: &str| registry::text(Hive::LocalMachine, &format!(r"{PROGRAMS}\{key}"), name);
    let Some(client) = value("Battle.net", "InstallLocation").map(|dir| Path::new(&dir).join("Battle.net.exe")) else {
        return vec![];
    };
    let keys = registry::subkeys(Hive::LocalMachine, PROGRAMS);
    keys.iter().filter_map(|key| game(&client, |name| value(key, name))).collect()
}

fn game(client: &Path, value: impl Fn(&str) -> Option<String>) -> Option<Game> {
    let uninstall = value("UninstallString").filter(|line| line.contains("Battle.net"))?;
    let installed = uninstall.split_once("--uid=")?.1.split_whitespace().next()?.trim_matches('"').to_lowercase();
    let (_, code) = CODES.iter().find(|(name, _)| is_product(&installed, name))?;
    let title = value("DisplayName").filter(|title| !title.ends_with("Test") && !title.ends_with("Beta"))?;
    let launch = LaunchTarget::Exe { path: client.to_owned(), args: vec![format!("--exec=launch {code}")] };
    let mut game = pc_game(format!("battlenet:{code}"), title, Source::BattleNet, launch);
    game.install_dir = value("InstallLocation").map(PathBuf::from);
    Some(game)
}

/// Some names end in the language of the game, such as `s2_enus`. Anything else behind them is another game.
fn is_product(installed: &str, name: &str) -> bool {
    const LANGUAGES: [&str; 14] = [
        "enus", "engb", "dede", "frfr", "eses", "esmx", "ptbr", "ptpt", "itit", "ruru", "plpl", "kokr", "zhcn", "zhtw",
    ];
    installed
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.strip_prefix('_').is_some_and(|rest| LANGUAGES.contains(&rest)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_installed_program() {
        let read = |uninstall: &str, title: &str| {
            game(Path::new("C:/Battle.net/Battle.net.exe"), |name| match name {
                "UninstallString" => Some(uninstall.to_owned()),
                "DisplayName" => Some(title.to_owned()),
                _ => Some("C:/Games/Quail".into()),
            })
        };
        let line = |uid: &str| {
            format!(
                r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid={uid} --displayname="x""#
            )
        };
        let found = read(&line("w1r_enus"), "Quail Remastered").unwrap();
        assert_eq!((found.id.as_str(), found.title.as_str()), ("battlenet:W1R", "Quail Remastered"));
        let args = vec!["--exec=launch W1R".into()];
        assert_eq!(found.launch, LaunchTarget::Exe { path: "C:/Battle.net/Battle.net.exe".into(), args });
        assert_eq!(found.install_dir, Some("C:/Games/Quail".into()));
        for (uid, id) in [
            ("wow", Some("battlenet:WoW")),
            ("wow_enus", Some("battlenet:WoW")),
            ("wow_classic", Some("battlenet:WoWC")),
            ("wow_classic_era", None),
            ("wow_beta", None),
            ("hs_beta", Some("battlenet:WTCG")),
            ("s2_dede", Some("battlenet:S2")),
            ("fenris", None),
        ] {
            let found = read(&line(uid), "Quail").map(|game| game.id);
            assert_eq!(found.as_deref(), id, "{uid}");
        }
        assert!(read(&line("wow"), "Quail Public Test").is_none());
        assert!(read(&line("battle.net"), "Battle.net").is_none());
        assert!(read("C:/other/uninstall.exe --uid=wow", "Other").is_none());
    }
}
