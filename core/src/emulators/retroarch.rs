//! Finds RetroArch's cores and its BIOS folder.
use super::consoles::Console;
use super::host::{Host, Os};
use super::programs::Program;
use std::path::{Path, PathBuf};

const FLATPAK_DATA: &str = ".var/app/org.libretro.RetroArch/config/retroarch";

/// File types that belong to a console, but that this core for it does not list as supported.
const CANNOT_OPEN: &[(&str, &[&str])] = &[
    ("dosbox_core", &["zip", "dosz", "ima"]),
    ("kronos", &["bin"]),
    ("mame2003_plus", &["7z"]),
    ("mednafen_pce_fast", &["sgx"]),
    ("mednafen_psx", &["iso", "img"]),
    ("mednafen_psx_hw", &["iso", "img"]),
    ("mednafen_saturn", &["iso", "bin"]),
    ("swanstation", &["ccd"]),
    ("yabasanshiro", &["m3u"]),
];

fn opens(core: &str, extension: &str) -> bool {
    !CANNOT_OPEN.iter().any(|(name, types)| *name == core && types.contains(&extension))
}

/// The best installed core that opens this type of file.
pub fn find_core(console: &Console, extension: &str, program: &Program, host: &Host) -> Option<PathBuf> {
    let dirs = folders(program, host, "libretro_directory", "cores");
    let mut cores = console.cores.iter().filter(|core| opens(core, extension));
    cores.find_map(|core| {
        dirs.iter()
            .flat_map(|dir| ["so", "dll", "dylib"].map(|ext| dir.join(format!("{core}_libretro.{ext}"))))
            .find(|p| p.is_file())
    })
}

pub fn system_folders(program: &Program, host: &Host) -> Vec<PathBuf> {
    folders(program, host, "system_directory", "system")
}

/// The folder set in retroarch.cfg, then the usual ones.
fn folders(program: &Program, host: &Host, setting: &str, name: &str) -> Vec<PathBuf> {
    let beside = match program {
        Program::File(path) => path.parent().map(Path::to_owned),
        Program::Flatpak(_) => None,
    };
    // A Flatpak cannot see the cores of a normal install, and the other way round they may not load.
    let homes: Vec<PathBuf> = match (program, host.os) {
        (Program::Flatpak(_), _) => vec![host.home.join(FLATPAK_DATA)],
        (_, Os::Linux) => [Some(host.config.join("retroarch")), beside.clone()].into_iter().flatten().collect(),
        (_, Os::Windows) => beside.iter().cloned().chain([host.home.join("AppData/Roaming/RetroArch")]).collect(),
        (_, Os::Mac) => {
            vec![host.home.join("Library/Application Support/RetroArch"), host.home.join("Documents/RetroArch")]
        }
    };
    let mut found: Vec<PathBuf> = homes
        .iter()
        .flat_map(|dir| [dir.join("retroarch.cfg"), dir.join("config/retroarch.cfg")])
        .filter_map(|cfg| std::fs::read_to_string(cfg).ok())
        .filter_map(|text| configured(&text, setting, &host.home, beside.as_deref()))
        .collect();
    found.extend(homes.iter().map(|dir| dir.join(name)));
    if name == "cores" && matches!(program, Program::File(_)) {
        found.extend(host.cores.iter().cloned());
    }
    found
}

/// Reads `key = "value"`, where `~` is the home folder and a leading `:` RetroArch's own.
fn configured(text: &str, key: &str, home: &Path, beside: Option<&Path>) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then(|| value.trim().trim_matches('"'))
    })?;
    let inside = |rest: &str| rest.trim_start_matches(['/', '\\']).to_owned();
    match value {
        "" | "default" => None,
        _ if value.starts_with('~') => Some(home.join(inside(&value[1..]))),
        _ if value.starts_with(':') => Some(beside?.join(inside(&value[1..]))),
        _ => Some(value.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exceptions_name_real_cores() {
        for (core, _) in CANNOT_OPEN {
            let known = |c: &Console| c.cores.contains(core);
            assert!(super::super::consoles::CONSOLES.iter().any(known), "{core}");
        }
    }

    #[test]
    fn reads_the_config_file() {
        let text = "menu_driver = \"ozone\"\nlibretro_directory = \"~/cores\"\nsystem_directory = \":\\system\"\n";
        let read = |key| configured(text, key, Path::new("/home/me"), Some(Path::new("/opt/ra")));
        assert_eq!(read("libretro_directory"), Some("/home/me/cores".into()));
        assert_eq!(read("system_directory"), Some("/opt/ra/system".into()));
        assert_eq!(read("video_driver"), None);
        assert_eq!(configured("system_directory = \"default\"", "system_directory", Path::new("/"), None), None);
    }
}
