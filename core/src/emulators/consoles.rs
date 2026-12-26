//! Every console onlauncher knows and how to tell which one a file belongs to.

pub struct Console {
    /// Stored in saved settings, so it must never change.
    pub id: &'static str,
    pub name: &'static str,
    /// File types only this console uses.
    pub own: &'static [&'static str],
    /// File types other consoles use too, so the folder or the contents have to decide.
    pub shared: &'static [&'static str],
    /// Folder names, lowercase letters and digits only.
    pub folders: &'static [&'static str],
    pub bios: Option<Bios>,
    /// Emulator ids, best first.
    pub emulators: &'static [&'static str],
    /// RetroArch cores, best first.
    pub cores: &'static [&'static str],
}

/// Files from the console itself that its emulators cannot do without.
pub struct Bios {
    pub name: &'static str,
    /// Starts of the file names RetroArch looks for, lowercase.
    pub files: &'static [&'static str],
}

const fn bios(name: &'static str, files: &'static [&'static str]) -> Option<Bios> {
    Some(Bios { name, files })
}

const ARCHIVES: &[&str] = &["zip", "7z"];

pub static CONSOLES: &[Console] = &[
    Console {
        id: "nes",
        name: "Nintendo Entertainment System",
        own: &["nes", "unf", "unif"],
        shared: ARCHIVES,
        folders: &["nes", "famicom", "nintendoentertainmentsystem", "familycomputer"],
        bios: None,
        emulators: &["retroarch", "mesen", "ares"],
        cores: &["mesen", "nestopia", "fceumm"],
    },
    Console {
        id: "fds",
        name: "Famicom Disk System",
        own: &["fds"],
        shared: ARCHIVES,
        folders: &["fds", "famicomdisksystem", "familycomputerdisksystem"],
        bios: bios("Famicom Disk System BIOS", &["disksys.rom"]),
        emulators: &["retroarch", "mesen"],
        cores: &["mesen", "nestopia", "fceumm"],
    },
    Console {
        id: "snes",
        name: "Super Nintendo",
        own: &["sfc", "smc", "swc", "fig"],
        shared: ARCHIVES,
        folders: &["snes", "superfamicom", "sfc", "supernintendo", "supernes", "supernintendoentertainmentsystem"],
        bios: None,
        emulators: &["retroarch", "mesen", "ares"],
        cores: &["snes9x", "bsnes", "mesen-s"],
    },
    Console {
        id: "n64",
        name: "Nintendo 64",
        own: &["n64", "z64", "v64"],
        shared: ARCHIVES,
        folders: &["n64", "nintendo64"],
        bios: None,
        emulators: &["rmg", "ares", "retroarch"],
        cores: &["mupen64plus_next", "parallel_n64"],
    },
    Console {
        id: "gamecube",
        name: "GameCube",
        own: &["gcm"],
        shared: &["iso", "rvz", "gcz", "wia", "ciso", "m3u"],
        folders: &["gc", "ngc", "gamecube"],
        bios: None,
        emulators: &["dolphin", "retroarch"],
        cores: &["dolphin"],
    },
    Console {
        id: "wii",
        name: "Wii",
        own: &["wbfs"],
        shared: &["iso", "rvz", "gcz", "wia", "ciso", "wad", "m3u"],
        folders: &["wii", "wiiware"],
        bios: None,
        emulators: &["dolphin", "retroarch"],
        cores: &["dolphin"],
    },
    Console {
        id: "wiiu",
        name: "Wii U",
        own: &["wua", "wud", "wux", "rpx"],
        shared: &[],
        folders: &["wiiu"],
        bios: None,
        emulators: &["cemu"],
        cores: &[],
    },
    // No emulator is named here on purpose: people hook up the one they use.
    Console {
        id: "switch",
        name: "Switch",
        own: &["nsp", "xci", "nsz", "xcz"],
        shared: &[],
        folders: &["switch", "nintendoswitch", "nsw"],
        bios: bios("Switch keys and firmware", &[]),
        emulators: &[],
        cores: &[],
    },
    Console {
        id: "gb",
        name: "Game Boy",
        own: &["gb"],
        shared: ARCHIVES,
        folders: &["gb", "gameboy"],
        bios: None,
        emulators: &["mgba", "retroarch", "mesen", "ares"],
        cores: &["gambatte", "sameboy", "mgba"],
    },
    Console {
        id: "gbc",
        name: "Game Boy Color",
        own: &["gbc"],
        shared: ARCHIVES,
        folders: &["gbc", "gameboycolor", "gameboycolour"],
        bios: None,
        emulators: &["mgba", "retroarch", "mesen", "ares"],
        cores: &["gambatte", "sameboy", "mgba"],
    },
    Console {
        id: "gba",
        name: "Game Boy Advance",
        own: &["gba", "agb"],
        shared: ARCHIVES,
        folders: &["gba", "gameboyadvance"],
        bios: None,
        emulators: &["mgba", "retroarch", "mesen", "ares"],
        cores: &["mgba", "vbam", "gpsp"],
    },
    Console {
        id: "nds",
        name: "Nintendo DS",
        own: &["nds"],
        shared: ARCHIVES,
        folders: &["nds", "ds", "nintendods"],
        bios: None,
        emulators: &["melonds", "retroarch"],
        cores: &["melondsds", "melonds", "desmume"],
    },
    Console {
        id: "3ds",
        name: "Nintendo 3DS",
        own: &["3ds", "cci", "cxi", "3dsx"],
        shared: &[],
        folders: &["3ds", "n3ds", "nintendo3ds"],
        bios: None,
        emulators: &["azahar", "retroarch"],
        cores: &["azahar", "citra"],
    },
    Console {
        id: "virtualboy",
        name: "Virtual Boy",
        own: &["vb"],
        shared: ARCHIVES,
        folders: &["vb", "virtualboy"],
        bios: None,
        emulators: &["retroarch"],
        cores: &["mednafen_vb"],
    },
    Console {
        id: "psx",
        name: "PlayStation",
        own: &[],
        shared: &["cue", "chd", "bin", "img", "iso", "pbp", "ccd", "m3u"],
        folders: &["psx", "ps1", "psone", "playstation", "playstation1"],
        bios: bios("PlayStation BIOS", &["scph", "ps1_rom", "psxonpsp"]),
        emulators: &["duckstation", "retroarch"],
        cores: &["mednafen_psx_hw", "swanstation", "pcsx_rearmed", "mednafen_psx"],
    },
    Console {
        id: "ps2",
        name: "PlayStation 2",
        own: &[],
        shared: &["iso", "chd", "cso", "zso", "bin", "cue", "img", "gz"],
        folders: &["ps2", "playstation2"],
        bios: bios("PlayStation 2 BIOS", &[]),
        emulators: &["pcsx2"],
        cores: &[],
    },
    Console {
        id: "ps3",
        name: "PlayStation 3",
        own: &[],
        shared: &["iso"],
        folders: &["ps3", "playstation3"],
        bios: bios("PlayStation 3 system software", &[]),
        emulators: &["rpcs3"],
        cores: &[],
    },
    Console {
        id: "psp",
        name: "PlayStation Portable",
        own: &[],
        shared: &["iso", "cso", "pbp", "chd"],
        folders: &["psp", "playstationportable"],
        bios: None,
        emulators: &["ppsspp", "retroarch"],
        cores: &["ppsspp"],
    },
    Console {
        id: "xbox",
        name: "Xbox",
        own: &[],
        shared: &["iso"],
        folders: &["xbox", "xboxoriginal", "originalxbox", "xboxclassic"],
        bios: bios("Xbox BIOS, boot ROM and hard disk image", &[]),
        emulators: &["xemu"],
        cores: &[],
    },
    Console {
        id: "xbox360",
        name: "Xbox 360",
        own: &["xex"],
        shared: &["iso"],
        folders: &["xbox360", "x360"],
        bios: None,
        emulators: &["xenia"],
        cores: &[],
    },
    Console {
        id: "mastersystem",
        name: "Master System",
        own: &["sms"],
        shared: ARCHIVES,
        folders: &["sms", "mastersystem", "segamastersystem", "mastersystemmarkiii"],
        bios: None,
        emulators: &["retroarch", "mesen", "ares"],
        cores: &["genesis_plus_gx", "gearsystem", "picodrive"],
    },
    Console {
        id: "megadrive",
        name: "Mega Drive",
        own: &["gen", "smd"],
        // .md is far more often a text file than a game.
        shared: &["md", "bin", "zip", "7z"],
        folders: &["megadrive", "genesis", "md", "megadrivegenesis", "genesismegadrive"],
        bios: None,
        emulators: &["retroarch", "ares"],
        cores: &["genesis_plus_gx", "picodrive", "blastem"],
    },
    Console {
        id: "segacd",
        name: "Mega CD",
        own: &[],
        shared: &["cue", "chd", "iso", "bin", "m3u"],
        folders: &["segacd", "megacd", "scd", "megacdsegacd", "cdmegacd"],
        bios: bios("Mega CD BIOS", &["bios_cd_"]),
        emulators: &["retroarch", "ares"],
        cores: &["genesis_plus_gx", "picodrive"],
    },
    Console {
        id: "32x",
        name: "Mega Drive 32X",
        own: &["32x"],
        shared: &["bin", "zip", "7z"],
        folders: &["32x", "sega32x", "megadrive32x"],
        bios: None,
        emulators: &["retroarch", "ares"],
        cores: &["picodrive"],
    },
    Console {
        id: "saturn",
        name: "Saturn",
        own: &[],
        shared: &["cue", "chd", "iso", "bin", "ccd", "m3u"],
        folders: &["saturn", "segasaturn", "ss"],
        bios: bios("Saturn BIOS", &["sega_101.bin", "mpr-17933.bin", "saturn_bios.bin"]),
        emulators: &["retroarch"],
        cores: &["mednafen_saturn", "kronos", "yabasanshiro"],
    },
    Console {
        id: "dreamcast",
        name: "Dreamcast",
        own: &["gdi", "cdi"],
        shared: &["chd", "cue", "m3u"],
        folders: &["dreamcast", "dc", "segadreamcast"],
        bios: None,
        emulators: &["flycast", "retroarch"],
        cores: &["flycast"],
    },
    Console {
        id: "gamegear",
        name: "Game Gear",
        own: &["gg"],
        shared: ARCHIVES,
        folders: &["gg", "gamegear", "segagamegear"],
        bios: None,
        emulators: &["retroarch", "mesen", "ares"],
        cores: &["genesis_plus_gx", "gearsystem"],
    },
    Console {
        id: "pcengine",
        name: "PC Engine",
        own: &["pce", "sgx"],
        shared: ARCHIVES,
        folders: &["pce", "pcengine", "turbografx16", "turbografx", "tg16", "pcengineturbografx16"],
        bios: None,
        emulators: &["retroarch", "mesen", "ares"],
        cores: &["mednafen_pce", "mednafen_pce_fast"],
    },
    Console {
        id: "pcenginecd",
        name: "PC Engine CD",
        own: &[],
        shared: &["cue", "chd", "ccd", "m3u"],
        folders: &["pcenginecd", "pcecd", "turbografxcd", "tgcd", "turbografx16cd", "pcenginecdturbografxcd"],
        bios: bios("PC Engine CD system card", &["syscard"]),
        emulators: &["retroarch", "ares"],
        cores: &["mednafen_pce", "mednafen_pce_fast"],
    },
    Console {
        id: "neogeopocket",
        name: "Neo Geo Pocket",
        own: &["ngp", "ngc"],
        shared: ARCHIVES,
        folders: &["ngp", "ngpc", "neogeopocket", "neogeopocketcolor"],
        bios: None,
        emulators: &["retroarch"],
        cores: &["mednafen_ngp"],
    },
    Console {
        id: "wonderswan",
        name: "WonderSwan",
        own: &["ws", "wsc"],
        shared: ARCHIVES,
        folders: &["ws", "wsc", "wonderswan", "wonderswancolor"],
        bios: None,
        emulators: &["retroarch", "mesen", "ares"],
        cores: &["mednafen_wswan"],
    },
    Console {
        id: "atari2600",
        name: "Atari 2600",
        own: &["a26"],
        shared: &["bin", "zip", "7z"],
        folders: &["atari2600", "2600"],
        bios: None,
        emulators: &["retroarch"],
        cores: &["stella", "stella2014"],
    },
    Console {
        id: "atari7800",
        name: "Atari 7800",
        own: &["a78"],
        shared: &["bin", "zip", "7z"],
        folders: &["atari7800", "7800"],
        bios: None,
        emulators: &["retroarch"],
        cores: &["prosystem"],
    },
    Console {
        id: "lynx",
        name: "Atari Lynx",
        own: &["lnx"],
        shared: ARCHIVES,
        folders: &["lynx", "atarilynx"],
        bios: bios("Atari Lynx boot ROM", &["lynxboot.img"]),
        emulators: &["retroarch"],
        cores: &["handy", "mednafen_lynx"],
    },
    Console {
        id: "jaguar",
        name: "Atari Jaguar",
        own: &["j64", "jag"],
        shared: ARCHIVES,
        folders: &["jaguar", "atarijaguar"],
        bios: None,
        emulators: &["retroarch"],
        cores: &["virtualjaguar"],
    },
    Console {
        id: "colecovision",
        name: "ColecoVision",
        own: &["col"],
        shared: ARCHIVES,
        folders: &["coleco", "colecovision"],
        bios: bios("ColecoVision BIOS", &["colecovision.rom"]),
        emulators: &["retroarch"],
        cores: &["gearcoleco"],
    },
    Console {
        id: "neogeo",
        name: "Neo Geo",
        own: &[],
        shared: ARCHIVES,
        folders: &["neogeo", "neogeoaes", "neogeomvs"],
        bios: bios("Neo Geo BIOS", &["neogeo.zip"]),
        emulators: &["mame", "retroarch"],
        cores: &["fbneo"],
    },
    Console {
        id: "arcade",
        name: "Arcade",
        own: &[],
        shared: ARCHIVES,
        folders: &["arcade", "mame", "fbneo", "finalburnneo", "cps1", "cps2", "cps3"],
        bios: None,
        emulators: &["mame", "retroarch"],
        cores: &["fbneo", "mame", "mame2003_plus"],
    },
    Console {
        id: "dos",
        name: "DOS",
        own: &["dosz"],
        shared: &["exe", "com", "bat", "zip", "iso", "cue", "img", "ima"],
        folders: &["dos", "msdos", "dosbox"],
        bios: None,
        emulators: &["dosbox", "retroarch"],
        cores: &["dosbox_pure", "dosbox_core"],
    },
];

const MAKERS: &[&str] = &["sony", "nintendo", "sega", "microsoft", "atari", "nec", "snk", "bandai", "coleco"];

impl Console {
    pub fn accepts(&self, extension: &str) -> bool {
        self.own.contains(&extension) || self.shared.contains(&extension)
    }
}

pub fn by_id(id: &str) -> Option<&'static Console> {
    CONSOLES.iter().find(|c| c.id == id)
}

/// The console whose games are the only ones to use this lowercase file type.
pub fn by_extension(extension: &str) -> Option<&'static Console> {
    CONSOLES.iter().find(|c| c.own.contains(&extension))
}

/// Understands names like "PS2", "Sony - PlayStation 2 (Europe)" and "GameCube ISOs".
pub fn by_folder(name: &str) -> Option<&'static Console> {
    let name = name.split(['(', '[']).next().unwrap_or_default();
    let plain: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let short = ["roms", "games", "isos"].iter().find_map(|end| plain.strip_suffix(end)).unwrap_or(&plain);
    let find = |wanted: &str| CONSOLES.iter().find(|c| c.folders.contains(&wanted));
    find(short).or_else(|| MAKERS.iter().find_map(|maker| find(short.strip_prefix(maker)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn table_has_no_clashes() {
        let (mut ids, mut types, mut folders) = (HashSet::new(), HashSet::new(), HashSet::new());
        for console in CONSOLES {
            assert!(ids.insert(console.id), "{}", console.id);
            for own in console.own {
                assert!(types.insert(own), "{own} belongs to two consoles");
            }
            for folder in console.folders {
                assert!(folders.insert(folder), "{folder} names two consoles");
                assert!(folder.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{folder}");
            }
            assert_eq!(console.emulators.contains(&"retroarch"), !console.cores.is_empty(), "{}", console.id);
        }
        for shared in CONSOLES.iter().flat_map(|c| c.shared) {
            assert!(!types.contains(shared), "{shared} is both unique and shared");
        }
    }

    #[test]
    fn reads_folder_names() {
        let id = |name| by_folder(name).map(|c| c.id);
        assert_eq!(id("PS2"), Some("ps2"));
        assert_eq!(id("Sony - PlayStation 2 (Europe)"), Some("ps2"));
        assert_eq!(id("GameCube ISOs"), Some("gamecube"));
        assert_eq!(id("Nintendo - Nintendo Entertainment System"), Some("nes"));
        assert_eq!(id("Sega - Mega Drive - Genesis"), Some("megadrive"));
        assert_eq!(id("roms"), None);
        assert_eq!(id("Downloads"), None);
    }
}
