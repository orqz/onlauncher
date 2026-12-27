//! Whether there is a network. Only what Linux writes down, so nothing is sent to find out.
use std::{fs, path::Path};

/// `folder` has a folder for every network card.
pub fn read(folder: &Path) -> Option<bool> {
    let states: Vec<_> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .take(64)
        .filter(|card| card.file_name() != "lo")
        .filter_map(|card| fs::read_to_string(card.path().join("operstate")).ok())
        .collect();
    let is = |state: &str| states.iter().any(|known| known.trim() == state);
    match () {
        _ if is("up") => Some(true),
        // Tunnels and some modems never say more than this.
        _ if states.is_empty() || is("unknown") => None,
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;

    #[test]
    fn one_card_that_works_is_enough() {
        let dir = TempDir::new("network");
        assert_eq!(read(&dir.0), None);
        dir.file("lo/operstate", b"unknown\n");
        dir.file("eth0/operstate", b"down\n");
        assert_eq!(read(&dir.0), Some(false));
        dir.file("wlan0/operstate", b"up\n");
        assert_eq!(read(&dir.0), Some(true));
        assert_eq!(read(&dir.0.join("none")), None);
    }
}
