//! Small pieces shared by the screens with long lists.
use super::Draw;
use crate::words;
use bevy::{prelude::*, text::TextLayoutInfo};
use onlauncher_core::Deal;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, cut.after(Draw));
}

/// The store of an offer. Prices from another country are not what the user would pay, so it says so.
pub fn store(deal: &Deal) -> String {
    if deal.us_only { format!("{}, US price", deal.store) } else { deal.store.clone() }
}

/// Shortens one line of text with "…" until it fits its parent, which should clip.
#[derive(Component)]
#[require(TextLayout = TextLayout::no_wrap())]
pub struct Cut {
    full: String,
    room: f32,
}

impl Cut {
    pub fn new(full: impl Into<String>) -> Self {
        Self { full: words::say(&full.into()), room: 0.0 }
    }

    pub fn full(&self) -> &str {
        &self.full
    }
}

fn cut(mut texts: Query<(&mut Cut, &mut Text, Ref<TextLayoutInfo>, &ChildOf)>, nodes: Query<&ComputedNode>) {
    for (mut cut, mut text, layout, parent) in &mut texts {
        let Ok(room) = nodes.get(parent.parent()).map(|n| n.size.x) else { continue };
        if room <= 0.0 {
            continue;
        }
        if (room - cut.room).abs() > 0.5 {
            cut.room = room;
            if text.0 != cut.full {
                text.0 = cut.full.clone();
                continue;
            }
        }
        // One pixel of slack, since sizes are rounded.
        if layout.size.x > room + 1.0 && !text.is_changed() {
            let length = text.0.chars().count();
            let keep = ((length as f32 * room / layout.size.x) as usize).min(length.saturating_sub(2));
            let short: String = cut.full.chars().take(keep).collect();
            text.0 = format!("{}…", short.trim_end());
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Runs a screen's systems without a window or graphics card.
    pub fn stage(state: crate::state::App, screen: super::super::Screen) -> App {
        let mut app = App::new();
        app.insert_resource(state)
            .init_resource::<Time>()
            .init_resource::<UiScale>()
            .init_resource::<Assets<Image>>()
            .init_resource::<crate::art::Art>()
            .init_resource::<crate::input::Scroll>()
            .init_resource::<crate::worker::Worker>();
        app.world_mut().spawn(Window { resolution: (1920, 1080).into(), ..default() });
        app.world_mut().spawn((screen, Node::default()));
        app
    }

    pub fn run(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 60.0) as u32 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
            app.update();
        }
    }
}
