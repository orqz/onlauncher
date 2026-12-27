//! GOG games on Windows, from Galaxy or the offline installers.
use super::pc_game;
use super::registry::{self, Hive};
use crate::model::*;
use std::path::PathBuf;

const GAMES: &str = r"SOFTWARE\WOW6432Node\GOG.com\Games";

pub fn scan() -> Vec<Game> {
    registry::subkeys(Hive::LocalMachine, GAMES)
        .iter()
        .filter_map(|id| game(id, |name| registry::text(Hive::LocalMachine, &format!(r"{GAMES}\{id}"), name)))
        .collect()
}

fn game(id: &str, value: impl Fn(&str) -> Option<String>) -> Option<Game> {
    // Only DLC depends on another product.
    if value("dependsOn").is_some() {
        return None;
    }
    let launch = LaunchTarget::Exe {
        path: value("exe")?.trim_matches('"').into(),
        args: value("launchParam").map(|params| split_args(&params)).unwrap_or_default(),
    };
    let mut game = pc_game(format!("gog:{id}"), value("gameName")?, Source::Gog, launch);
    game.install_dir = value("path").map(Into::into);
    Some(game)
}

/// The folder a game is started in. Those that run in DOSBox look for their files from there.
pub fn working_dir(game: &str) -> Option<PathBuf> {
    let id = game.strip_prefix("gog:")?;
    start_dir(|name| registry::text(Hive::LocalMachine, &format!(r"{GAMES}\{id}"), name))
}

fn start_dir(value: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    value("workingDir").map(|dir| dir.trim_matches('"').into())
}

/// Splits at spaces outside double quotes. Backslashes are kept, as they are
/// nearly always part of a path.
fn split_args(params: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in params.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => args.extend(current.take()),
            c => current.get_or_insert_default().push(c),
        }
    }
    args.extend(current);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup<'a>(values: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| values.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
    }

    #[test]
    fn reads_a_game() {
        let values = [
            ("gameName", "Old Quest"),
            ("exe", r"D:\GOG\Old Quest\dosbox.exe"),
            ("path", r"D:\GOG\Old Quest"),
            ("workingDir", r"D:\GOG\Old Quest\DOSBOX"),
            ("launchParam", r#"-conf "..\old quest.conf" -exit"#),
        ];
        let game = game("77", lookup(&values)).unwrap();
        assert_eq!(start_dir(lookup(&values)), Some(r"D:\GOG\Old Quest\DOSBOX".into()));
        assert_eq!(game.id, "gog:77");
        assert_eq!(game.title, "Old Quest");
        assert_eq!(game.install_dir, Some(r"D:\GOG\Old Quest".into()));
        let args = ["-conf", r"..\old quest.conf", "-exit"].map(String::from).into();
        assert_eq!(game.launch, LaunchTarget::Exe { path: r"D:\GOG\Old Quest\dosbox.exe".into(), args });
    }

    #[test]
    fn skips_dlc_and_entries_without_a_program() {
        assert!(game("1", lookup(&[("gameName", "A"), ("exe", "a.exe"), ("dependsOn", "77")])).is_none());
        assert!(game("1", lookup(&[("gameName", "A")])).is_none());
    }
}
