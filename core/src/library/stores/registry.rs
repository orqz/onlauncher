//! Read-only access to the Windows registry. Finds nothing on other systems.

#[derive(Clone, Copy)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

/// A non-empty text value.
pub fn text(hive: Hive, path: &str, name: &str) -> Option<String> {
    system::text(hive, path, name).filter(|value| !value.is_empty())
}

pub fn number(hive: Hive, path: &str, name: &str) -> Option<u32> {
    system::number(hive, path, name)
}

/// The names of the keys directly below `path`.
pub fn subkeys(hive: Hive, path: &str) -> Vec<String> {
    system::subkeys(hive, path).unwrap_or_default()
}

#[cfg(windows)]
mod system {
    use super::Hive;
    use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

    fn open(hive: Hive, path: &str) -> Option<Key> {
        let root = match hive {
            Hive::CurrentUser => CURRENT_USER,
            Hive::LocalMachine => LOCAL_MACHINE,
        };
        root.open(path).ok()
    }

    pub fn text(hive: Hive, path: &str, name: &str) -> Option<String> {
        open(hive, path)?.get_string(name).ok()
    }

    pub fn number(hive: Hive, path: &str, name: &str) -> Option<u32> {
        open(hive, path)?.get_u32(name).ok()
    }

    pub fn subkeys(hive: Hive, path: &str) -> Option<Vec<String>> {
        Some(open(hive, path)?.keys().ok()?.collect())
    }
}

#[cfg(not(windows))]
mod system {
    use super::Hive;

    pub fn text(_: Hive, _: &str, _: &str) -> Option<String> {
        None
    }

    pub fn number(_: Hive, _: &str, _: &str) -> Option<u32> {
        None
    }

    pub fn subkeys(_: Hive, _: &str) -> Option<Vec<String>> {
        None
    }
}
