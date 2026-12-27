//! Finds the window to type in, and the way back to the game.
#[cfg(target_os = "linux")]
use crate::{
    data_dir,
    files::write_atomic,
    play::hyprland::{Hyprland, Screen, Window},
};
#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// The way to another window and back to the game.
#[derive(Debug)]
pub struct Visit {
    #[cfg(target_os = "linux")]
    trip: Option<Trip>,
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct Trip {
    game: Option<Window>,
    /// It filled the screen in front of the other window.
    lifted: Option<Window>,
    /// What every monitor showed.
    screens: Vec<Screen>,
}

impl Visit {
    /// Stays where the user is, to type into that.
    pub fn stay() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            trip: None,
        }
    }
}

#[cfg(target_os = "linux")]
impl Visit {
    /// Brings Discord forward. It has to be open already. `programs` are those of the game, to find the way back.
    pub fn discord(programs: &[u32]) -> Result<Self, String> {
        let gone = "Discord is not open.";
        let desktop = Hyprland::find().ok_or(gone)?;
        let windows = desktop.known_windows();
        let discord =
            windows.iter().filter(|window| is_discord(window)).min_by_key(|window| window.rank).ok_or(gone)?;
        let other = |window: &&Window| window.address != discord.address;
        let theirs = |window: &&Window| programs.iter().any(|program| u64::from(*program) == window.pid);
        let game = windows.iter().filter(theirs).min_by_key(|window| (window.fullscreen == 0, window.rank));
        let game = game.or_else(|| windows.iter().filter(other).find(|window| window.rank == 0)).cloned();
        let covers = |window: &&Window| window.fullscreen > 0 && window.workspace == discord.workspace;
        let lifted = windows.iter().filter(other).find(covers).cloned();
        let screens = desktop.screens();
        if let Some(lifted) = &lifted {
            // Written first, so that nothing is lost when onlauncher ends before the way back.
            remember(&desktop, lifted);
            desktop.set_fullscreen(&lifted.address, 0);
        }
        desktop.focus(&discord.address);
        let visit = Self { trip: Some(Trip { game, lifted, screens }) };
        // Whatever is typed must not end up in the game.
        let there = |window: &Window| window.rank == 0 && window.address == discord.address;
        if !desktop.known_windows().iter().any(there) {
            visit.back();
            return Err("Discord could not be brought forward.".into());
        }
        Ok(visit)
    }

    /// Back to where the user was.
    pub fn back(self) {
        let (Some(trip), Some(desktop)) = (self.trip, Hyprland::find()) else { return };
        for now in desktop.screens() {
            let Some(before) = trip.screens.iter().find(|before| before.name == now.name) else { continue };
            if let Some(special) = now.special.as_ref().filter(|_| before.special != now.special) {
                desktop.toggle_special(special);
            }
            if before.workspace != now.workspace {
                desktop.show_workspace(before);
            }
        }
        if let Some(lifted) = &trip.lifted {
            fill_again(&desktop, lifted);
        }
        let _ = std::fs::remove_file(note());
        if let Some(game) = &trip.game {
            desktop.focus(&game.address);
            fill_again(&desktop, game);
        }
    }
}

/// Puts back what an onlauncher that ended too early had changed. For the start of the app, and for when its own
/// window is `gone`, as that takes the screen from the game in between.
pub fn tidy(gone: bool) {
    #[cfg(target_os = "linux")]
    {
        let Ok(text) = std::fs::read(note()) else { return };
        // On another desktop, or after it was started again, there is nothing left to put back.
        if let Some(desktop) = Hyprland::find()
            && let Some(lifted) = noted(&text, &desktop.session())
        {
            fill_again(&desktop, &lifted);
            if !gone {
                return;
            }
        }
        let _ = std::fs::remove_file(note());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = gone;
}

/// Only if it is still the same window, and still smaller than it was.
#[cfg(target_os = "linux")]
fn fill_again(desktop: &Hyprland, old: &Window) {
    if desktop.known_windows().iter().any(|now| is_shrunk(now, old)) {
        desktop.set_fullscreen(&old.address, old.fullscreen);
    }
}

#[cfg(target_os = "linux")]
fn is_shrunk(now: &Window, old: &Window) -> bool {
    (&now.address, now.pid, &now.class) == (&old.address, old.pid, &old.class)
        && now.fullscreen == 0
        && old.fullscreen > 0
}

#[cfg(target_os = "linux")]
fn note() -> PathBuf {
    data_dir().join("lifted.json")
}

#[cfg(target_os = "linux")]
fn remember(desktop: &Hyprland, window: &Window) {
    let _ = write_atomic(&note(), written(window, &desktop.session()).as_bytes());
}

#[cfg(target_os = "linux")]
fn written(window: &Window, session: &str) -> String {
    let Window { address, pid, class, fullscreen, .. } = window;
    serde_json::json!({ "session": session, "address": address, "pid": pid, "class": class, "fullscreen": fullscreen })
        .to_string()
}

/// None if it is from another session.
#[cfg(target_os = "linux")]
fn noted(text: &[u8], session: &str) -> Option<Window> {
    let note: serde_json::Value = serde_json::from_slice(text).ok()?;
    (note["session"].as_str()? == session).then_some(())?;
    Some(Window {
        address: note["address"].as_str()?.into(),
        pid: note["pid"].as_u64()?,
        class: note["class"].as_str()?.into(),
        fullscreen: note["fullscreen"].as_u64().filter(|how| *how <= 3)?,
        ..Window::default()
    })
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
    fn only_the_same_window_is_put_back() {
        let game = Window { address: "a1".into(), class: "game".into(), pid: 7, fullscreen: 2, ..Window::default() };
        let text = written(&game, "one");
        assert_eq!(noted(text.as_bytes(), "two"), None);
        assert_eq!(noted(b"{}", "one"), None);
        let old = noted(text.as_bytes(), "one").unwrap();
        let now = Window { fullscreen: 0, title: "Cake".into(), ..game.clone() };
        assert!(is_shrunk(&now, &old));
        assert!(!is_shrunk(&game, &old), "it fills the screen already");
        assert!(!is_shrunk(&Window { pid: 8, ..now.clone() }, &old));
        assert!(!is_shrunk(&Window { address: "a2".into(), ..now }, &old));
    }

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
