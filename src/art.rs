//! Loads pictures from disk off the main thread and keeps the recent ones.
use crate::worker::{Msg, Worker};
use bevy::{asset::RenderAssetUsages, platform::collections::HashMap, prelude::*};
use std::path::{Path, PathBuf};

const KEEP: usize = 140;

#[derive(Resource, Default)]
pub struct Art {
    pictures: HashMap<PathBuf, (Option<Handle<Image>>, u64)>,
    clock: u64,
}

impl Art {
    /// Returns the picture once ready, and starts loading it the first time.
    pub fn get(&mut self, path: &Path, max: u32, worker: &Worker) -> Option<Handle<Image>> {
        self.clock += 1;
        if let Some((picture, used)) = self.pictures.get_mut(path) {
            *used = self.clock;
            return picture.clone();
        }
        self.pictures.insert(path.into(), (None, self.clock));
        let path = path.to_path_buf();
        worker.run(move || {
            let picture = decode(&path, max);
            Msg::Picture(path, picture)
        });
        None
    }

    pub fn store(&mut self, path: PathBuf, picture: Option<Image>, images: &mut Assets<Image>) {
        self.clock += 1;
        self.pictures.insert(path, (picture.map(|p| images.add(p)), self.clock));
        if self.pictures.len() > KEEP {
            let oldest = self.pictures.iter().filter(|(_, (p, _))| p.is_some()).min_by_key(|(_, (_, used))| *used);
            if let Some(path) = oldest.map(|(path, _)| path.clone()) {
                self.pictures.remove(&path);
            }
        }
    }
}

/// Shrinks to the size it is shown at, which keeps edges clean and memory low.
fn decode(path: &Path, max: u32) -> Option<Image> {
    let bytes = std::fs::read(path).ok()?;
    let mut picture = image::load_from_memory(&bytes).ok()?;
    if picture.width() > max {
        picture = picture.resize(max, u32::MAX, image::imageops::FilterType::Triangle);
    }
    Some(Image::from_dynamic(picture.to_rgba8().into(), true, RenderAssetUsages::RENDER_WORLD))
}
