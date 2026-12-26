//! Games installed by Ubisoft Connect on Windows.
use super::pc_game;
use super::registry::{self, Hive};
use crate::model::*;
use std::path::PathBuf;

const INSTALLS: &str = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
/// Ubisoft keeps no names with its installs, but Windows' list of programs does.
const PROGRAMS: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

pub fn scan() -> Vec<Game> {
    registry::subkeys(Hive::LocalMachine, INSTALLS)
        .iter()
        .filter_map(|id| {
            let dir = registry::text(Hive::LocalMachine, &format!(r"{INSTALLS}\{id}"), "InstallDir")?;
            let name = registry::text(Hive::LocalMachine, &format!(r"{PROGRAMS}\Uplay Install {id}"), "DisplayName");
            game(id, dir.into(), name)
        })
        .collect()
}

fn game(id: &str, dir: PathBuf, name: Option<String>) -> Option<Game> {
    let id: u32 = id.parse().ok()?;
    let title = name.or_else(|| Some(dir.file_name()?.to_string_lossy().into_owned()))?;
    let launch = LaunchTarget::Uri(format!("uplay://launch/{id}/0"));
    let mut game = pc_game(format!("ubisoft:{id}"), title, Source::Ubisoft, launch);
    game.install_dir = Some(dir);
    Some(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_game_by_its_entry_or_folder() {
        let named = game("635", "C:/Games/Siege/".into(), Some("Rainbow Siege".into())).unwrap();
        assert_eq!(named.id, "ubisoft:635");
        assert_eq!(named.title, "Rainbow Siege");
        assert_eq!(named.launch, LaunchTarget::Uri("uplay://launch/635/0".into()));
        assert_eq!(game("635", "C:/Games/Siege/".into(), None).unwrap().title, "Siege");
        assert!(game("not-a-number", "C:/Games/Siege/".into(), None).is_none());
    }
}
