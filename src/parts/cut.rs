//! One line of text that ends in "…" when there is no room for all of it.
use crate::{views::Draw, words};
use bevy::{prelude::*, text::TextLayoutInfo};

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, cut.after(Draw));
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
