//! Loads pictures from disk and hands them to the graphics card without holding up a frame. Keeps the recent ones.
use crate::worker::{Msg, Worker, catch};
use bevy::{
    asset::RenderAssetUsages,
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, RenderApp,
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, FilterMode, Origin3d, Sampler, SamplerDescriptor, TexelCopyBufferLayout, TexelCopyTextureInfo,
            TextureAspect, TextureViewDescriptor,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

/// Memory for pictures that are not on screen at the moment.
const BUDGET: usize = 512 << 20;
/// Pictures asked for within this many frames are still on screen.
const RECENT: u64 = 2;
const HERO_PIXELS: u32 = 3840;
/// Width of the blurred copy, and how far it is blurred. Together they look like frosted glass.
const SOFT_PIXELS: u32 = 256;
const BLUR: f32 = 2.6;
/// The same for a picture that fills the window without being made for it. No other picture may have this width.
pub const HAZE_PIXELS: u32 = 96;
const HAZE: f32 = 5.0;
/// Graphics cards refuse anything longer.
const LONGEST: u32 = 8192;
/// Few enough to leave the other cores to the interface.
const THREADS: usize = 3;
/// How much of a picture is sent to the graphics card at once, and the rest in between.
const PIECE: usize = 1 << 20;
const REST: Duration = Duration::from_millis(2);

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Art>().add_systems(Startup, connect).add_systems(First, |mut art: ResMut<Art>| art.frame += 1);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(ExtractSchedule, show);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Loading,
    Failed,
    Ready,
    /// Freed while a game runs. The screen still has the handles.
    Away,
}

struct Entry {
    state: State,
    sharp: Option<Handle<Image>>,
    soft: Option<Handle<Image>>,
    bytes: usize,
    /// The frame it was last asked for.
    used: u64,
    wants_soft: bool,
}

/// Game art for the whole window, and a small blurred copy of it for glass.
#[derive(Clone, Default, PartialEq)]
pub struct Hero {
    pub sharp: Handle<Image>,
    pub soft: Handle<Image>,
}

/// A picture that is ready to use.
pub struct Loaded {
    image: Box<Image>,
    /// Set when the pixels are on the graphics card already.
    sent: Option<GpuImage>,
    soft: Option<Box<Image>>,
}

/// A file, and the widest it may be. The same cover can be small on one screen and large on another.
pub type Key = (PathBuf, u32);

#[derive(Resource, Default)]
pub struct Art {
    pictures: HashMap<Key, Entry>,
    broken: HashSet<PathBuf>,
    /// Broken ones that were fetched again. Once is enough, as the next copy may be no better.
    again: HashSet<PathBuf>,
    frame: u64,
    bytes: usize,
    jobs: Arc<Jobs>,
    started: bool,
    /// Nothing can be seen, so nothing is loaded.
    asleep: bool,
    card: Option<Card>,
    /// Pictures the renderer does not know about yet.
    fresh: Vec<(AssetId<Image>, GpuImage)>,
}

/// Pictures to load. Those asked for last come first, so what is on screen never waits for what was passed by.
#[derive(Default)]
struct Jobs {
    waiting: Mutex<Vec<Job>>,
    added: Condvar,
}

struct Job {
    frame: u64,
    key: Key,
    soft: bool,
}

impl Jobs {
    fn next(&self) -> Option<Job> {
        let mut jobs = self.waiting.lock().ok()?;
        loop {
            let first = jobs.iter().enumerate().max_by_key(|(at, job)| (job.frame, std::cmp::Reverse(*at)));
            if let Some((at, _)) = first {
                return Some(jobs.remove(at));
            }
            jobs = self.added.wait(jobs).ok()?;
        }
    }
}

impl Art {
    /// Returns the picture once ready, and starts loading it the first time.
    pub fn get(&mut self, path: &Path, max: u32, worker: &Worker) -> Option<Handle<Image>> {
        self.load(path, max, false, worker)?.sharp.clone()
    }

    /// Only a very blurred copy, to fill the window with a picture that is too small for that.
    pub fn blurred(&mut self, path: &Path, worker: &Worker) -> Option<Handle<Image>> {
        self.get(path, HAZE_PIXELS, worker)
    }

    /// The largest copy there is of a picture, for the time until the wanted one is loaded.
    pub fn stand_in(&self, path: &Path) -> Option<Handle<Image>> {
        let copies = self.pictures.iter().filter(|((file, width), _)| file == path && *width != HAZE_PIXELS);
        let ready = copies.filter(|(_, entry)| entry.state == State::Ready);
        ready.max_by_key(|((_, width), _)| *width).and_then(|(_, entry)| entry.sharp.clone())
    }

    /// Like `get`, for art that fills the window.
    pub fn hero(&mut self, path: &Path, worker: &Worker) -> Option<Hero> {
        let entry = self.load(path, HERO_PIXELS, true, worker)?;
        let sharp = entry.sharp.clone()?;
        let soft = entry.soft.clone().unwrap_or_else(|| sharp.clone());
        Some(Hero { sharp, soft })
    }

    fn load(&mut self, path: &Path, max: u32, wants_soft: bool, worker: &Worker) -> Option<&Entry> {
        if self.asleep {
            return None;
        }
        let key = (path.to_path_buf(), max);
        if !self.pictures.contains_key(&key) {
            let entry =
                Entry { state: State::Loading, sharp: None, soft: None, bytes: 0, used: self.frame, wants_soft };
            self.pictures.insert(key.clone(), entry);
            self.order(Job { frame: self.frame, key: key.clone(), soft: wants_soft }, worker);
        }
        let entry = self.pictures.get_mut(&key)?;
        entry.used = self.frame;
        (entry.state == State::Ready).then_some(entry)
    }

    fn order(&mut self, job: Job, worker: &Worker) {
        if !std::mem::replace(&mut self.started, true) {
            for _ in 0..THREADS {
                let (jobs, card) = (self.jobs.clone(), self.card.clone());
                worker.keep_running(move || {
                    let job = jobs.next()?;
                    let picture = catch(|| decode(&job.key.0, job.key.1, job.soft)).flatten().map(|(image, soft)| {
                        let (image, sent) = match &card {
                            Some(card) => card.send(image),
                            None => (image, None),
                        };
                        Loaded { image: Box::new(image), sent, soft: soft.map(Box::new) }
                    });
                    Some(Msg::Picture(job.key, picture))
                });
            }
        }
        if let Ok(mut jobs) = self.jobs.waiting.lock() {
            jobs.push(job);
            self.jobs.added.notify_one();
        }
    }

    /// Frees the memory of every picture. The ones on screen keep their handles, so that
    /// [`Art::bring_back`] can fill them again without anything having to be drawn anew.
    pub fn put_away(&mut self, images: &mut Assets<Image>) {
        self.asleep = true;
        self.bytes = 0;
        self.fresh.clear();
        self.broken.clear();
        if let Ok(mut jobs) = self.jobs.waiting.lock() {
            jobs.clear();
        }
        let frame = self.frame;
        self.pictures.retain(|_, entry| {
            for handle in [&entry.sharp, &entry.soft].into_iter().flatten() {
                // Removing it would not free the texture while handles remain; a single pixel does.
                let _ = images.insert(handle.id(), Image::default());
            }
            (entry.state, entry.bytes) = (State::Away, 0);
            entry.used + RECENT >= frame
        });
    }

    /// Loads pictures again that are asked for from now on, and none of those from before.
    pub fn wake(&mut self) {
        self.asleep = false;
    }

    pub fn bring_back(&mut self, worker: &Worker) {
        self.asleep = false;
        let away = self.pictures.iter_mut().filter(|(_, entry)| entry.state == State::Away);
        let jobs: Vec<_> = away
            .map(|(key, entry)| {
                entry.state = State::Loading;
                Job { frame: self.frame, key: key.clone(), soft: entry.wants_soft }
            })
            .collect();
        for job in jobs {
            self.order(job, worker);
        }
    }

    /// The way to the graphics card, for pictures that are not files.
    pub fn card(&self) -> Option<Card> {
        self.card.clone()
    }

    /// Shows a picture that is on the graphics card already.
    pub fn adopt(&mut self, picture: GpuImage, images: &mut Assets<Image>) -> Handle<Image> {
        let texture_descriptor = picture.texture_descriptor.clone();
        // Keeps the renderer from making an empty texture of its own.
        let asset_usage = RenderAssetUsages::MAIN_WORLD;
        let handle = images.add(Image { data: None, texture_descriptor, asset_usage, ..default() });
        self.fresh.push((handle.id(), picture));
        handle
    }

    pub fn is_ready(&self) -> bool {
        !self.pictures.values().any(|entry| entry.state == State::Loading)
    }

    /// True when the file turned out to be missing or broken.
    pub fn failed(&self, path: &Path) -> bool {
        self.broken.contains(path)
    }

    /// Call this when a file was fetched. False if it is still the one that can't be shown.
    pub fn renew(&mut self, path: &Path) -> bool {
        if !self.broken.contains(path) {
            return true;
        }
        if !self.again.insert(path.to_owned()) {
            return false;
        }
        self.broken.remove(path);
        self.pictures.retain(|(file, _), entry| file != path || entry.state != State::Failed);
        true
    }

    pub fn store(&mut self, key: Key, picture: Option<Loaded>, images: &mut Assets<Image>) {
        // One that was still on its way when everything was put away is loaded again later.
        let Some(entry) = self.pictures.get_mut(&key).filter(|entry| entry.state != State::Away) else { return };
        entry.used = self.frame;
        self.bytes -= std::mem::take(&mut entry.bytes);
        entry.state = match picture {
            Some(Loaded { image, sent, soft }) => {
                entry.bytes = image.width() as usize * image.height() as usize * 4;
                self.bytes += entry.bytes;
                let handle = fill(&mut entry.sharp, *image, images);
                self.fresh.extend(sent.map(|picture| (handle, picture)));
                if let Some(soft) = soft {
                    fill(&mut entry.soft, *soft, images);
                }
                State::Ready
            }
            None => {
                if !self.again.contains(&key.0) {
                    onlauncher_core::meta::forget_image(&key.0);
                }
                self.broken.insert(key.0);
                State::Failed
            }
        };
        while self.bytes > BUDGET {
            let ready = self.pictures.iter().filter(|(_, entry)| entry.state == State::Ready);
            let Some(key) = ready.min_by_key(|(_, entry)| entry.used).map(|(key, _)| key.clone()) else { break };
            if let Some(entry) = self.pictures.remove(&key) {
                self.bytes -= entry.bytes;
            }
        }
    }
}

/// Puts an image where the screen already looks for it, if it was there before.
fn fill(place: &mut Option<Handle<Image>>, image: Image, images: &mut Assets<Image>) -> AssetId<Image> {
    match place {
        Some(handle) => {
            // Can't fail: the handle keeps its place taken.
            let _ = images.insert(handle.id(), image);
            handle.id()
        }
        None => place.insert(images.add(image)).id(),
    }
}

/// The way to the graphics card from any thread. Bevy would send a whole picture within one frame.
#[derive(Clone)]
pub struct Card {
    device: RenderDevice,
    queue: RenderQueue,
    sampler: Sampler,
    /// Lets one picture through at a time.
    turn: Arc<Mutex<()>>,
}

fn connect(mut art: ResMut<Art>, device: Option<Res<RenderDevice>>, queue: Option<Res<RenderQueue>>) {
    let (Some(device), Some(queue)) = (device, queue) else { return };
    let smooth = SamplerDescriptor { mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..default() };
    let sampler = device.create_sampler(&smooth);
    art.card = Some(Card { device: device.clone(), queue: queue.clone(), sampler, turn: default() });
}

impl Card {
    fn send(&self, mut image: Image) -> (Image, Option<GpuImage>) {
        let Some(pixels) = image.data.take() else { return (image, None) };
        let sent = self.make(&image);
        self.write(&sent, &pixels, REST);
        // Keeps the renderer from making an empty texture of its own.
        image.asset_usage = RenderAssetUsages::MAIN_WORLD;
        (image, Some(sent))
    }

    /// Room for a picture like this one, without its pixels.
    pub fn make(&self, image: &Image) -> GpuImage {
        let texture = self.device.create_texture(&image.texture_descriptor);
        GpuImage {
            texture_view: texture.create_view(&TextureViewDescriptor::default()),
            texture,
            sampler: self.sampler.clone(),
            texture_descriptor: image.texture_descriptor.clone(),
            texture_view_descriptor: None,
            had_data: true,
        }
    }

    /// Sends four bytes per pixel in small pieces, with a rest after each.
    pub fn write(&self, picture: &GpuImage, pixels: &[u8], rest: Duration) {
        let width = picture.texture_descriptor.size.width;
        let row = width as usize * 4;
        let rows = (PIECE / row.max(1)).max(1);
        for (piece, pixels) in pixels.chunks(rows * row).enumerate() {
            let turn = self.turn.lock();
            self.queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &picture.texture,
                    mip_level: 0,
                    origin: Origin3d { x: 0, y: (piece * rows) as u32, z: 0 },
                    aspect: TextureAspect::All,
                },
                pixels,
                TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: None },
                Extent3d { width, height: (pixels.len() / row) as u32, depth_or_array_layers: 1 },
            );
            std::thread::sleep(rest);
            drop(turn);
        }
    }
}

/// Tells the renderer about pictures that were sent.
fn show(mut main: ResMut<MainWorld>, mut pictures: ResMut<RenderAssets<GpuImage>>) {
    if let Some(mut art) = main.get_resource_mut::<Art>() {
        for (id, picture) in art.fresh.drain(..) {
            pictures.insert(id, picture);
        }
    }
}

/// Shrinks to the size it is shown at, which keeps edges clean and memory low.
fn decode(path: &Path, max: u32, soft: bool) -> Option<(Image, Option<Image>)> {
    let bytes = std::fs::read(path).ok()?;
    let mut picture = image::load_from_memory(&bytes).ok()?;
    if picture.color().has_alpha() {
        picture = trim(picture);
    }
    if picture.width() > max || picture.height() > LONGEST {
        picture = picture.resize(max, LONGEST, image::imageops::FilterType::Triangle);
    }
    let ready = |picture: image::RgbaImage| Image::from_dynamic(picture.into(), true, RenderAssetUsages::RENDER_WORLD);
    let soft = soft.then(|| {
        let small = picture.resize(SOFT_PIXELS, LONGEST, image::imageops::FilterType::Triangle);
        ready(image::imageops::fast_blur(&small.into_rgba8(), BLUR))
    });
    let picture = picture.into_rgba8();
    let picture = if max == HAZE_PIXELS { image::imageops::fast_blur(&picture, HAZE) } else { picture };
    Some((ready(picture), soft))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_picture_is_fetched_again_once() {
        let folder = onlauncher_core::data_dir().join("cache/sharp");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("image-00000000000000aa.jpg");
        let own = folder.join("mine.jpg");
        let (mut art, mut images) = (Art::default(), Assets::<Image>::default());
        let mut fail = |art: &mut Art, path: &Path| {
            std::fs::write(path, "no picture").unwrap();
            let entry = Entry { state: State::Loading, sharp: None, soft: None, bytes: 0, used: 0, wants_soft: false };
            art.pictures.insert((path.into(), 512), entry);
            art.store((path.into(), 512), None, &mut images);
            assert!(art.failed(path));
        };
        fail(&mut art, &path);
        assert!(!path.exists(), "so that it is fetched again");
        // The new file is there.
        assert!(art.renew(&path) && !art.failed(&path) && art.pictures.is_empty());
        fail(&mut art, &path);
        assert!(path.exists() && !art.renew(&path) && !art.renew(&path), "never asked for a third time");
        fail(&mut art, &own);
        assert!(own.exists());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(own).unwrap();
    }

    #[test]
    fn pictures_fit_the_graphics_card() {
        let path = std::env::temp_dir().join(format!("onlauncher-tall-{}.png", std::process::id()));
        image::RgbImage::new(4, 9000).save(&path).unwrap();
        let loaded = decode(&path, 512, true);
        std::fs::remove_file(&path).unwrap();
        let (sharp, soft) = loaded.unwrap();
        assert!(sharp.width() <= 512 && sharp.height() == LONGEST);
        assert!(soft.unwrap().height() <= LONGEST);
    }
}
