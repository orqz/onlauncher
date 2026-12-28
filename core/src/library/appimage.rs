//! Files inside an AppImage: a Linux program with a packed folder (SquashFS) behind it. Such files come from anywhere,
//! so every number in them is checked, only small parts are read, and nothing is ever run.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// More than any icon takes.
const LARGEST: usize = 8 << 20;
/// Lists come in pieces of this size.
const PIECE: usize = 8 << 10;
const NO_FRAGMENT: u32 = u32::MAX;
const MOST_LINKS: usize = 8;

pub(super) struct AppImage {
    file: File,
    /// Where the packed folder begins.
    start: u64,
    zstd: bool,
    block: usize,
    root: u64,
    inodes: u64,
    folders: u64,
    fragments: u64,
}

enum Inode {
    /// Its list of names: the piece it begins in, the offset in that piece, and its length.
    Folder {
        piece: u32,
        offset: u16,
        length: usize,
    },
    File {
        start: u64,
        size: usize,
        fragment: u32,
        offset: usize,
        blocks: Vec<u32>,
    },
    Link(String),
}

/// Reads across the ends of pieces.
struct Pieces<'a> {
    image: &'a mut AppImage,
    next: u64,
    left: Vec<u8>,
}

impl Pieces<'_> {
    fn take(&mut self, length: usize) -> Option<Vec<u8>> {
        while self.left.len() < length.min(LARGEST) {
            let head = u16::from_le_bytes(self.image.bytes(self.next, 2)?.try_into().ok()?);
            let size = usize::from(head & 0x7fff);
            let piece = self.image.unpacked(self.next + 2, size, head & 0x8000 == 0, PIECE)?;
            if piece.is_empty() {
                return None;
            }
            self.next += 2 + size as u64;
            self.left.extend(piece);
        }
        (length <= self.left.len()).then(|| self.left.drain(..length).collect())
    }

    fn number<const N: usize>(&mut self) -> Option<u64> {
        let mut bytes = [0; 8];
        bytes[..N].copy_from_slice(&self.take(N)?);
        Some(u64::from_le_bytes(bytes))
    }
}

impl AppImage {
    pub fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut head = [0; 64];
        file.read_exact(&mut head).ok()?;
        if !head.starts_with(b"\x7fELF") || &head[8..11] != b"AI\x02" {
            return None;
        }
        let number = |at: usize, size: usize| {
            head[at..at + size].iter().rev().fold(0u64, |number, byte| number << 8 | u64::from(*byte))
        };
        // The packed folder follows the last section of the program.
        let (table, size, count) = match head[4] {
            2 => (number(40, 8), number(58, 2), number(60, 2)),
            _ => (number(32, 4), number(46, 2), number(48, 2)),
        };
        let start = table.checked_add(size * count)?;
        let mut image = Self { file, start, zstd: false, block: 0, root: 0, inodes: 0, folders: 0, fragments: 0 };
        let about = image.bytes(0, 96).filter(|about| about.starts_with(b"hsqs"))?;
        let number = |at: usize, size: usize| {
            about[at..at + size].iter().rev().fold(0u64, |number, byte| number << 8 | u64::from(*byte))
        };
        image.zstd = match number(20, 2) {
            1 => false,
            6 => true,
            _ => return None,
        };
        image.block = usize::try_from(number(12, 4)).ok().filter(|size| (4096..=1 << 20).contains(size))?;
        (image.root, image.inodes, image.folders) = (number(32, 8), number(64, 8), number(72, 8));
        image.fragments = number(80, 8);
        Some(image)
    }

    fn bytes(&mut self, at: u64, length: usize) -> Option<Vec<u8>> {
        let mut bytes = vec![0; Some(length).filter(|length| *length <= LARGEST)?];
        self.file.seek(SeekFrom::Start(self.start.checked_add(at)?)).ok()?;
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    fn unpacked(&mut self, at: u64, length: usize, packed: bool, most: usize) -> Option<Vec<u8>> {
        let bytes = self.bytes(at, length)?;
        if !packed {
            return Some(bytes);
        }
        let mut whole = vec![];
        let most = most as u64;
        if self.zstd {
            ruzstd::decoding::StreamingDecoder::new(&*bytes).ok()?.take(most).read_to_end(&mut whole).ok()?;
        } else {
            flate2::read::ZlibDecoder::new(&*bytes).take(most).read_to_end(&mut whole).ok()?;
        }
        Some(whole)
    }

    /// Reads from a place in a table: the piece it is in, and how far in.
    fn pieces(&mut self, table: u64, piece: u64, offset: usize) -> Option<Pieces<'_>> {
        let mut pieces = Pieces { next: table.checked_add(piece)?, image: self, left: vec![] };
        pieces.take(offset)?;
        Some(pieces)
    }

    fn inode(&mut self, place: u64) -> Option<Inode> {
        let block = self.block;
        let mut from = self.pieces(self.inodes, place >> 16, (place & 0xffff) as usize)?;
        let kind = from.number::<2>()?;
        from.take(14)?;
        // Every kind has a longer form, for large files and folders.
        Some(match kind {
            1 | 8 => {
                let (piece, length, offset);
                if kind == 1 {
                    piece = from.number::<4>()?;
                    from.take(4)?;
                    (length, offset) = (from.number::<2>()?, from.number::<2>()?);
                } else {
                    from.take(4)?;
                    length = from.number::<4>()?;
                    piece = from.number::<4>()?;
                    from.take(6)?;
                    offset = from.number::<2>()?;
                }
                // The length counts the entries for the folder itself and the one above, which are not there.
                Inode::Folder {
                    piece: piece as u32,
                    offset: offset as u16,
                    length: (length as usize).saturating_sub(3),
                }
            }
            2 | 9 => {
                let (start, size, fragment, offset);
                if kind == 2 {
                    start = from.number::<4>()?;
                    (fragment, offset) = (from.number::<4>()?, from.number::<4>()?);
                    size = from.number::<4>()?;
                } else {
                    (start, size) = (from.number::<8>()?, from.number::<8>()?);
                    from.take(12)?;
                    (fragment, offset) = (from.number::<4>()?, from.number::<4>()?);
                    from.take(4)?;
                }
                let size = usize::try_from(size).ok().filter(|size| *size <= LARGEST)?;
                let fragment = fragment as u32;
                let count = if fragment == NO_FRAGMENT { size.div_ceil(block) } else { size / block };
                let blocks = (0..count).map(|_| Some(from.number::<4>()? as u32)).collect::<Option<_>>()?;
                Inode::File { start, size, fragment, offset: offset as usize, blocks }
            }
            3 | 10 => {
                from.take(4)?;
                let length = from.number::<4>()?.min(4096) as usize;
                Inode::Link(String::from_utf8(from.take(length)?).ok()?)
            }
            _ => return None,
        })
    }

    /// The names in a folder and where their entries are.
    fn list(&mut self, folder: u64) -> Option<Vec<(String, u64)>> {
        let Inode::Folder { piece, offset, length } = self.inode(folder)? else { return None };
        let mut from = self.pieces(self.folders, piece.into(), offset.into())?;
        let (mut left, mut found) = (length.min(LARGEST), vec![]);
        while left >= 12 {
            let (count, piece) = (from.number::<4>()?, from.number::<4>()?);
            from.take(4)?;
            left -= 12;
            for _ in 0..=count.min(255) {
                let offset = from.number::<2>()?;
                from.take(4)?;
                let size = from.number::<2>()? as usize + 1;
                let name = String::from_utf8_lossy(&from.take(size)?).into_owned();
                found.push((name, piece << 16 | offset));
                left = left.saturating_sub(8 + size);
            }
        }
        Some(found)
    }

    /// The names at the top level.
    pub fn names(&mut self) -> Vec<String> {
        let list = self.list(self.root).unwrap_or_default();
        list.into_iter().map(|(name, _)| name).collect()
    }

    /// A file in there, such as `usr/share/cake.png`. Follows links that stay inside.
    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut path: Vec<String> = path.split('/').map(str::to_owned).collect();
        for _ in 0..MOST_LINKS {
            let (mut at, mut link) = (self.root, None);
            for (depth, name) in path.iter().enumerate() {
                at = self.list(at)?.into_iter().find(|(known, _)| known == name)?.1;
                match self.inode(at)? {
                    Inode::Link(to) => {
                        link = Some((depth, to));
                        break;
                    }
                    Inode::File { start, size, fragment, offset, blocks } if depth + 1 == path.len() => {
                        return self.contents(start, size, fragment, offset, &blocks);
                    }
                    _ => {}
                }
            }
            let (depth, to) = link.filter(|(_, to)| !to.starts_with('/'))?;
            let rest = path.split_off(depth + 1);
            path.pop();
            for part in to.split('/').map(str::to_owned).chain(rest) {
                match &*part {
                    "" | "." => {}
                    ".." => _ = path.pop()?,
                    _ => path.push(part),
                }
            }
        }
        None
    }

    fn contents(&mut self, start: u64, size: usize, fragment: u32, offset: usize, blocks: &[u32]) -> Option<Vec<u8>> {
        // The two halves of the number for a block: how long it is, and whether it is left as it was.
        let part = |number: u32| ((number & 0xff_ffff) as usize, number & 0x100_0000 == 0);
        let (mut at, mut whole) = (start, vec![]);
        for block in blocks {
            let (length, packed) = part(*block);
            if length == 0 {
                whole.resize((whole.len() + self.block).min(size), 0);
            } else {
                whole.extend(self.unpacked(at, length, packed, self.block)?);
            }
            at = at.checked_add(length as u64)?;
        }
        if fragment != NO_FRAGMENT && whole.len() < size {
            let list = self.fragments.checked_add(u64::from(fragment / 512) * 8)?;
            let piece = u64::from_le_bytes(self.bytes(list, 8)?.try_into().ok()?);
            let mut from = self.pieces(piece, 0, (fragment % 512) as usize * 16)?;
            let (at, (length, packed)) = (from.number::<8>()?, part(from.number::<4>()? as u32));
            let ends = self.unpacked(at, length, packed, self.block)?;
            whole.extend(ends.get(offset..offset.checked_add(size - whole.len())?)?);
        }
        (whole.len() == size).then_some(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    /// Holds nothing that could run: 300 small files, one of 160 KB, and links from `.DirIcon` to the icon.
    const CAKE: &[u8] = include_bytes!("../../testdata/cake.AppImage");

    #[test]
    fn reads_files_through_links() {
        let dir = TempDir::new("appimage");
        let mut image = AppImage::open(&dir.file("cake.AppImage", CAKE)).unwrap();
        assert!(image.names().contains(&"thing.desktop".to_owned()));
        assert!(image.read("thing.desktop").unwrap().starts_with(b"[Desktop Entry]"));
        let icon = image.read("usr/share/icons/hicolor/256x256/apps/thing.png").unwrap();
        assert!(icon.starts_with(b"\x89PNG") && image.read(".DirIcon").unwrap() == icon);
        assert_eq!(image.read("usr/lib/many/part-0299.dat").unwrap(), b"file 299");
        let big: Vec<u8> = (0..40_000u32).flat_map(|at| (at / 50).to_le_bytes()).collect();
        assert!(image.read("usr/lib/big.bin").unwrap() == big);
        assert!(image.read("usr/lib").is_none() && image.read("gone").is_none());
    }

    #[test]
    fn broken_images_are_skipped() {
        let dir = TempDir::new("appimage-broken");
        let look = |bytes: &[u8]| {
            if let Some(mut image) = AppImage::open(&dir.file("x.AppImage", bytes)) {
                let _ = (image.names(), image.read(".DirIcon"), image.read("usr/lib/many/part-0299.dat"));
            }
        };
        (0..CAKE.len()).step_by(CAKE.len() / 40).for_each(|end| look(&CAKE[..end]));
        for at in (0..CAKE.len()).step_by(13) {
            for value in [0, 0x7f, 0xff] {
                let mut bent = CAKE.to_vec();
                bent[at] = value;
                look(&bent);
            }
        }
    }
}
