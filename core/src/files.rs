use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Readers see the old file or the new one, never half of it.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{unique}.tmp", std::process::id()));
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// The path with links resolved. Windows marks such paths with `\\?\`, which other programs don't use, so that goes.
pub(crate) fn resolve(path: &Path) -> io::Result<PathBuf> {
    let real = path.canonicalize()?;
    let short = real.to_str().and_then(|text| text.strip_prefix(r"\\?\")).filter(|text| text.get(1..3) == Some(r":\"));
    Ok(short.map(PathBuf::from).unwrap_or(real))
}

/// For files the user picked. Refuses anything but a plain file, which could go on forever, and files above `largest`.
pub(crate) fn read(path: &Path, largest: u64) -> io::Result<Vec<u8>> {
    if !path.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut bytes = vec![];
    fs::File::open(path)?.take(largest + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > largest { Err(ErrorKind::FileTooLarge.into()) } else { Ok(bytes) }
}

/// FNV-1a: stable between versions, so cached names stay valid.
pub(crate) fn hash(value: impl AsRef<[u8]>) -> u64 {
    value.as_ref().iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}
