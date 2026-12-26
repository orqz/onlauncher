//! The battery of a laptop or handheld.
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    pub percent: u8,
    pub charging: bool,
}

impl Charge {
    /// Low enough to say so. One that is charging takes care of itself.
    pub fn is_low(self) -> bool {
        self.percent < 15 && !self.charging
    }
}

/// Reads the folder where Linux lists power supplies. Mice, headsets and controllers have batteries there too.
pub fn read(supplies: &Path) -> Option<Charge> {
    let supplies = fs::read_dir(supplies).ok()?.flatten().map(|entry| entry.path());
    let batteries: Vec<_> = supplies
        .filter_map(|supply| {
            let word = |name: &str| fs::read_to_string(supply.join(name)).ok().map(|text| text.trim().to_owned());
            let is_pc = word("type")? == "Battery"
                && word("scope").is_none_or(|scope| scope != "Device")
                && word("present").is_none_or(|present| present != "0");
            let percent = word("capacity")?.parse::<u8>().ok()?.min(100);
            let status = word("status").unwrap_or_default();
            is_pc.then(|| Charge { percent, charging: status != "Discharging" })
        })
        .collect();
    // Some laptops have two, of about the same size.
    let count = u32::try_from(batteries.len()).ok().filter(|count| *count > 0)?;
    let sum: u32 = batteries.iter().map(|battery| u32::from(battery.percent)).sum();
    Some(Charge { percent: (sum / count) as u8, charging: batteries.iter().all(|battery| battery.charging) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::TempDir;

    fn supply(dir: &TempDir, name: &str, words: &[(&str, &str)]) {
        for (file, word) in words {
            dir.file(&format!("{name}/{file}"), format!("{word}\n").as_bytes());
        }
    }

    #[test]
    fn only_the_battery_of_the_pc_counts() {
        let dir = TempDir::new("battery");
        supply(&dir, "AC", &[("type", "Mains"), ("online", "1")]);
        supply(
            &dir,
            "mouse",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "3"), ("status", "Discharging")],
        );
        assert_eq!(read(&dir.0), None);
        supply(&dir, "BAT0", &[("type", "Battery"), ("capacity", "12"), ("status", "Discharging")]);
        let charge = read(&dir.0).unwrap();
        assert_eq!(charge, Charge { percent: 12, charging: false });
        assert!(charge.is_low());
        supply(&dir, "BAT1", &[("type", "Battery"), ("capacity", "88"), ("status", "Charging")]);
        assert_eq!(read(&dir.0), Some(Charge { percent: 50, charging: false }));
    }

    #[test]
    fn nonsense_is_no_battery() {
        let dir = TempDir::new("battery-broken");
        supply(&dir, "BAT0", &[("type", "Battery"), ("capacity", "lots")]);
        assert_eq!(read(&dir.0), None);
        assert_eq!(read(&dir.0.join("nowhere")), None);
    }
}
