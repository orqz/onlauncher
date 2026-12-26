//! The emulators onlauncher can start, where they live and how they are started.
//!
//! Arguments were checked against each project's documentation or source in December 2026.
use super::host::{Host, Os, bundle_program, extension, may_run};
use std::path::{Path, PathBuf};

pub struct Emulator {
    /// Stored in saved settings, so it must never change.
    pub id: &'static str,
    pub name: &'static str,
    /// Command names, which are also how a downloaded file is recognised.
    pub commands: &'static [&'static str],
    /// Locations inside the Windows program folders.
    pub windows: &'static [&'static str],
    /// Bundle name on macOS, empty when there is no version for it.
    pub mac: &'static str,
    /// Empty when there is none.
    pub flatpak: &'static str,
    /// Placeholders: `{rom}`, `{core}`, `{folder}` and `{stem}` of the ROM.
    pub args: &'static [&'static str],
    /// Where it keeps BIOS files, from the home folder.
    pub bios: &'static [&'static str],
}

pub static EMULATORS: &[Emulator] = &[
    Emulator {
        id: "retroarch",
        name: "RetroArch",
        commands: &["retroarch"],
        windows: &[
            "RetroArch-Win64/retroarch.exe",
            "RetroArch/retroarch.exe",
            "Steam/steamapps/common/RetroArch/retroarch.exe",
        ],
        mac: "RetroArch",
        flatpak: "org.libretro.RetroArch",
        args: &["-f", "-L", "{core}", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "dolphin",
        name: "Dolphin",
        commands: &["dolphin-emu"],
        windows: &["Dolphin/Dolphin.exe", "Dolphin-x64/Dolphin.exe"],
        mac: "Dolphin",
        flatpak: "org.DolphinEmu.dolphin-emu",
        args: &["-b", "-C", "Dolphin.Display.Fullscreen=True", "-e", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "pcsx2",
        name: "PCSX2",
        commands: &["pcsx2-qt", "pcsx2"],
        windows: &["PCSX2/pcsx2-qt.exe"],
        mac: "PCSX2",
        flatpak: "net.pcsx2.PCSX2",
        args: &["-batch", "-fullscreen", "--", "{rom}"],
        bios: &[
            ".config/PCSX2/bios",
            ".var/app/net.pcsx2.PCSX2/config/PCSX2/bios",
            "Documents/PCSX2/bios",
            "Library/Application Support/PCSX2/bios",
        ],
    },
    Emulator {
        id: "duckstation",
        name: "DuckStation",
        commands: &["duckstation-qt", "duckstation"],
        windows: &["DuckStation/duckstation-qt-x64-ReleaseLTCG.exe"],
        mac: "DuckStation",
        flatpak: "org.duckstation.DuckStation",
        args: &["-batch", "-fullscreen", "--", "{rom}"],
        bios: &[
            ".local/share/duckstation/bios",
            ".var/app/org.duckstation.DuckStation/data/duckstation/bios",
            ".var/app/org.duckstation.DuckStation/config/duckstation/bios",
            "Documents/DuckStation/bios",
            "AppData/Local/DuckStation/bios",
            "Library/Application Support/DuckStation/bios",
        ],
    },
    Emulator {
        id: "rpcs3",
        name: "RPCS3",
        commands: &["rpcs3"],
        windows: &["RPCS3/rpcs3.exe"],
        mac: "RPCS3",
        flatpak: "net.rpcs3.RPCS3",
        // --fullscreen is refused without --no-gui.
        args: &["--no-gui", "--fullscreen", "{rom}"],
        bios: &[
            ".config/rpcs3/dev_flash/sys/external",
            ".var/app/net.rpcs3.RPCS3/config/rpcs3/dev_flash/sys/external",
            "Library/Application Support/rpcs3/dev_flash/sys/external",
        ],
    },
    Emulator {
        id: "ppsspp",
        name: "PPSSPP",
        commands: &["ppsspp", "ppssppsdl", "ppssppqt", "ppssppwindows64", "ppssppwindows", "PPSSPPSDL", "PPSSPPQt"],
        windows: &["PPSSPP/PPSSPPWindows64.exe"],
        mac: "PPSSPPSDL",
        flatpak: "org.ppsspp.PPSSPP",
        args: &["--fullscreen", "--pause-menu-exit", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "cemu",
        name: "Cemu",
        commands: &["cemu", "Cemu"],
        windows: &["Cemu/Cemu.exe"],
        mac: "Cemu",
        flatpak: "info.cemu.Cemu",
        args: &["-f", "-g", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "azahar",
        name: "Azahar",
        commands: &["azahar"],
        windows: &["Azahar/azahar.exe"],
        mac: "Azahar",
        flatpak: "org.azahar_emu.Azahar",
        args: &["-f", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "melonds",
        name: "melonDS",
        commands: &["melonDS", "melonds"],
        windows: &["melonDS/melonDS.exe"],
        mac: "melonDS",
        flatpak: "net.kuribo64.melonDS",
        args: &["-f", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "mgba",
        name: "mGBA",
        commands: &["mgba-qt", "mgba"],
        windows: &["mGBA/mGBA.exe"],
        mac: "mGBA",
        flatpak: "io.mgba.mGBA",
        args: &["-f", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "rmg",
        name: "Rosalie's Mupen GUI",
        commands: &["RMG", "rmg"],
        windows: &["RMG/RMG.exe", "Rosalie's Mupen GUI/RMG.exe"],
        mac: "",
        flatpak: "com.github.Rosalie241.RMG",
        args: &["--fullscreen", "--nogui", "--quit-after-emulation", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "ares",
        name: "ares",
        commands: &["ares"],
        windows: &["ares/ares.exe"],
        mac: "ares",
        flatpak: "dev.ares.ares",
        args: &["--fullscreen", "--no-file-prompt", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "mesen",
        name: "Mesen",
        commands: &["Mesen", "mesen"],
        windows: &["Mesen/Mesen.exe"],
        mac: "Mesen",
        flatpak: "",
        args: &["--fullscreen", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "flycast",
        name: "Flycast",
        commands: &["flycast"],
        windows: &["Flycast/flycast.exe"],
        mac: "Flycast",
        flatpak: "org.flycast.Flycast",
        args: &["-config", "window:fullscreen=yes", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "xemu",
        name: "xemu",
        commands: &["xemu"],
        windows: &["xemu/xemu.exe"],
        mac: "xemu",
        flatpak: "app.xemu.xemu",
        args: &["-full-screen", "-dvd_path", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "xenia",
        name: "Xenia",
        commands: &["xenia_canary", "xenia-canary", "xenia"],
        windows: &["Xenia/xenia_canary.exe", "Xenia/xenia.exe"],
        mac: "",
        flatpak: "",
        args: &["--fullscreen=true", "{rom}"],
        bios: &[],
    },
    Emulator {
        id: "mame",
        name: "MAME",
        commands: &["mame", "mame64"],
        windows: &["MAME/mame.exe"],
        mac: "",
        flatpak: "org.mamedev.MAME",
        // Sets are started by name, and MAME checks the contents itself.
        args: &["-nowindow", "-rompath", "{folder}", "{stem}"],
        bios: &[],
    },
    Emulator {
        id: "dosbox",
        name: "DOSBox Staging",
        commands: &["dosbox-staging", "dosbox", "dosbox-x"],
        windows: &["DOSBox Staging/dosbox.exe"],
        mac: "DOSBox Staging",
        flatpak: "io.github.dosbox-staging",
        // The older single dash works in Staging and in the original DOSBox.
        args: &["-fullscreen", "{rom}"],
        bios: &[],
    },
];

/// File types that belong to a console, but that this emulator for it cannot open.
const CANNOT_OPEN: &[(&str, &[&str])] =
    &[("ares", &["7z", "m3u"]), ("dosbox", &["zip", "dosz"]), ("flycast", &["m3u"])];

impl Emulator {
    pub fn opens(&self, extension: &str) -> bool {
        !CANNOT_OPEN.iter().any(|(id, types)| *id == self.id && types.contains(&extension))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Program {
    File(PathBuf),
    Flatpak(&'static str),
}

pub fn by_id(id: &str) -> Option<&'static Emulator> {
    EMULATORS.iter().find(|e| e.id == id)
}

/// Recognises an emulator by its file name, including names like `Azahar-2121-x86_64.AppImage`.
pub fn identify(path: &Path) -> Option<&'static Emulator> {
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    // Plain `dolphin` is the KDE file manager.
    if stem == "dolphin" {
        return by_id("dolphin").filter(|_| matches!(extension(path).as_str(), "exe" | "app"));
    }
    let named = |name: &str| {
        let rest = stem.strip_prefix(&name.to_lowercase())?;
        (!rest.starts_with(char::is_alphanumeric)).then_some(())
    };
    EMULATORS.iter().find(|e| e.commands.iter().any(|c| named(c).is_some()) || (stem == e.mac.to_lowercase()))
}

/// The file to start for a path the user picked, looking inside macOS bundles.
pub fn runnable(path: &Path) -> Option<PathBuf> {
    if extension(path) == "app" {
        return bundle_program(path);
    }
    path.is_file().then(|| path.to_owned())
}

/// Looks in the places this emulator is normally installed.
pub fn find(emulator: &Emulator, host: &Host) -> Option<Program> {
    if let Some(path) = emulator.commands.iter().find_map(|c| host.which(c)) {
        return Some(Program::File(path));
    }
    let found = match host.os {
        Os::Windows => {
            host.programs.iter().flat_map(|dir| emulator.windows.iter().map(move |w| dir.join(w))).find(|p| p.is_file())
        }
        Os::Mac if emulator.mac.is_empty() => None,
        Os::Mac => host.programs.iter().find_map(|dir| bundle_program(&dir.join(format!("{}.app", emulator.mac)))),
        Os::Linux => host.programs.iter().find_map(|dir| {
            let files = dir.read_dir().ok()?.flatten().map(|e| e.path());
            files
                .filter(|p| {
                    extension(p) == "appimage" && may_run(p) && identify(p).is_some_and(|e| e.id == emulator.id)
                })
                .max()
        }),
    };
    found.map(Program::File).or_else(|| {
        (!emulator.flatpak.is_empty() && host.has_flatpak(emulator.flatpak))
            .then_some(Program::Flatpak(emulator.flatpak))
    })
}

#[cfg(test)]
mod tests {
    use super::super::consoles::CONSOLES;
    use super::*;

    #[test]
    fn tables_agree() {
        for console in CONSOLES {
            for id in console.emulators {
                assert!(by_id(id).is_some(), "{id} is not in the table");
            }
        }
        for emulator in EMULATORS {
            assert!(super::super::consoles::by_id(emulator.id).is_none(), "{} is also a console", emulator.id);
            assert!(emulator.args.iter().any(|a| matches!(*a, "{rom}" | "{stem}")));
        }
    }

    #[test]
    fn exceptions_name_real_emulators() {
        for (id, _) in CANNOT_OPEN {
            assert!(by_id(id).is_some(), "{id} is not in the table");
        }
    }

    #[test]
    fn recognises_downloads() {
        let id = |name: &str| identify(Path::new(name)).map(|e| e.id);
        assert_eq!(id("pcsx2-v2.2.0-linux-appimage-x64-Qt.AppImage"), Some("pcsx2"));
        assert_eq!(id("PPSSPPWindows64.exe"), Some("ppsspp"));
        assert_eq!(id("duckstation-qt-x64-ReleaseLTCG.exe"), Some("duckstation"));
        assert_eq!(id("Dolphin.exe"), Some("dolphin"));
        assert_eq!(id("dolphin"), None);
        assert_eq!(id("dolphin-emu"), Some("dolphin"));
        assert_eq!(id("DOSBox Staging.app"), Some("dosbox"));
        assert_eq!(id("cemuhook.exe"), None);
        assert_eq!(id("Celeste.exe"), None);
    }
}
