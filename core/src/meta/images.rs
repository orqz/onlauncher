//! Pictures from the web, kept on disk.
use super::*;
use crate::files::{hash, write_atomic};
use std::sync::atomic::{AtomicUsize, Ordering};

const IMAGE_LIMIT: u64 = 12 << 20;
const DOWNLOAD_THREADS: usize = 6;

/// File extension for the formats the interface can show, by magic bytes.
pub(crate) fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Some("png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// Where a picture is kept, without its extension.
fn image_base(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("image-{:016x}", hash(url)))
}

pub(crate) fn saved_image(dir: &Path, url: &str) -> Option<PathBuf> {
    let base = image_base(dir, url);
    let saved = ["jpg", "png", "webp"].map(|ext| base.with_extension(ext));
    saved.into_iter().find(|p| p.is_file())
}

/// Removes a downloaded picture that cannot be shown, so that it is fetched again. Returns whether it is gone; other
/// files than those that onlauncher downloaded are never touched.
pub fn forget_image(path: &Path) -> bool {
    use std::path::Component;
    let inside = path
        .strip_prefix(cache_dir())
        .is_ok_and(|rest| rest.components().all(|part| matches!(part, Component::Normal(_))));
    let hash = path.file_stem().and_then(|name| name.to_str()?.strip_prefix("image-"));
    let ours = hash.is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    inside && ours && fs::remove_file(path).is_ok()
}

pub(super) fn image(dir: &Path, url: &str) -> Option<PathBuf> {
    if !url.starts_with("https://") {
        return None;
    }
    if let Some(path) = saved_image(dir, url) {
        return Some(path);
    }
    let bytes = fetch(url, IMAGE_LIMIT).ok()?;
    let path = image_base(dir, url).with_extension(image_extension(&bytes)?);
    // Another thread may have saved the same picture just now.
    (write_atomic(&path, &bytes).is_ok() || path.is_file()).then_some(path)
}

/// Fetches one picture per entry, trying its candidates in order.
pub(super) fn download_all(wanted: &[Vec<String>]) -> Vec<Option<PathBuf>> {
    download_to(&cache_dir(), wanted)
}

pub(crate) fn download_to(dir: &Path, wanted: &[Vec<String>]) -> Vec<Option<PathBuf>> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![None; wanted.len()]);
    thread::scope(|scope| {
        for _ in 0..DOWNLOAD_THREADS.min(wanted.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(urls) = wanted.get(i) else { break };
                    let found = urls.iter().find_map(|url| image(dir, url));
                    if let Ok(mut results) = results.lock() {
                        results[i] = found;
                    }
                }
            });
        }
    });
    results.into_inner().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_downloaded_pictures_are_thrown_away() {
        let dir = cache_dir().join("sharp");
        fs::create_dir_all(&dir).unwrap();
        let picture = image_base(&dir, "https://example.com/broken").with_extension("jpg");
        let outside = data_dir().join("image-0123456789abcdef.jpg");
        let other = dir.join("cover.jpg");
        for path in [&picture, &outside, &other] {
            fs::write(path, "x").unwrap();
        }
        let around = dir.join("../../image-0123456789abcdef.jpg");
        assert!(!forget_image(&outside) && !forget_image(&other) && !forget_image(&around));
        assert!(forget_image(&picture) && !picture.exists() && outside.exists() && other.exists());
        fs::remove_file(outside).unwrap();
    }

    #[test]
    fn sniffs_images() {
        assert_eq!(image_extension(b"\xFF\xD8\xFF\xE0rest"), Some("jpg"));
        assert_eq!(image_extension(b"\x89PNG\r\n\x1A\nrest"), Some("png"));
        assert_eq!(image_extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_extension(b"\0\0\0\x20ftypavif"), None);
        assert_eq!(image_extension(b"<html>"), None);
        assert_eq!(image_extension(b""), None);
    }
}
