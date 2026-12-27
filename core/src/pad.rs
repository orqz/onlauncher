//! Controllers: which kind it is, what its buttons are called, and which button does what.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Brand {
    /// Also for controllers nobody knows, as most copy its letters.
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
}

impl Brand {
    /// `vendor` is the USB number of the maker. Steam makes every controller look like one from Xbox.
    pub fn of(vendor: Option<u16>, name: &str) -> Self {
        match vendor {
            Some(0x054c) => return Brand::PlayStation,
            Some(0x057e) => return Brand::Nintendo,
            Some(0x045e | 0x28de) => return Brand::Xbox,
            _ => {}
        }
        let name = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if has(&["xbox", "x-box", "xinput"]) {
            Brand::Xbox
        } else if has(&["playstation", "dualshock", "dualsense", "ps3", "ps4", "ps5"]) {
            Brand::PlayStation
        } else if has(&["nintendo", "joy-con", "joycon", "switch"]) {
            Brand::Nintendo
        } else {
            Brand::Xbox
        }
    }
}

/// A button by its place, which is the same on every controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Place {
    Bottom,
    Right,
    Left,
    Top,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    /// View, Create or minus.
    SmallLeft,
    /// Menu, Options or plus.
    SmallRight,
}

impl Place {
    pub const ALL: [Place; 10] = [
        Place::Bottom,
        Place::Right,
        Place::Left,
        Place::Top,
        Place::LeftShoulder,
        Place::RightShoulder,
        Place::LeftTrigger,
        Place::RightTrigger,
        Place::SmallLeft,
        Place::SmallRight,
    ];
}

/// What is printed on a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Text(&'static str),
    Cross,
    Circle,
    Square,
    Triangle,
    /// Three lines.
    Menu,
    /// Two windows.
    View,
    Plus,
    Minus,
}

pub fn sign(place: Place, brand: Brand) -> Sign {
    use Place::*;
    let pick = |xbox, playstation, nintendo| match brand {
        Brand::Xbox => xbox,
        Brand::PlayStation => playstation,
        Brand::Nintendo => nintendo,
    };
    let words = |xbox, playstation, nintendo| Sign::Text(pick(xbox, playstation, nintendo));
    match place {
        Bottom => match brand {
            Brand::PlayStation => Sign::Cross,
            _ => words("A", "", "B"),
        },
        Right => match brand {
            Brand::PlayStation => Sign::Circle,
            _ => words("B", "", "A"),
        },
        Left => match brand {
            Brand::PlayStation => Sign::Square,
            _ => words("X", "", "Y"),
        },
        Top => match brand {
            Brand::PlayStation => Sign::Triangle,
            _ => words("Y", "", "X"),
        },
        LeftShoulder => words("LB", "L1", "L"),
        RightShoulder => words("RB", "R1", "R"),
        LeftTrigger => words("LT", "L2", "ZL"),
        RightTrigger => words("RT", "R2", "ZR"),
        SmallLeft => match brand {
            Brand::Xbox => Sign::View,
            Brand::PlayStation => Sign::Text("Create"),
            Brand::Nintendo => Sign::Minus,
        },
        SmallRight => match brand {
            Brand::Nintendo => Sign::Plus,
            _ => Sign::Menu,
        },
    }
}

/// Which button does the job of which. Jobs are named after the place where Xbox has them, so `Bottom` confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buttons([Place; Place::ALL.len()]);

impl Default for Buttons {
    fn default() -> Self {
        Self(Place::ALL)
    }
}

impl Buttons {
    /// `moved` holds what the user changed, from a button to its job. If two buttons had the same job another job
    /// would be out of reach, so such a list is not used at all.
    pub fn new(brand: Brand, swap: bool, moved: &BTreeMap<Place, Place>) -> Self {
        let mut jobs = Place::ALL.map(|place| moved.get(&place).copied().unwrap_or(place));
        if Place::ALL.iter().any(|job| !jobs.contains(job)) {
            jobs = Place::ALL;
        }
        // Nintendo confirms with the right button.
        if swap != (brand == Brand::Nintendo) {
            for job in &mut jobs {
                *job = match *job {
                    Place::Bottom => Place::Right,
                    Place::Right => Place::Bottom,
                    other => other,
                };
            }
        }
        Self(jobs)
    }

    pub fn job(&self, button: Place) -> Place {
        self.0[button as usize]
    }

    /// The button to show for a job.
    pub fn button(&self, job: Place) -> Place {
        Place::ALL.into_iter().find(|button| self.job(*button) == job).unwrap_or(job)
    }
}

/// Like [`assign`], for the job that the button has in the end, after confirm and back changed places.
pub fn give(moved: &mut BTreeMap<Place, Place>, brand: Brand, swap: bool, button: Place, job: Place) {
    // Doing it twice changes nothing, so this also takes it back.
    assign(moved, button, Buttons::new(brand, swap, &BTreeMap::new()).job(job));
}

/// Gives `button` a new job. The button that had it takes over the old one, so nothing gets lost.
pub fn assign(moved: &mut BTreeMap<Place, Place>, button: Place, job: Place) {
    let job_of = |moved: &BTreeMap<Place, Place>, place: Place| moved.get(&place).copied().unwrap_or(place);
    let old = job_of(moved, button);
    let other = Place::ALL.into_iter().find(|place| job_of(moved, *place) == job);
    for (place, job) in other.map(|other| (other, old)).into_iter().chain([(button, job)]) {
        if place == job {
            moved.remove(&place);
        } else {
            moved.insert(place, job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_makers() {
        assert_eq!(Brand::of(Some(0x054c), "Wireless Controller"), Brand::PlayStation);
        assert_eq!(Brand::of(Some(0x057e), "Pro Controller"), Brand::Nintendo);
        // Steam's own copy of a PlayStation controller has the buttons of an Xbox one.
        assert_eq!(Brand::of(Some(0x28de), "PS5 Controller"), Brand::Xbox);
        assert_eq!(Brand::of(Some(0x0f0d), "HORI PS4 Pad"), Brand::PlayStation);
        assert_eq!(Brand::of(Some(0x2dc8), "8BitDo Ultimate"), Brand::Xbox);
        assert_eq!(Brand::of(None, ""), Brand::Xbox);
    }

    #[test]
    fn every_button_has_a_sign_of_its_own() {
        for brand in [Brand::Xbox, Brand::PlayStation, Brand::Nintendo] {
            let signs = Place::ALL.map(|place| sign(place, brand));
            for (at, one) in signs.iter().enumerate() {
                assert!(!signs[..at].contains(one) && *one != Sign::Text(""), "{brand:?} {one:?}");
            }
        }
    }

    #[test]
    fn nintendo_confirms_on_the_right() {
        let none = BTreeMap::new();
        let confirm = |brand, swap| Buttons::new(brand, swap, &none).button(Place::Bottom);
        assert_eq!(confirm(Brand::Xbox, false), Place::Bottom);
        assert_eq!(confirm(Brand::Xbox, true), Place::Right);
        assert_eq!(confirm(Brand::Nintendo, false), Place::Right);
        assert_eq!(sign(confirm(Brand::Nintendo, false), Brand::Nintendo), Sign::Text("A"));
        assert_eq!(confirm(Brand::Nintendo, true), Place::Bottom);
    }

    #[test]
    fn a_button_gets_its_job_whatever_is_swapped() {
        for (brand, swap) in
            [(Brand::Xbox, false), (Brand::Xbox, true), (Brand::Nintendo, false), (Brand::Nintendo, true)]
        {
            for job in Place::ALL {
                let mut moved = BTreeMap::new();
                give(&mut moved, brand, swap, Place::Top, job);
                assert_eq!(Buttons::new(brand, swap, &moved).job(Place::Top), job, "{brand:?} {swap}");
            }
        }
    }

    #[test]
    fn moving_a_button_loses_none() {
        let mut moved = BTreeMap::new();
        assign(&mut moved, Place::Top, Place::Left);
        assign(&mut moved, Place::LeftShoulder, Place::Left);
        let buttons = Buttons::new(Brand::Xbox, false, &moved);
        assert_eq!(buttons.job(Place::LeftShoulder), Place::Left);
        for job in Place::ALL {
            assert_eq!(buttons.job(buttons.button(job)), job);
        }
        assign(&mut moved, Place::LeftShoulder, Place::LeftShoulder);
        assign(&mut moved, Place::Top, Place::Top);
        assert!(moved.is_empty());
        // Written by hand, with no button left to go back.
        let broken = BTreeMap::from([(Place::Right, Place::Bottom)]);
        assert_eq!(Buttons::new(Brand::Xbox, false, &broken), Buttons::default());
    }
}
