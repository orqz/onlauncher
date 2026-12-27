//! Finds the window to type in, and the way back to the game.
#[cfg(target_os = "linux")]
use crate::play::hyprland::{Hyprland, Window};

/// The way to another window and back to the game.
#[derive(Debug)]
pub struct Visit {
    #[cfg(target_os = "linux")]
    game: Option<Window>,
}

impl Visit {
    /// Stays where the user is, to type into that.
    pub fn stay() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            game: None,
        }
    }
}

#[cfg(target_os = "linux")]
impl Visit {
    /// Brings Discord forward. It has to be open already.
    pub fn discord() -> Result<Self, String> {
        let gone = "Discord is not open.";
        let desktop = Hyprland::find().ok_or(gone)?;
        let windows = desktop.known_windows();
        let discord =
            windows.iter().filter(|window| is_discord(window)).min_by_key(|window| window.rank).ok_or(gone)?;
        let game = windows.iter().find(|window| window.rank == 0 && window.address != discord.address).cloned();
        // On the same workspace, a game that fills the screen would stay in front.
        if let Some(game) = game.as_ref().filter(|game| game.fullscreen > 0 && game.workspace == discord.workspace) {
            desktop.set_fullscreen(&game.address, 0);
        }
        if !desktop.focus(&discord.address) {
            return Err("Discord could not be brought forward.".into());
        }
        Ok(Self { game })
    }

    /// Back to where the user was.
    pub fn back(self) {
        let (Some(game), Some(desktop)) = (self.game, Hyprland::find()) else { return };
        desktop.focus(&game.address);
        let now = desktop.known_windows().into_iter().find(|window| window.address == game.address);
        if now.is_some_and(|now| now.fullscreen != game.fullscreen) {
            desktop.set_fullscreen(&game.address, game.fullscreen);
        }
    }
}

/// Whether a window of Discord is open, whichever build of it.
pub fn has_discord() -> bool {
    #[cfg(target_os = "linux")]
    return Hyprland::find().is_some_and(|desktop| desktop.known_windows().iter().any(is_discord));
    #[cfg(not(target_os = "linux"))]
    false
}

#[cfg(target_os = "linux")]
fn is_discord(window: &Window) -> bool {
    const NAMES: [&str; 6] = ["discord", "vesktop", "legcord", "equibop", "webcord", "goofcord"];
    let class = window.class.to_lowercase();
    // It opens a small window of its own while it starts.
    NAMES.iter().any(|name| class.contains(name)) && window.title != "Discord Updater"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn knows_every_build_of_discord() {
        let window =
            |class: &str, title: &str| Window { class: class.into(), title: title.into(), ..Window::default() };
        for class in ["discord", "vesktop", "discord-phoenix", "com.discordapp.Discord"] {
            assert!(is_discord(&window(class, "#general")), "{class}");
        }
        assert!(!is_discord(&window("firefox", "discord")) && !is_discord(&window("discord", "Discord Updater")));
    }
}
