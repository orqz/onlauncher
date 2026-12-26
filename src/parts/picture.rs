//! Pictures from disk that fade in once they are loaded.
use super::Paint;
use crate::{art::Art, theme, worker::Worker};
use bevy::prelude::*;
use std::path::PathBuf;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, load.in_set(super::Animate));
}

/// How a picture fits the space it has.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    /// Fills the node and cuts off the rest. The number is the node's width divided by its height.
    Cover(f32),
    /// The middle of a picture as a square, and how much of its height that is. For pictures with a border.
    Middle(f32),
    /// As large as possible within this many units, and never cut. It sets the size of the node.
    Within(Vec2),
}

#[derive(Component)]
pub struct Picture {
    path: Option<PathBuf>,
    /// Widest it is kept in memory.
    pixels: u32,
    fit: Fit,
    seen: f32,
    waited: bool,
    /// The shape changed since the picture was cut.
    recut: bool,
}

/// `path` may be None and set later with `Picture::set`.
pub fn picture(path: Option<PathBuf>, pixels: u32, fit: Fit, node: Node) -> impl Bundle {
    (
        Picture { path, pixels, fit, seen: 0.0, waited: false, recut: false },
        ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() },
        Paint(Color::NONE),
        node,
        Pickable::IGNORE,
    )
}

impl Picture {
    pub fn path(&self) -> Option<&PathBuf> {
        self.path.as_ref()
    }

    /// The old picture stays until the new one is loaded.
    pub fn set(&mut self, path: Option<PathBuf>) {
        if self.path != path {
            self.path = path;
        }
    }

    /// For a picture that changes its size: what to load, and the shape to cut. The old one stays until the new one
    /// is loaded.
    pub fn resize(&mut self, pixels: u32, shape: f32) {
        self.pixels = pixels;
        if let Fit::Cover(old) = &mut self.fit
            && (*old - shape).abs() > 0.0001
        {
            *old = shape;
            self.recut = true;
        }
    }
}

fn load(
    time: Res<Time>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    mut art: ResMut<Art>,
    mut pictures: Query<(&mut Picture, &mut ImageNode, &mut Node, &mut Paint)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (mut picture, mut image, mut node, mut paint) in &mut pictures {
        let picture = picture.bypass_change_detection();
        let Some(path) = &picture.path else {
            picture.seen = 0.0;
            paint.set_if_neq(Paint(Color::NONE));
            continue;
        };
        // Asking on every frame also keeps it in memory.
        let Some(handle) = art.get(path, picture.pixels, &worker).or_else(|| art.stand_in(path)) else {
            picture.waited |= picture.seen == 0.0;
            continue;
        };
        if image.image != handle || std::mem::take(&mut picture.recut) {
            let size = images.get(&handle).map(|image| image.size_f32()).filter(|size| size.min_element() > 0.0);
            let Some(size) = size else { continue };
            image.image = handle;
            match picture.fit {
                Fit::Cover(shape) => image.rect = Some(crop(size, shape)),
                Fit::Middle(part) => {
                    let side = Vec2::splat(size.min_element() * part);
                    image.rect = Some(Rect::from_center_size(size / 2.0, side));
                }
                Fit::Within(room) => {
                    let size = size * (room / size).min_element();
                    (node.width, node.height) = (px(size.x), px(size.y));
                }
            }
        }
        // What was in memory already is there at once.
        picture.seen = if picture.waited { theme::approach(picture.seen, 1.0, 11.0, dt) } else { 1.0 };
        paint.set_if_neq(Paint(Color::WHITE.with_alpha(picture.seen)));
    }
}

/// The largest part of a picture, cut from its middle, that has the wanted shape.
pub fn crop(size: Vec2, shape: f32) -> Rect {
    let part = Vec2::new(size.x.min(size.y * shape), size.y.min(size.x / shape));
    Rect::from_center_size(size / 2.0, part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_keep_the_middle() {
        assert_eq!(crop(Vec2::new(600.0, 900.0), 1.0), Rect::new(0.0, 150.0, 600.0, 750.0));
        assert_eq!(crop(Vec2::new(900.0, 600.0), 1.0), Rect::new(150.0, 0.0, 750.0, 600.0));
    }
}
