//! The name and the icon inside a Windows program. Such files come from anywhere, so every number in them is checked,
//! only small parts are read, and nothing is ever run.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// More than any icon or list of names takes.
const LARGEST: usize = 4 << 20;
const MOST_ENTRIES: usize = 512;

const ICON: u32 = 3;
const ICON_GROUP: u32 = 14;
const VERSION: u32 = 16;
/// Marks an entry that leads to another list.
const DEEPER: u32 = 1 << 31;

struct Section {
    address: u32,
    offset: u32,
    size: u32,
}

pub(super) struct Exe {
    file: File,
    sections: Vec<Section>,
    /// Address of the list of icons, texts and so on.
    resources: u32,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn read(file: &mut File, offset: u64, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; Some(length).filter(|length| *length <= LARGEST)?];
    file.seek(SeekFrom::Start(offset)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

impl Exe {
    pub fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let start = read(&mut file, 0, 64).filter(|start| start.starts_with(b"MZ"))?;
        let header = u64::from(u32_at(&start, 60)?);
        let about = read(&mut file, header, 24).filter(|about| about.starts_with(b"PE\0\0"))?;
        let (count, length) = (u16_at(&about, 6)?, u16_at(&about, 20)?);
        let options = read(&mut file, header + 24, length.into())?;
        // 64-bit programs have larger numbers before the lists.
        let lists = if u16_at(&options, 0)? == 0x20b { 112 } else { 96 };
        let resources = u32_at(&options, lists + 2 * 8).filter(|address| *address > 0)?;
        let table = read(&mut file, header + 24 + u64::from(length), usize::from(count.min(96)) * 40)?;
        let sections = table
            .as_chunks::<40>()
            .0
            .iter()
            .filter_map(|section| {
                Some(Section {
                    address: u32_at(section, 12)?,
                    size: u32_at(section, 16)?,
                    offset: u32_at(section, 20)?,
                })
            })
            .collect();
        Some(Self { file, sections, resources })
    }

    /// Reads from an address of the running program.
    fn at(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
        let inside = |section: &&Section| address.checked_sub(section.address).is_some_and(|at| at < section.size);
        let section = self.sections.iter().find(inside)?;
        read(&mut self.file, u64::from(section.offset) + u64::from(address - section.address), length)
    }

    /// The numbers and places in a list. Windows puts those with a name in place of a number first.
    fn list(&mut self, place: u32) -> Option<Vec<(u32, u32)>> {
        let start = self.resources.checked_add(place & !DEEPER)?;
        let head = self.at(start, 16)?;
        let count = usize::from(u16_at(&head, 12)?) + usize::from(u16_at(&head, 14)?);
        let entries = self.at(start.checked_add(16)?, count.min(MOST_ENTRIES) * 8)?;
        entries.as_chunks::<8>().0.iter().map(|entry| Some((u32_at(entry, 0)?, u32_at(entry, 4)?))).collect()
    }

    /// The first resource of a kind, or the one with this number, in the first language it has.
    fn resource(&mut self, kind: u32, number: Option<u32>) -> Option<Vec<u8>> {
        let mut find = |place, wanted: Option<u32>| {
            let entries = self.list(place)?;
            let entry = entries.into_iter().find(|(id, _)| wanted.is_none_or(|wanted| wanted == *id));
            entry.map(|(_, place)| place)
        };
        let numbers = find(0, Some(kind))?;
        let languages = find(numbers, number)?;
        let data = find(languages, None).filter(|place| place & DEEPER == 0)?;
        let about = self.at(self.resources.checked_add(data)?, 8)?;
        self.at(u32_at(&about, 0)?, u32_at(&about, 4)? as usize)
    }

    /// The largest picture of the icon that Windows shows, as a complete file.
    pub fn icon(&mut self) -> Option<Vec<u8>> {
        let group = self.resource(ICON_GROUP, None)?;
        let count = usize::from(u16_at(&group, 4)?);
        let pictures = group.get(6..)?.as_chunks::<14>().0.iter().take(count);
        // A width of 0 stands for 256.
        let best = pictures.max_by_key(|about| (about[0].wrapping_sub(1), u16_at(&about[..], 6)))?;
        let picture = self.resource(ICON, Some(u16_at(best, 12)?.into()))?;
        if picture.starts_with(b"\x89PNG") {
            return Some(picture);
        }
        let mut file = vec![0, 0, 1, 0, 1, 0];
        file.extend(&best[..8]);
        file.extend((picture.len() as u32).to_le_bytes());
        file.extend(22u32.to_le_bytes());
        file.extend(picture);
        Some(file)
    }

    /// One of the texts about the program, such as its `ProductName`.
    pub fn text(&mut self, name: &str) -> Option<String> {
        let bytes = self.resource(VERSION, None)?;
        let words: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let at = words.windows(name.len()).position(|part| part == name)?;
        // The length of the text comes before its name, and padding with zeros after it.
        let length = usize::from(*words.get(at.checked_sub(2)?)?);
        let text = words.get(at + name.len()..)?.iter().skip_while(|letter| **letter == 0);
        let text: Vec<u16> = text.take(length).copied().take_while(|letter| *letter != 0).collect();
        let text = String::from_utf16(&text).ok()?;
        Some(text.trim().to_owned()).filter(|text| !text.is_empty())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn put(bytes: &mut Vec<u8>, at: usize, words: &[u32]) {
        bytes.resize(bytes.len().max(at + words.len() * 4), 0);
        for (index, word) in words.iter().enumerate() {
            bytes[at + index * 4..][..4].copy_from_slice(&word.to_le_bytes());
        }
    }

    /// A program that holds only these resources.
    pub fn program(resources: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
        const ADDRESS: u32 = 0x1000;
        let mut data = vec![];
        put(&mut data, 0, &[0, 0, 0, (resources.len() as u32) << 16]);
        let mut end = 16 + resources.len() * 8;
        for (index, (kind, number, content)) in resources.iter().enumerate() {
            let (numbers, languages, about) = (end as u32, end as u32 + 24, end as u32 + 48);
            put(&mut data, 16 + index * 8, &[*kind, numbers | DEEPER]);
            put(&mut data, end, &[0, 0, 0, 1 << 16, *number, languages | DEEPER]);
            put(&mut data, end + 24, &[0, 0, 0, 1 << 16, 1033, about]);
            put(&mut data, end + 48, &[ADDRESS + about + 16, content.len() as u32, 0, 0]);
            data.extend(content);
            data.resize(data.len().next_multiple_of(8), 0);
            end = data.len();
        }
        let mut file = b"MZ".to_vec();
        put(&mut file, 60, &[64, u32::from_le_bytes(*b"PE\0\0"), 0x0001_8664, 0, 0, 0, 240]);
        file.resize(64 + 24 + 240, 0);
        file[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        put(&mut file, 88 + 112 + 16, &[ADDRESS, data.len() as u32]);
        put(&mut file, 88 + 240, &[0, 0, data.len() as u32, ADDRESS, data.len() as u32, 512, 0, 0, 0, 0]);
        file.resize(512, 0);
        file.extend(data);
        file
    }

    pub fn texts(texts: &[(&str, &str)]) -> Vec<u8> {
        let mut words: Vec<u16> = vec![0; 20];
        for (name, text) in texts {
            words.extend([0, text.encode_utf16().count() as u16 + 1, 1]);
            words.extend(name.encode_utf16().chain([0]));
            words.resize(words.len().next_multiple_of(2), 0);
            words.extend(text.encode_utf16().chain([0]));
            words.resize(words.len().next_multiple_of(2), 0);
        }
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    #[test]
    fn finds_the_name_and_the_largest_icon() {
        let dir = TempDir::new("exe");
        let mut group = vec![0, 0, 1, 0, 3, 0];
        for (width, number) in [(16, 1), (0, 2), (48, 3)] {
            group.extend([width, width, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0, number, 0]);
        }
        let path = dir.file(
            "cake.exe",
            program(&[
                (ICON, 2, b"\x89PNG large".to_vec()),
                (ICON_GROUP, 1, group),
                (VERSION, 1, texts(&[("CompanyName", ""), ("ProductName", "Hollow Cake")])),
            ]),
        );
        let mut exe = Exe::open(&path).unwrap();
        assert_eq!(exe.icon().unwrap(), b"\x89PNG large");
        assert_eq!(exe.text("ProductName").as_deref(), Some("Hollow Cake"));
        assert_eq!((exe.text("CompanyName"), exe.text("FileDescription")), (None, None));
    }

    #[test]
    fn broken_programs_are_skipped() {
        let dir = TempDir::new("exe-broken");
        let whole = program(&[(ICON_GROUP, 1, vec![0; 20]), (VERSION, 1, texts(&[("ProductName", "Cake")]))]);
        let look = |bytes: &[u8]| {
            if let Some(mut exe) = Exe::open(&dir.file("x.exe", bytes)) {
                let _ = (exe.icon(), exe.text("ProductName"));
            }
        };
        (0..whole.len()).step_by(7).for_each(|end| look(&whole[..end]));
        for at in 0..whole.len() {
            let mut bent = whole.clone();
            bent[at] = 0xff;
            look(&bent);
        }
    }
}
