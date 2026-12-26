//! Copies files and folders without following links.
use std::fs::{self, File, FileType, Metadata, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Saves are small. Anything above is the wrong folder.
const MOST_FILES: usize = 20_000;
const MOST_BYTES: u64 = 4 << 30;
const MOST_DEEP: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub files: usize,
    pub bytes: u64,
}

impl Size {
    fn add(&mut self, bytes: u64) -> Result<(), String> {
        self.files += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        if self.files > MOST_FILES || self.bytes > MOST_BYTES {
            return Err("This folder is too large to be a save folder.".into());
        }
        Ok(())
    }
}

/// Windows has more kinds of links than the usual one, and all of them count.
fn is_link(about: &Metadata) -> bool {
    #[cfg(windows)]
    {
        const REPARSE_POINT: u32 = 0x400;
        if std::os::windows::fs::MetadataExt::file_attributes(about) & REPARSE_POINT != 0 {
            return true;
        }
    }
    about.file_type().is_symlink()
}

fn is_plain(kind: FileType) -> bool {
    kind.is_file() || kind.is_dir()
}

/// Opens a file, but not through a link that took its place a moment ago.
fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Goes through everything below `place`, folders before what is in them. Links and devices are left out.
fn walk(place: &Path, each: &mut dyn FnMut(&Path, &Metadata) -> Result<(), String>) -> Result<(), String> {
    fn inner(
        path: &Path,
        deep: usize,
        each: &mut dyn FnMut(&Path, &Metadata) -> Result<(), String>,
    ) -> Result<(), String> {
        let unreadable = |_| format!("{} cannot be read.", path.display());
        let about = fs::symlink_metadata(path).map_err(unreadable)?;
        if is_link(&about) || !is_plain(about.file_type()) {
            return Ok(());
        }
        if deep > MOST_DEEP {
            return Err("This folder is too deep to be a save folder.".into());
        }
        each(path, &about)?;
        if about.is_dir() {
            for entry in fs::read_dir(path).map_err(unreadable)? {
                inner(&entry.map_err(unreadable)?.path(), deep + 1, each)?;
            }
        }
        Ok(())
    }
    inner(place, 0, each)
}

pub fn measure(place: &Path, size: &mut Size) -> Result<(), String> {
    walk(place, &mut |_, about| if about.is_file() { size.add(about.len()) } else { Ok(()) })
}

pub fn has_links(place: &Path) -> bool {
    fn inner(path: &Path, deep: usize) -> bool {
        // What cannot be looked at counts as one.
        let Ok(about) = fs::symlink_metadata(path) else { return true };
        if is_link(&about) || deep > MOST_DEEP {
            return true;
        }
        if !about.is_dir() {
            return false;
        }
        let Ok(entries) = fs::read_dir(path) else { return true };
        entries.into_iter().any(|entry| entry.map_or(true, |entry| inner(&entry.path(), deep + 1)))
    }
    inner(place, 0)
}

/// When something below was last changed, in Unix seconds.
pub fn changed(place: &Path) -> Option<u64> {
    let mut newest = None;
    let mut size = Size::default();
    let _ = walk(place, &mut |_, about| {
        if about.is_file() {
            let time = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            newest = newest.max(time.map(|time| time.as_secs()));
            size.add(0)?;
        }
        Ok(())
    });
    newest
}

/// Copies a file or folder to a place where nothing is yet, with the times games sort their saves by.
pub fn copy(from: &Path, to: &Path, size: &mut Size) -> Result<(), String> {
    walk(from, &mut |path, about| {
        let below = path.strip_prefix(from).unwrap_or(Path::new(""));
        let target = if below.as_os_str().is_empty() { to.to_owned() } else { to.join(below) };
        let failed = |_| format!("{} could not be copied.", path.display());
        if about.is_dir() {
            return fs::create_dir(&target).map_err(failed);
        }
        size.add(about.len())?;
        copy_file(path, &target).map_err(failed)
    })
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = open(from)?;
    let mut target = OpenOptions::new().write(true).create_new(true).open(to)?;
    let about = source.metadata()?;
    let copied = io::copy(&mut source, &mut target)?;
    if copied != about.len() {
        // The game is writing it right now.
        return Err(io::ErrorKind::Interrupted.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = about.permissions().mode() & 0o777;
        target.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    if let Ok(time) = about.modified() {
        target.set_modified(time)?;
    }
    target.sync_all()
}

/// Whether a place still holds what is in its copy.
pub fn is_same(place: &Path, copy: &Path) -> bool {
    let list = |root: &Path| {
        let mut found = Vec::new();
        let listed = walk(root, &mut |path, about| {
            let below = path.strip_prefix(root).map(Path::to_owned).unwrap_or_default();
            found.push((below, about.is_dir(), if about.is_dir() { 0 } else { about.len() }));
            if found.len() > 2 * MOST_FILES { Err(String::new()) } else { Ok(()) }
        });
        found.sort();
        listed.is_ok().then_some(found)
    };
    let (Some(ours), Some(theirs)) = (list(place), list(copy)) else { return false };
    ours == theirs
        && ours.iter().filter(|(_, folder, _)| !folder).all(|(below, ..)| {
            let at = |root: &Path| if below.as_os_str().is_empty() { root.to_owned() } else { root.join(below) };
            same_bytes(&at(place), &at(copy)).unwrap_or(false)
        })
}

fn same_bytes(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (io::BufReader::new(open(a)?), io::BufReader::new(open(b)?));
    let (mut ours, mut theirs) = ([0; 8192], [0; 8192]);
    loop {
        let read = a.read(&mut ours)?;
        if read == 0 {
            return Ok(b.read(&mut theirs)? == 0);
        }
        if b.read_exact(&mut theirs[..read]).is_err() || ours[..read] != theirs[..read] {
            return Ok(false);
        }
    }
}

/// Puts a copy in the place of what is there, which must be backed up by now. The new files are complete before the
/// old ones move, and the old ones return if that fails.
pub fn replace(copy: &Path, place: &Path) -> Result<(), String> {
    let failed = |_| format!("{} could not be replaced.", place.display());
    let above = place.parent().ok_or("This place has no folder.")?;
    fs::create_dir_all(above).map_err(failed)?;
    let (new, old) = (free_name(place, "new"), free_name(place, "old"));
    let copied = self::copy(copy, &new, &mut Size::default());
    if copied.is_err() {
        remove(&new);
        return copied;
    }
    let there = fs::symlink_metadata(place).is_ok();
    if there && let Err(error) = fs::rename(place, &old) {
        remove(&new);
        return Err(failed(error));
    }
    if let Err(error) = fs::rename(&new, place) {
        if there {
            let _ = fs::rename(&old, place);
        }
        remove(&new);
        return Err(failed(error));
    }
    if there {
        remove(&old);
    }
    Ok(())
}

/// Next to the place, so that moving is instant.
fn free_name(place: &Path, kind: &str) -> PathBuf {
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|number| place.with_file_name(format!("{name}.onlauncher-{kind}-{number}")))
        .find(|path| fs::symlink_metadata(path).is_err())
        .unwrap_or_else(|| place.with_file_name("onlauncher"))
}

/// Never goes through links. Whatever cannot be removed stays.
fn remove(path: &Path) {
    let Ok(about) = fs::symlink_metadata(path) else { return };
    let _ = if about.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}
