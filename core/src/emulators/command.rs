//! A program and its arguments, put together but not started.
use super::host::{Host, Os, bundle_program, extension, name_of};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub dir: Option<PathBuf>,
}

impl Invocation {
    /// Starts a program in its own folder, through Proton or Wine when it is made for Windows.
    pub fn program(path: &Path, args: Vec<OsString>, host: &Host) -> Result<Self, String> {
        let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_owned);
        if needs_wine(path, host) {
            let runner = host.windows_runner().ok_or_else(|| {
                format!("{} is a Windows program and needs Wine or Proton (umu-launcher).", name_of(path))
            })?;
            let args = std::iter::once(path.into()).chain(args).collect();
            return Ok(Invocation { program: runner, args, dir });
        }
        if extension(path) == "app" {
            let program = bundle_program(path).ok_or_else(|| format!("{} has no program inside it.", name_of(path)))?;
            return Ok(Invocation { program, args, dir });
        }
        Ok(Invocation { program: path.to_owned(), args, dir })
    }
}

pub fn needs_wine(path: &Path, host: &Host) -> bool {
    host.os != Os::Windows && extension(path) == "exe"
}

/// How a Windows program running under Wine sees a file on this computer.
pub fn wine_path(path: &Path) -> OsString {
    format!("Z:{}", path.to_string_lossy().replace('/', "\\")).into()
}
