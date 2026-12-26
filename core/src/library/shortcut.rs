//! Puts a game on the desktop and in the menu of Linux. The shortcut starts it through onlauncher, so that it is
//! counted and set up like any other start.
use crate::autostart::{desktop_quote, program};
use crate::emulators::host::Host;
use crate::meta::write_atomic;
use crate::model::Game;
use crate::saves::folder_name;
use std::io::ErrorKind;
use std::path::PathBuf;

pub const PLAY: &str = "--play";

/// Adds the shortcut, or brings it up to date.
pub fn add_shortcut(game: &Game) -> Result<(), String> {
    let program = program().map_err(|error| error.to_string())?;
    let text = entry(game, &program)?;
    write_atomic(&file(game)?, text.as_bytes()).map_err(|_| "The shortcut could not be saved.".into())
}

pub fn remove_shortcut(game: &Game) -> Result<(), String> {
    match std::fs::remove_file(file(game)?) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err("The shortcut could not be removed.".into()),
        _ => Ok(()),
    }
}

pub fn has_shortcut(game: &Game) -> bool {
    file(game).is_ok_and(|file| file.is_file())
}

fn file(game: &Game) -> Result<PathBuf, String> {
    if !cfg!(target_os = "linux") {
        return Err("Shortcuts only work on Linux so far.".into());
    }
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|dir| dir.is_absolute());
    let data = data.filter(|_| !cfg!(test)).unwrap_or_else(|| Host::current().home.join(".local/share"));
    Ok(data.join(format!("applications/onlauncher-game-{}.desktop", folder_name(&game.id))))
}

fn entry(game: &Game, program: &str) -> Result<String, String> {
    if game.id.contains(char::is_control) {
        return Err("This game has an unreadable name.".into());
    }
    // One line per value, whatever the title holds.
    let line = |text: &str| {
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        text.trim().replace('\\', r"\\")
    };
    let picture = game.cover.as_deref().and_then(|path| path.to_str()).unwrap_or("onlauncher");
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment=Play through onlauncher\nExec={} {PLAY} {}\nIcon={}\n\
         Categories=Game;\nTerminal=false\n",
        line(&game.title),
        desktop_quote(program),
        desktop_quote(&game.id),
        line(picture),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LaunchTarget, Source};

    #[test]
    fn nothing_in_a_name_becomes_a_command() {
        let mut game = Game {
            id: "local:/games/a \"b\" $HOME %f".into(),
            title: "Cake\nExec=rm".into(),
            source: Source::Local,
            platform: "PC".into(),
            launch: LaunchTarget::Uri(String::new()),
            install_dir: None,
            steam_appid: None,
            cover: None,
            hero: None,
            logo: None,
            playtime: None,
            last_played: None,
            original: None,
        };
        let text = entry(&game, "/opt/on launcher").unwrap();
        assert_eq!(text.lines().filter(|line| line.starts_with("Exec=")).count(), 1);
        assert!(text.contains("\nName=Cake Exec=rm\n"), "{text}");
        let exec = r#"Exec="/opt/on launcher" --play "local:/games/a \\"b\\" \\$HOME %%f""#;
        assert!(text.lines().any(|line| line == exec), "{text}");
        game.id.push('\n');
        assert!(entry(&game, "/opt/x").is_err());
    }
}
