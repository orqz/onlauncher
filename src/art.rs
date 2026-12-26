//! Loads pictures from disk off the main thread and keeps the recent ones.
use crate::worker::{Msg, Worker};
use bevy::{asset::RenderAssetUsages, platform::collections::HashMap, prelude::*};
use std::path::{Path, PathBuf};

/// Memory for pictures that are not on screen at the moment.
const BUDGET: usize = 512 << 20;

enum Picture {
    Loading,
    Failed,
    Ready(Handle<Image>, usize),
}

#[derive(Resource, Default)]
pub struct Art {
    pictures: HashMap<PathBuf, (Picture, u64)>,
    clock: u64,
    bytes: usize,
}

impl Art {
    /// Returns the picture once ready, and starts loading it the first time.
    pub fn get(&mut self, path: &Path, max: u32, worker: &Worker) -> Option<Handle<Image>> {
        self.clock += 1;
        if let Some((picture, used)) = self.pictures.get_mut(path) {
            *used = self.clock;
            return match picture {
                Picture::Ready(handle, _) => Some(handle.clone()),
                _ => None,
            };
        }
        self.pictures.insert(path.into(), (Picture::Loading, self.clock));
        let path = path.to_path_buf();
        worker.run(move || {
            let picture = decode(&path, max);
            Msg::Picture(path, picture)
        });
        None
    }

    /// True when the file turned out to be missing or broken.
    pub fn failed(&self, path: &Path) -> bool {
        matches!(self.pictures.get(path), Some((Picture::Failed, _)))
    }

    pub fn store(&mut self, path: PathBuf, picture: Option<Image>, images: &mut Assets<Image>) {
        self.clock += 1;
        let picture = match picture {
            Some(image) => {
                let bytes = image.data.as_ref().map_or(0, Vec::len);
                self.bytes += bytes;
                Picture::Ready(images.add(image), bytes)
            }
            None => Picture::Failed,
        };
        self.pictures.insert(path, (picture, self.clock));
        while self.bytes > BUDGET {
            let ready = self.pictures.iter().filter(|(_, (p, _))| matches!(p, Picture::Ready(..)));
            let Some(path) = ready.min_by_key(|(_, (_, used))| *used).map(|(path, _)| path.clone()) else { break };
            if let Some((Picture::Ready(_, bytes), _)) = self.pictures.remove(&path) {
                self.bytes -= bytes;
            }
        }
    }
}

/// Shrinks to the size it is shown at, which keeps edges clean and memory low.
fn decode(path: &Path, max: u32) -> Option<Image> {
    let bytes = std::fs::read(path).ok()?;
    let mut picture = image::load_from_memory(&bytes).ok()?;
    if picture.color().has_alpha() {
        picture = trim(picture);
    }
    if picture.width() > max {
        picture = picture.resize(max, u32::MAX, image::imageops::FilterType::Triangle);
    }
    Some(Image::from_dynamic(picture.to_rgba8().into(), true, RenderAssetUsages::RENDER_WORLD))
}

/// Cuts away the empty space around a logo, so it lines up with the text below it.
fn trim(picture: image::DynamicImage) -> image::DynamicImage {
    let pixels = picture.to_rgba8();
    let solid = pixels.enumerate_pixels().filter(|(_, _, pixel)| pixel[3] > 24);
    let bounds = solid.fold(None, |bounds: Option<[u32; 4]>, (x, y, _)| {
        let [left, top, right, bottom] = bounds.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    });
    match bounds {
        Some([left, top, right, bottom]) => picture.crop_imm(left, top, right - left + 1, bottom - top + 1),
        None => picture,
    }
}
