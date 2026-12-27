//! The sign of a button, as it is printed on the controller in the user's hands, or the key when they use a keyboard.
use super::{Icon, icon, label};
use crate::state::App;
use bevy::prelude::*;
use onlauncher_core::pad::{self, Buttons, Place, Sign};

/// What to show for the button that does the job of `place`. See `CONTROLS.md`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Prompt {
    Sign(Sign),
    Key(&'static str),
}

impl App {
    pub fn prompt(&self, place: Place) -> Prompt {
        if !self.gamepad {
            return Prompt::Key(key(place));
        }
        self.sign(place)
    }

    /// The same, also while the mouse is in use.
    pub fn sign(&self, place: Place) -> Prompt {
        let comfort = &self.config.comfort;
        Prompt::Sign(pad::sign(Buttons::new(self.brand, comfort.swap, &comfort.buttons).button(place), self.brand))
    }
}

/// The first of the keys in `input` that do this.
fn key(place: Place) -> &'static str {
    match place {
        Place::Bottom => "Enter",
        Place::Right => "Esc",
        Place::Left => "X",
        Place::Top => "Y",
        Place::LeftShoulder => "Q",
        Place::RightShoulder => "E",
        Place::LeftTrigger => "[",
        Place::RightTrigger => "]",
        Place::SmallLeft => "M",
        Place::SmallRight => "Space",
    }
}

/// A round sign for one letter or picture, and a pill for more. `size` is its height.
pub fn prompt(prompt: Prompt, size: f32, ink: Color) -> impl Bundle {
    let node = Node {
        height: px(size),
        min_width: px(size),
        padding: px(if matches!(prompt, Prompt::Sign(Sign::Text(word)) | Prompt::Key(word) if word.len() > 1) {
            size * 0.3
        } else {
            0.0
        })
        .horizontal(),
        border: px(2).all(),
        border_radius: BorderRadius::all(px(size / 2.0)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        flex_shrink: 0.0,
        ..default()
    };
    let inside = move |parent: &mut ChildSpawner| {
        let picture = match prompt {
            Prompt::Key(word) | Prompt::Sign(Sign::Text(word)) => {
                parent.spawn(label(word, size * 0.5, 700, ink));
                return;
            }
            Prompt::Sign(Sign::Cross) => Icon::Close,
            Prompt::Sign(Sign::Circle) => Icon::Ring,
            Prompt::Sign(Sign::Square) => Icon::Square,
            Prompt::Sign(Sign::Triangle) => Icon::Triangle,
            Prompt::Sign(Sign::Menu) => Icon::Menu,
            Prompt::Sign(Sign::View) => Icon::View,
            Prompt::Sign(Sign::Plus) => Icon::Add,
            Prompt::Sign(Sign::Minus) => Icon::Minus,
        };
        parent.spawn(icon(picture, size * 0.62, ink));
    };
    let edge = ink.with_alpha(ink.alpha() * 0.6);
    (node, BorderColor::all(Color::NONE), super::Line(edge), Pickable::IGNORE, Children::spawn(SpawnWith(inside)))
}
