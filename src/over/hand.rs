//! A keyboard that exists only while the user types with a controller. Every key comes from a press of theirs;
//! nothing here decides to send anything.
use super::surface::Heard;
use std::{
    fs::File,
    io::Write,
    os::fd::{AsFd, FromRawFd},
    time::Instant,
};
use wayland_client::{Connection, QueueHandle, delegate_noop, globals::GlobalList, protocol::wl_seat::WlSeat};

#[allow(clippy::all, non_camel_case_types, non_upper_case_globals, unused)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("./protocols/virtual-keyboard-unstable-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("./protocols/virtual-keyboard-unstable-v1.xml");
}
use protocol::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Letter(char),
    /// Takes back what is before the cursor.
    Delete,
    Enter,
    Left,
    Right,
}

/// These are where every keyboard has them, as some programs go by the place of a key and not by its name.
const NAMED: [(Press, u32, &str); 5] = [
    (Press::Delete, 14, "BackSpace"),
    (Press::Enter, 28, "Return"),
    (Press::Left, 105, "Left"),
    (Press::Right, 106, "Right"),
    (Press::Letter(' '), 57, "space"),
];

/// Keys that have a letter or a sign on most keyboards. Here they get whichever is needed.
fn free() -> impl Iterator<Item = u32> {
    (2..=13).chain(16..=27).chain(30..=41).chain(43..=53)
}

pub struct Hand {
    connection: Connection,
    device: ZwpVirtualKeyboardV1,
    /// What is on the free keys, in their order.
    letters: Vec<char>,
    begun: Instant,
}

impl Hand {
    /// None where the desktop does not allow it.
    pub fn new(connection: &Connection, globals: &GlobalList, handle: &QueueHandle<Heard>) -> Option<Self> {
        let seat: WlSeat = globals.bind(handle, 1..=1, ()).ok()?;
        let keyboards: ZwpVirtualKeyboardManagerV1 = globals.bind(handle, 1..=1, ()).ok()?;
        let device = keyboards.create_virtual_keyboard(&seat, handle, ());
        let hand = Self { connection: connection.clone(), device, letters: vec![], begun: Instant::now() };
        hand.label().then_some(hand)
    }

    pub fn press(&mut self, press: Press) {
        let Some(key) = self.key(press) else { return };
        let now = self.begun.elapsed().as_millis() as u32;
        self.device.key(now, key, 1);
        self.device.key(now, key, 0);
        let _ = self.connection.flush();
    }

    fn key(&mut self, press: Press) -> Option<u32> {
        if let Some((_, key, _)) = NAMED.iter().find(|(named, ..)| *named == press) {
            return Some(*key);
        }
        let Press::Letter(letter) = press else { return None };
        let at = match self.letters.iter().position(|known| *known == letter) {
            Some(at) => at,
            None => {
                if self.letters.len() == free().count() {
                    self.letters.clear();
                }
                self.letters.push(letter);
                if !self.label() {
                    self.letters.pop();
                    return None;
                }
                self.letters.len() - 1
            }
        };
        free().nth(at)
    }

    /// Tells everyone what is on the keys.
    fn label(&self) -> bool {
        const XKB: u32 = 1;
        let mut text = keymap(&self.letters);
        text.push('\0');
        // SAFETY: the name is a valid string, and a descriptor that was just made belongs to nobody else.
        let mut file = unsafe {
            match libc::memfd_create(c"onlauncher-keys".as_ptr(), libc::MFD_CLOEXEC) {
                file if file < 0 => return false,
                file => File::from_raw_fd(file),
            }
        };
        if file.write_all(text.as_bytes()).is_err() {
            return false;
        }
        self.device.keymap(XKB, file.as_fd(), text.len() as u32);
        self.device.modifiers(0, 0, 0, 0);
        true
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        self.device.destroy();
        let _ = self.connection.flush();
    }
}

fn keymap(letters: &[char]) -> String {
    let named = NAMED.iter().map(|(_, key, name)| (*key, name.to_string()));
    let written = free().zip(letters).map(|(key, letter)| (key, format!("U{:04X}", u32::from(*letter))));
    let (mut codes, mut symbols) = (String::new(), String::new());
    for (key, name) in named.chain(written) {
        // The numbers of keys are 8 higher in here.
        codes += &format!("<K{key}> = {};\n", key + 8);
        symbols += &format!("key <K{key}> {{ [ {name} ] }};\n");
    }
    format!(
        "xkb_keymap {{\nxkb_keycodes \"onlauncher\" {{\nminimum = 8;\nmaximum = 255;\n{codes}}};\n\
         xkb_types \"onlauncher\" {{ include \"complete\" }};\nxkb_compatibility \"onlauncher\" {{ include \"complete\" }};\n\
         xkb_symbols \"onlauncher\" {{\n{symbols}}};\n}};\n"
    )
}

delegate_noop!(Heard: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(Heard: ignore ZwpVirtualKeyboardV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_never_take_the_place_of_a_named_key() {
        assert!(free().all(|key| NAMED.iter().all(|(_, named, _)| *named != key)));
    }

    #[test]
    fn every_letter_has_its_own_key() {
        let text = keymap(&['h', 'é']);
        assert!(text.contains("<K2> = 10;") && text.contains("key <K2> { [ U0068 ] };"));
        assert!(text.contains("<K3> = 11;") && text.contains("key <K3> { [ U00E9 ] };"));
        assert!(text.contains("key <K14> { [ BackSpace ] };"));
    }
}
