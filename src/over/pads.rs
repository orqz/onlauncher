//! Reads the controllers directly from the system while a game has the screen.
//!
//! It uses no processor time while it waits. Until the menu is open, only a short press of the PS or Xbox button alone
//! is reported. The controllers are then taken away from every other program that reads them the same way. Programs
//! with a way of their own, such as Steam and some games in Proton, still see the input.
use onlauncher_core::pad::{Brand, Place};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{ErrorKind, Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::{fs::OpenOptionsExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    time::{Duration, Instant},
};

const DEVICES: &str = "/dev/input";
const FACTS: &str = "/sys/class/input";

/// The button counts when it was down for less than this. Holding it is for the system or Steam.
const SHORT: Duration = Duration::from_millis(600);
/// One controller can appear twice, once by itself and once as Steam's copy.
const TWICE: Duration = Duration::from_millis(250);
/// How long to wait for a stick to return, if the game can't be told that it did.
const COME_BACK: Duration = Duration::from_millis(400);
/// A stick closer to the centre than this is at rest.
const REST: f32 = 0.15;
/// After the menu closed, how long to wait for the buttons to be released before the game gets the controller back.
const LET_GO: Duration = Duration::from_millis(1500);

const KEY: u16 = 1;
const ABSOLUTE: u16 = 3;
const GUIDE: u16 = 316;
const FIRST_PAD_KEY: u32 = 0x130;
const LETTER_A: u32 = 30;
/// The directions of the D-pad.
const CROSS: [(u16, Button, Button); 2] = [(16, Button::Left, Button::Right), (17, Button::Up, Button::Down)];
const EVENT: usize = size_of::<libc::input_event>();

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Place(Place),
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    /// When the PS or Xbox button was pressed.
    Guide(Instant),
    Button(Button, bool, Brand),
    /// From -1 to 1, right and down are positive. The last value is true for the right stick.
    Stick(f32, f32, bool),
}

pub struct Pads {
    news: mpsc::Receiver<News>,
    taken: Arc<AtomicBool>,
    waker: UnixStream,
}

impl Pads {
    /// Calls `wake` after each event.
    pub fn watch(wake: impl Fn() + Send + 'static) -> Option<Self> {
        let (waker, door) = UnixStream::pair().ok()?;
        door.set_nonblocking(true).ok()?;
        let (tx, news) = mpsc::channel();
        let taken = Arc::new(AtomicBool::new(false));
        let theirs = taken.clone();
        let say = move |news| {
            if tx.send(news).is_ok() {
                wake();
            }
        };
        std::thread::Builder::new().name("pads".into()).spawn(move || run(door, &theirs, say)).ok()?;
        Some(Self { news, taken, waker })
    }

    pub fn news(&self) -> Vec<News> {
        self.news.try_iter().collect()
    }

    /// Takes the controllers away from the game, or gives them back.
    pub fn take(&self, taken: bool) {
        self.taken.store(taken, SeqCst);
        let _ = (&self.waker).write(&[1]);
    }
}

/// Ends when `Pads` is dropped, as that closes the connection.
fn run(mut door: UnixStream, taken: &AtomicBool, say: impl Fn(News)) {
    let mut table = Table::default();
    let folder = Folder::watch();
    table.look();
    loop {
        let mut wanted = vec![wait_for(door.as_raw_fd())];
        wanted.extend(folder.as_ref().map(|folder| wait_for(folder.0.as_raw_fd())));
        let first = wanted.len();
        let names: Vec<PathBuf> = table.pads.keys().cloned().collect();
        wanted.extend(names.iter().map(|name| wait_for(table.pads[name].file.as_raw_fd())));
        let patience = table.patience().map_or(-1, |left| left.as_millis() as i32 + 1);
        // SAFETY: the list is as long as said, and all files in it stay open during the call.
        let count = unsafe { libc::poll(wanted.as_mut_ptr(), wanted.len() as libc::nfds_t, patience) };
        if count < 0 && std::io::Error::last_os_error().kind() != ErrorKind::Interrupted {
            return;
        }
        if wanted[0].revents != 0 {
            let mut rings = [0; 64];
            match door.read(&mut rings) {
                Ok(0) => return,
                Ok(_) => table.take(taken.load(SeqCst)),
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return,
            }
        }
        if let Some(folder) = folder.as_ref().filter(|_| wanted[1].revents != 0) {
            folder.empty();
            table.look();
        }
        for (name, ready) in names.iter().zip(&wanted[first..]).filter(|(_, ready)| ready.revents != 0) {
            for news in table.read(name, ready.revents) {
                say(news);
            }
        }
        table.settle();
    }
}

fn wait_for(fd: RawFd) -> libc::pollfd {
    libc::pollfd { fd, events: libc::POLLIN, revents: 0 }
}

/// Watches for new controllers.
struct Folder(File);

impl Folder {
    fn watch() -> Option<Self> {
        use std::os::fd::FromRawFd;
        // SAFETY: plain calls, and the new file belongs to nobody else.
        let file = unsafe {
            let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
            (fd >= 0).then(|| File::from_raw_fd(fd))?
        };
        // A new device can be read only a moment after it appeared, when its permissions are set.
        let kinds = libc::IN_CREATE | libc::IN_ATTRIB;
        // SAFETY: the name is a valid text.
        let watched = unsafe { libc::inotify_add_watch(file.as_raw_fd(), c"/dev/input".as_ptr(), kinds) };
        (watched >= 0).then_some(Self(file))
    }

    fn empty(&self) {
        let mut news = [0; 4096];
        while (&self.0).read(&mut news).is_ok_and(|count| count > 0) {}
    }
}

struct Pad {
    file: File,
    brand: Brand,
    /// Made by a program, such as Steam's copy of a real one.
    copy: bool,
    taken: bool,
    down: HashSet<u16>,
    /// When the PS or Xbox button went down, unless something else was pressed with it.
    alone: Option<Instant>,
    /// Lowest and highest value of an axis.
    ranges: HashMap<u16, (f32, f32)>,
    tilt: HashMap<u16, f32>,
    /// Buttons and axes that were in use when the menu opened. They are ignored until they are released.
    before: HashSet<(u16, u16)>,
    /// Events written for the game that were not read back yet.
    echo: Vec<(u16, u16, i32)>,
    /// Since when the sticks have to rest before the controller is taken.
    waiting: Option<Instant>,
}

#[derive(Default)]
struct Table {
    pads: HashMap<PathBuf, Pad>,
    taken: bool,
    /// The menu is closed, but the game waits until all buttons are up.
    returning: Option<Instant>,
    pressed: Option<Instant>,
}

impl Table {
    /// Opens new controllers.
    fn look(&mut self) {
        let Ok(files) = std::fs::read_dir(DEVICES) else { return };
        for path in files.flatten().map(|file| file.path()) {
            if self.pads.contains_key(&path) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()).filter(|name| name.starts_with("event"))
            else {
                continue;
            };
            let facts = Path::new(FACTS).join(name);
            if let Some(mut pad) = Pad::open(&path, &facts) {
                if self.taken {
                    pad.take(true);
                }
                self.pads.insert(path, pad);
            }
        }
    }

    fn take(&mut self, taken: bool) {
        if taken {
            self.taken = true;
            self.returning = None;
            self.pads.values_mut().for_each(|pad| pad.take(true));
        } else if self.taken {
            self.returning = Some(Instant::now());
        }
    }

    /// The game must not see the button that closed the menu.
    fn settle(&mut self) {
        self.pads.values_mut().for_each(Pad::settle);
        let Some(since) = self.returning else { return };
        if since.elapsed() >= LET_GO || self.pads.values().all(|pad| pad.down.is_empty()) {
            self.returning = None;
            self.taken = false;
            self.pads.values_mut().for_each(|pad| pad.take(false));
        }
    }

    fn patience(&self) -> Option<Duration> {
        let waiting = self.pads.values().filter_map(|pad| Some(COME_BACK.saturating_sub(pad.waiting?.elapsed())));
        waiting.chain(self.returning.map(|since| LET_GO.saturating_sub(since.elapsed()))).min()
    }

    fn read(&mut self, name: &Path, ready: i16) -> Vec<News> {
        let real = self.pads.values().any(|pad| !pad.copy);
        let (taken, menu) = (self.taken, self.taken && self.returning.is_none());
        let Some(pad) = self.pads.get_mut(name) else { return vec![] };
        let mut raw = [0; EVENT * 64];
        let count = match pad.file.read(&mut raw) {
            Ok(count) if count > 0 => count,
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
                    && ready & libc::POLLHUP == 0 =>
            {
                0
            }
            // Unplugged.
            _ => {
                let gone = self.pads.remove(name).filter(|pad| menu && (!pad.copy || !real));
                return gone.map(Pad::let_go).unwrap_or_default();
            }
        };
        let mut news = vec![];
        for event in raw[..count].as_chunks::<EVENT>().0 {
            // The time comes first, and its size differs between systems.
            let rest = &event[EVENT - 8..];
            let kind = u16::from_ne_bytes([rest[0], rest[1]]);
            let code = u16::from_ne_bytes([rest[2], rest[3]]);
            let value = i32::from_ne_bytes([rest[4], rest[5], rest[6], rest[7]]);
            pad.handle_event(kind, code, value, taken, &mut news);
        }
        if pad.copy && real {
            return vec![];
        }
        news.retain(|news| match news {
            News::Guide(at) => {
                let again = self.pressed.is_some_and(|before| at.duration_since(before) < TWICE);
                self.pressed = Some(*at);
                !again
            }
            _ => menu,
        });
        news
    }
}

impl Pad {
    fn open(path: &Path, facts: &Path) -> Option<Self> {
        let read = |name: &str| std::fs::read_to_string(facts.join("device").join(name)).unwrap_or_default();
        if !is_pad(&read("capabilities/key")) {
            return None;
        }
        let mut how = File::options();
        how.read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC);
        // Writing is only needed for `calm`.
        let file = how.clone().write(true).open(path).or_else(|_| how.open(path)).ok()?;
        let vendor = u16::from_str_radix(read("id/vendor").trim(), 16).ok();
        let copy = std::fs::canonicalize(facts).is_ok_and(|place| place.starts_with("/sys/devices/virtual/input"));
        let axes = [0, 1, 2, 3, 4, 5].into_iter().filter_map(|axis| Some((axis, range(&file, axis)?)));
        let (ranges, now): (HashMap<_, _>, Vec<_>) =
            axes.map(|(axis, (low, high, now))| ((axis, (low, high)), (axis, now))).unzip();
        let mut pad = Self {
            brand: Brand::of(vendor, read("name").trim()),
            file,
            copy,
            taken: false,
            down: HashSet::new(),
            alone: None,
            ranges,
            tilt: HashMap::new(),
            before: HashSet::new(),
            echo: vec![],
            waiting: None,
        };
        now.into_iter().for_each(|(axis, now)| pad.lean(axis, now, false, &mut vec![]));
        Some(pad)
    }

    /// Releases everything for the game when the menu opens, as it won't see the real release.
    fn take(&mut self, taken: bool) {
        self.waiting = None;
        if !taken {
            self.before.clear();
            return self.grab(false);
        }
        if self.taken {
            return;
        }
        self.before = self.down.iter().map(|code| (KEY, *code)).collect();
        let tilted: Vec<_> = self.tilt.keys().copied().filter(|axis| !self.rests(*axis)).collect();
        self.before.extend(tilted.into_iter().map(|axis| (ABSOLUTE, axis)));
        if self.calm() || self.before.is_empty() {
            self.grab(true);
        } else {
            self.waiting = Some(Instant::now());
        }
    }

    /// Takes a controller that had to wait.
    fn settle(&mut self) {
        let Some(since) = self.waiting else { return };
        if since.elapsed() >= COME_BACK || self.before.is_empty() {
            self.waiting = None;
            self.grab(true);
        }
    }

    /// Tells every program that reads this controller that everything was released. False if that is not allowed. The
    /// controller itself does not change, and only onlauncher gets its next events.
    fn calm(&mut self) -> bool {
        const SYNC: u16 = 0;
        let rest = |axis: u16| match self.ranges.get(&axis) {
            Some((low, _)) if self.is_trigger(axis) => *low as i32,
            Some((low, high)) => ((low + high + 1.0) / 2.0).floor() as i32,
            None => 0,
        };
        let known = |(kind, code): &&(u16, u16)| *kind == KEY || *code >= 16 || self.ranges.contains_key(code);
        let told: Vec<_> = self
            .before
            .iter()
            .filter(known)
            .map(|(kind, code)| (*kind, *code, if *kind == KEY { 0 } else { rest(*code) }))
            .collect();
        if told.len() < self.before.len() {
            return false;
        }
        let mut raw = vec![];
        for (kind, code, value) in told.iter().chain(&[(SYNC, 0, 0)]) {
            // The system fills in the time.
            raw.extend([0; EVENT - 8]);
            raw.extend(kind.to_ne_bytes());
            raw.extend(code.to_ne_bytes());
            raw.extend(value.to_ne_bytes());
        }
        let done = told.is_empty() || (&self.file).write(&raw).is_ok_and(|count| count == raw.len());
        if done {
            self.echo = told;
        }
        done
    }

    /// Releases everything that was held here.
    fn let_go(self) -> Vec<News> {
        let mut news: Vec<_> = self.down.iter().filter_map(|code| button(*code, self.brand)).collect();
        for (axis, less, more) in CROSS {
            let tilt = self.tilt.get(&axis).copied().unwrap_or(0.0);
            news.extend((tilt != 0.0).then_some(if tilt < 0.0 { less } else { more }));
        }
        let news = news.into_iter().map(|button| News::Button(button, false, self.brand));
        news.chain([News::Stick(0.0, 0.0, false), News::Stick(0.0, 0.0, true)]).collect()
    }

    /// Without the axes of a second stick, these two belong to that stick.
    fn is_trigger(&self, axis: u16) -> bool {
        matches!(axis, 2 | 5)
            && (self.ranges.is_empty() || self.ranges.contains_key(&3) && self.ranges.contains_key(&4))
    }

    fn rests(&self, axis: u16) -> bool {
        let tilt = self.tilt.get(&axis).copied().unwrap_or(0.0);
        if self.is_trigger(axis) { tilt < REST - 1.0 } else { tilt.abs() < REST }
    }

    fn grab(&mut self, taken: bool) {
        // EVIOCGRAB. Another program may already have exclusive access, which is fine.
        const GRAB: libc::Ioctl = 0x4004_4590;
        if std::mem::replace(&mut self.taken, taken) != taken {
            // SAFETY: the call takes a plain number.
            unsafe { libc::ioctl(self.file.as_raw_fd(), GRAB, libc::c_int::from(taken)) };
        }
    }

    fn handle_event(&mut self, kind: u16, code: u16, value: i32, taken: bool, news: &mut Vec<News>) {
        if let Some(at) = self.echo.iter().position(|echo| *echo == (kind, code, value)) {
            self.echo.swap_remove(at);
            // It may still be held and then reported again. That is not a new press, so `before` stays.
            if kind == KEY {
                self.down.remove(&code);
                self.alone = None;
            } else {
                self.lean(code, value, false, &mut vec![]);
            }
            return;
        }
        // Input from before the menu opened is ignored, even its release.
        let old = self.before.contains(&(kind, code));
        let taken = taken && !old;
        match kind {
            KEY if value < 2 => {
                let down = value == 1;
                if down {
                    self.down.insert(code)
                } else {
                    self.down.remove(&code)
                };
                if code == GUIDE {
                    let since = std::mem::take(&mut self.alone);
                    self.alone = (down && self.down.len() == 1 && !self.squeezes()).then(Instant::now);
                    if !down && since.is_some_and(|since| since.elapsed() < SHORT) {
                        news.push(News::Guide(Instant::now()));
                    }
                } else {
                    self.alone = None;
                    if let (true, Some(button)) = (taken, button(code, self.brand)) {
                        news.push(News::Button(button, down, self.brand));
                    }
                }
            }
            ABSOLUTE => self.lean(code, value, taken, news),
            _ => {}
        }
        if old && if kind == KEY { !self.down.contains(&code) } else { self.rests(code) } {
            self.before.remove(&(kind, code));
        }
    }

    /// Whether a trigger is pulled. Some controllers have no buttons for them.
    fn squeezes(&self) -> bool {
        [2, 5].iter().any(|axis| self.tilt.get(axis).is_some_and(|tilt| *tilt > 0.0))
    }

    fn lean(&mut self, axis: u16, value: i32, taken: bool, news: &mut Vec<News>) {
        if let Some((_, less, more)) = CROSS.iter().find(|(cross, ..)| *cross == axis) {
            let before = self.tilt.insert(axis, value.signum() as f32).unwrap_or(0.0);
            for (button, was, is) in [(*less, before < 0.0, value < 0), (*more, before > 0.0, value > 0)] {
                if was != is && taken {
                    news.push(News::Button(button, is, self.brand));
                }
            }
            return;
        }
        if axis > 5 {
            return;
        }
        let (low, high) = self.ranges.get(&axis).copied().unwrap_or((0.0, 255.0));
        let tilt = ((value as f32 - low) / (high - low).max(1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
        self.tilt.insert(axis, tilt);
        let old = |axis: u16| self.before.contains(&(ABSOLUTE, axis));
        let part = |axis: u16| self.tilt.get(&axis).copied().filter(|_| !old(axis)).unwrap_or(0.0);
        if taken {
            match axis {
                0 | 1 => news.push(News::Stick(part(0), part(1), false)),
                3 | 4 => news.push(News::Stick(part(3), part(4), true)),
                _ => {}
            }
        }
    }
}

/// Reads the list of keys of a device. A controller has its lowest button and is no keyboard.
fn is_pad(keys: &str) -> bool {
    // Words of 64 keys, the highest first.
    let words: Vec<u64> =
        keys.split_whitespace().rev().map(|word| u64::from_str_radix(word, 16).unwrap_or(0)).collect();
    let has = |key: u32| words.get(key as usize / 64).is_some_and(|word| word >> (key % 64) & 1 == 1);
    has(FIRST_PAD_KEY) && !has(LETTER_A)
}

/// The lowest, highest and current value.
fn range(file: &File, axis: u16) -> Option<(f32, f32, i32)> {
    // EVIOCGABS
    const ABS: libc::Ioctl = 0x8018_4540;
    let mut facts = [0_i32; 6];
    // SAFETY: the kernel writes exactly six numbers.
    let answer = unsafe { libc::ioctl(file.as_raw_fd(), ABS + libc::Ioctl::from(axis), facts.as_mut_ptr()) };
    (answer >= 0 && facts[2] > facts[1]).then_some((facts[1] as f32, facts[2] as f32, facts[0]))
}

fn button(code: u16, brand: Brand) -> Option<Button> {
    // The driver for Xbox controllers names these two by their letters, which are swapped compared to the others.
    let (top, left) = if brand == Brand::Xbox { (308, 307) } else { (307, 308) };
    Some(match code {
        304 => Button::Place(Place::Bottom),
        305 => Button::Place(Place::Right),
        _ if code == top => Button::Place(Place::Top),
        _ if code == left => Button::Place(Place::Left),
        310 => Button::Place(Place::LeftShoulder),
        311 => Button::Place(Place::RightShoulder),
        312 => Button::Place(Place::LeftTrigger),
        313 => Button::Place(Place::RightTrigger),
        314 => Button::Place(Place::SmallLeft),
        315 => Button::Place(Place::SmallRight),
        544 => Button::Up,
        545 => Button::Down,
        546 => Button::Left,
        547 => Button::Right,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> Pad {
        Pad {
            file: File::open("/dev/null").unwrap(),
            brand: Brand::PlayStation,
            copy: false,
            taken: false,
            down: HashSet::new(),
            alone: None,
            ranges: HashMap::new(),
            tilt: HashMap::new(),
            before: HashSet::new(),
            echo: vec![],
            waiting: None,
        }
    }

    fn handle_event(pad: &mut Pad, events: &[(u16, u16, i32)], taken: bool) -> Vec<News> {
        let mut news = vec![];
        for (kind, code, value) in events {
            pad.handle_event(*kind, *code, *value, taken, &mut news);
        }
        news
    }

    #[test]
    fn only_the_button_by_itself_opens_the_menu() {
        let mut pad = pad();
        assert!(matches!(handle_event(&mut pad, &[(KEY, GUIDE, 1), (KEY, GUIDE, 0)], false)[..], [News::Guide(_)]));
        // All five together open onlauncher itself, whatever the order.
        let combo = [310, 311, 312, 313, GUIDE];
        for turn in 0..5 {
            let order = combo.iter().cycle().skip(turn).take(5);
            let down: Vec<_> = order.clone().map(|code| (KEY, *code, 1)).collect();
            let up: Vec<_> = order.map(|code| (KEY, *code, 0)).collect();
            assert_eq!(handle_event(&mut pad, &[down, up].concat(), false), []);
        }
        // Triggers without buttons.
        assert_eq!(
            handle_event(&mut pad, &[(ABSOLUTE, 2, 255), (KEY, GUIDE, 1), (KEY, GUIDE, 0), (ABSOLUTE, 2, 0)], false),
            []
        );
        // Holding it is for turning the controller off.
        handle_event(&mut pad, &[(KEY, GUIDE, 1)], false);
        pad.alone = Instant::now().checked_sub(SHORT);
        assert_eq!(handle_event(&mut pad, &[(KEY, GUIDE, 0)], false), []);
    }

    #[test]
    fn says_nothing_about_a_game_that_is_played() {
        let play = [(KEY, 304, 1), (KEY, 304, 0), (ABSOLUTE, 0, 255), (ABSOLUTE, 16, 1), (ABSOLUTE, 16, 0)];
        assert_eq!(handle_event(&mut pad(), &play, false), []);
    }

    #[test]
    fn speaks_every_controller() {
        let mut pad = pad();
        let brand = Brand::PlayStation;
        assert_eq!(
            handle_event(&mut pad, &[(KEY, 305, 1), (KEY, 305, 0), (KEY, 307, 1)], true),
            [
                News::Button(Button::Place(Place::Right), true, brand),
                News::Button(Button::Place(Place::Right), false, brand),
                News::Button(Button::Place(Place::Top), true, brand)
            ]
        );
        assert_eq!(
            handle_event(&mut pad, &[(ABSOLUTE, 16, -1), (ABSOLUTE, 16, 1)], true),
            [
                News::Button(Button::Left, true, brand),
                News::Button(Button::Left, false, brand),
                News::Button(Button::Right, true, brand)
            ]
        );
        assert_eq!(handle_event(&mut pad, &[(ABSOLUTE, 1, 255)], true), [News::Stick(0.0, 1.0, false)]);
        assert_eq!(button(307, Brand::Xbox), Some(Button::Place(Place::Left)));
    }

    /// A pipe returns every event written to it, as a controller does.
    fn piped() -> (Pad, UnixStream) {
        let (ours, game) = UnixStream::pair().unwrap();
        game.set_nonblocking(true).unwrap();
        let ranges = [0, 1, 2, 3, 4, 5].into_iter().map(|axis| (axis, (0.0, 255.0))).collect();
        (Pad { file: File::from(std::os::fd::OwnedFd::from(ours)), ranges, ..pad() }, game)
    }

    fn told(game: &mut UnixStream) -> Vec<(u16, u16, i32)> {
        let mut raw = [0; EVENT * 16];
        let count = game.read(&mut raw).unwrap_or(0);
        let number = |bytes: &[u8]| u16::from_ne_bytes([bytes[0], bytes[1]]);
        let events = raw[..count].as_chunks::<EVENT>().0.iter().map(|event| &event[EVENT - 8..]);
        let mut events: Vec<_> =
            events.map(|e| (number(e), number(&e[2..]), i32::from_ne_bytes([e[4], e[5], e[6], e[7]]))).collect();
        events.sort_unstable();
        events
    }

    #[test]
    fn the_game_gets_the_release_of_all_buttons() {
        let (mut pad, mut game) = piped();
        let held = [(ABSOLUTE, 1, 0), (ABSOLUTE, 5, 255), (ABSOLUTE, 16, 1), (ABSOLUTE, 0, 128), (KEY, 304, 1)];
        handle_event(&mut pad, &held, false);
        pad.take(true);
        assert!(pad.taken, "at once");
        let let_go = [(0, 0, 0), (KEY, 304, 0), (ABSOLUTE, 1, 128), (ABSOLUTE, 5, 0), (ABSOLUTE, 16, 0)];
        assert_eq!(told(&mut game), let_go);

        // The same events are read back here, and the controller still reports what is held. All of it is ignored.
        assert_eq!(handle_event(&mut pad, &let_go[1..], true), []);
        assert!(matches!(handle_event(&mut pad, &held, true)[..], [News::Stick(across, 0.0, false)] if across < 0.1));
        handle_event(&mut pad, &[(KEY, 304, 0), (ABSOLUTE, 1, 127), (ABSOLUTE, 16, 0)], true);
        let brand = Brand::PlayStation;
        assert_eq!(
            handle_event(&mut pad, &[(KEY, 304, 1), (ABSOLUTE, 16, 1)], true),
            [News::Button(Button::Place(Place::Bottom), true, brand), News::Button(Button::Right, true, brand)]
        );
        assert!(matches!(handle_event(&mut pad, &[(ABSOLUTE, 1, 255)], true)[..], [News::Stick(_, 1.0, false)]));
    }

    #[test]
    fn waits_for_the_sticks_where_the_game_can_not_be_told() {
        // This one can't be written to.
        let held = || {
            let mut pad = Pad { ranges: HashMap::from([(1, (0.0, 255.0))]), ..pad() };
            handle_event(&mut pad, &[(ABSOLUTE, 1, 0)], false);
            pad.take(true);
            pad.settle();
            assert!(!pad.taken && pad.waiting.is_some());
            pad
        };
        let mut pad = held();
        handle_event(&mut pad, &[(ABSOLUTE, 1, 126)], true);
        pad.settle();
        assert!(pad.taken);
        let mut pad = held();
        pad.waiting = Instant::now().checked_sub(COME_BACK);
        pad.settle();
        assert!(pad.taken, "not for ever");
    }

    #[test]
    fn an_unplugged_controller_releases_its_buttons() {
        // The other end is closed, as when the cable is unplugged.
        let (pad, _) = piped();
        let mut table = Table { pads: HashMap::from([("pad".into(), pad)]), taken: true, ..Table::default() };
        let pad = table.pads.values_mut().next().unwrap();
        handle_event(pad, &[(KEY, 304, 1), (ABSOLUTE, 17, 1), (ABSOLUTE, 3, 255)], true);
        let brand = Brand::PlayStation;
        assert_eq!(
            table.read(Path::new("pad"), libc::POLLHUP),
            [
                News::Button(Button::Place(Place::Bottom), false, brand),
                News::Button(Button::Down, false, brand),
                News::Stick(0.0, 0.0, false),
                News::Stick(0.0, 0.0, true)
            ]
        );
        assert!(table.pads.is_empty());
    }

    #[test]
    fn tells_controllers_from_keyboards() {
        // A PS5 controller, its touchpad, and a keyboard.
        assert!(is_pad("7fdb000000000000 0 0 0 0"));
        assert!(!is_pad("2520 10000 0 0 0 0"));
        assert!(!is_pad("1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe"));
        assert!(!is_pad(""));
    }
}
