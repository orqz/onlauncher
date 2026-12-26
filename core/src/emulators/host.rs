//! What this computer looks like: its system, its folders and its programs.
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    Mac,
}

/// Kept as data, so tests can describe any computer without touching this one.
pub struct Host {
    pub os: Os,
    pub home: PathBuf,
    pub config: PathBuf,
    /// The folders in `PATH`.
    pub path: Vec<PathBuf>,
    /// Folders that hold installed programs.
    pub programs: Vec<PathBuf>,
    /// Folders with one subfolder per installed Flatpak.
    pub flatpaks: Vec<PathBuf>,
    /// Folders where Linux packages put RetroArch cores.
    pub cores: Vec<PathBuf>,
}

impl Host {
    pub fn current() -> Self {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let os = if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        };
        let home = var(if os == Os::Windows { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
        let programs = match os {
            Os::Windows => ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                .into_iter()
                .filter_map(var)
                .flat_map(|dir| [dir.join("Programs"), dir])
                .chain([PathBuf::from("C:\\")])
                .collect(),
            Os::Mac => vec!["/Applications".into(), home.join("Applications")],
            Os::Linux => vec![home.join("Applications"), home.join("AppImages")],
        };
        let flatpaks = match os {
            Os::Linux => vec!["/var/lib/flatpak/app".into(), home.join(".local/share/flatpak/app")],
            _ => Vec::new(),
        };
        let cores = match os {
            Os::Linux => [
                "/usr/lib/libretro",
                "/usr/lib64/libretro",
                "/usr/lib/x86_64-linux-gnu/libretro",
                "/usr/local/lib/libretro",
            ]
            .map(PathBuf::from)
            .to_vec(),
            _ => Vec::new(),
        };
        Host {
            os,
            config: var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            path: std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default(),
            home,
            programs,
            flatpaks,
            cores,
        }
    }

    /// Finds a command the way a terminal would.
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        let file = if self.os == Os::Windows { format!("{name}.exe") } else { name.to_owned() };
        self.path.iter().map(|dir| dir.join(&file)).find(|p| p.is_file() && may_run(p))
    }

    /// The program that runs Windows games here: Proton through umu, or Wine.
    pub fn windows_runner(&self) -> Option<PathBuf> {
        self.which("umu-run").or_else(|| self.which("wine"))
    }

    pub fn has_flatpak(&self, id: &str) -> bool {
        self.flatpaks.iter().any(|dir| dir.join(id).is_dir()) && self.which("flatpak").is_some()
    }

    /// Whether this file or bundle is a program, judged by more than its name where possible.
    pub fn is_program(&self, path: &Path) -> bool {
        match extension(path).as_str() {
            "exe" => path.is_file(),
            "app" => self.os == Os::Mac && path.is_dir(),
            "appimage" => self.os == Os::Linux && path.is_file(),
            "so" | "dylib" | "dll" => false,
            _ => {
                self.os != Os::Windows
                    && path.is_file()
                    && may_run(path)
                    && (is_binary(path) || starts_with(path, b"#!"))
            }
        }
    }
}

/// The file type in lowercase, or an empty string.
pub fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Whether the file is allowed to run. Always true on Windows, which has no such setting.
pub fn may_run(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.exists()
}

/// Compiled programs for Linux or macOS. Drives shared with Windows mark every file as
/// runnable, so the permission alone says nothing.
pub fn is_binary(path: &Path) -> bool {
    const MACH_O: [&[u8]; 3] = [b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe", b"\xca\xfe\xba\xbe"];
    starts_with(path, b"\x7fELF") || MACH_O.iter().any(|magic| starts_with(path, magic))
}

fn starts_with(path: &Path, magic: &[u8]) -> bool {
    let mut start = Vec::new();
    std::fs::File::open(path).is_ok_and(|f| f.take(magic.len() as u64).read_to_end(&mut start).is_ok())
        && start == magic
}

/// The program inside a macOS `.app`, because arguments cannot be passed to the bundle itself.
pub fn bundle_program(bundle: &Path) -> Option<PathBuf> {
    let dir = bundle.join("Contents/MacOS");
    let named = dir.join(bundle.file_stem().unwrap_or(OsStr::new("")));
    if named.is_file() {
        return Some(named);
    }
    let mut files: Vec<_> =
        dir.read_dir().ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file() && may_run(p)).collect();
    files.sort();
    files.into_iter().next()
}

/// An empty Linux computer inside a temporary folder.
#[cfg(test)]
pub fn test_host(root: &Path) -> Host {
    Host {
        os: Os::Linux,
        home: root.join("home"),
        config: root.join("home/.config"),
        path: vec![root.join("bin")],
        programs: vec![root.join("home/Applications")],
        flatpaks: vec![root.join("flatpak")],
        cores: Vec::new(),
    }
}

/// A new empty folder, removed when dropped.
#[cfg(test)]
pub struct TempDir(pub PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("onlauncher-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn file(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    /// A pretend program. It is never started.
    pub fn program(&self, name: &str) -> PathBuf {
        let path = self.file(name, b"\x7fELF");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
