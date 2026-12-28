//! The controls of the settings, and the focus in them.
use crate::{
    sheet::Page,
    sound::Cue,
    state::{Action, App, Tab},
};
use bevy::prelude::*;
use onlauncher_core::{
    autostart::{self, watcher},
    friends, *,
};

mod countries;
mod jobs;
mod keys;
mod rows;
#[cfg(test)]
mod tests;

use jobs::{Job, Question};
pub use jobs::{News, update};
use keys::configured;
pub use keys::{Ask, Field, Service, Stop};
pub use rows::{CHIPS, CORNERS, Control, Item, LINE, Link, Section, Sight, on_the_right, short, title};
use rows::{SIZES, hundredths};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Section(Section),
    Row(Item),
    /// One of several parts of a row.
    Part(Item, usize),
    /// A slider, in hundredths of its length.
    Slide(Item, u32),
    Stop(Stop),
}

#[derive(Default)]
pub struct Settings {
    pub section: Section,
    /// The focus is in the panel, not on the cards.
    pub inside: bool,
    /// The row in focus. None is the first one.
    item: Option<Item>,
    pub chip: usize,
    /// Asks what to do with a key: 0 is to change it, 1 to remove it.
    asked: Option<usize>,
    pub field: Option<Field>,
    pub autostart: Option<autostart::Status>,
    /// The requested value of a switch that is still being applied.
    starting: Option<bool>,
    pub checks: [Option<Check>; 4],
    checking: [bool; 4],
    /// Goes up with every new key.
    round: [u32; 4],
    /// None without a Discord application, which also hides the rows about it.
    pub sight: Option<Sight>,
    /// Why nothing is shown on Discord right now.
    pub no_discord: Option<String>,
    asking: Option<Question>,
    /// Goes up with every new request.
    questions: u32,
    /// The last answer, and the id of its game.
    answer: Option<(String, Option<friends::Shown>)>,
    /// Why the overlay can't work here.
    pub no_overlay: Option<String>,
    jobs: Vec<Job>,
    /// Seconds until the settings are written, so that a held slider does not save on every step.
    unsaved: Option<f32>,
    overlay_changed: bool,
    applying: bool,
    combo: Option<watcher::State>,
    /// Names of the monitors that are connected.
    pub monitors: Vec<String>,
    /// Pressed without a pointer, so that the button still moves.
    pub tap: bool,
}

/// Everything that a press can change here, to choose its sound.
pub type Focus = (Section, bool, Item, usize, Option<usize>, Option<(usize, Stop)>);

impl Settings {
    /// The row in focus. The chosen one may be gone.
    pub fn item(&self) -> Item {
        let items = self.items();
        self.item.filter(|item| items.contains(item)).unwrap_or(items[0])
    }

    /// What friends see of this game. None until it is known.
    pub fn seen(&self, id: &str) -> Option<&Option<friends::Shown>> {
        self.answer.as_ref().filter(|(about, _)| about == id).map(|(_, shown)| shown)
    }

    pub fn focus(&self) -> Focus {
        let field = self.field.as_ref().map(|field| (field.step, field.stop));
        (self.section, self.inside, self.item(), self.chip, self.asked, field)
    }

    fn starts(&self) -> bool {
        let known = self.autostart.as_ref().is_some_and(|status| status.state == autostart::State::On);
        self.starting.unwrap_or(known)
    }

    /// Leaves the panel, and discards the typed text.
    pub fn leave(&mut self) {
        (self.inside, self.asked, self.field) = (false, None, None);
    }

    pub fn save_soon(&mut self, seconds: f32) {
        self.unsaved = Some(seconds);
    }

    /// Whether a change was not saved yet. The caller saves it.
    pub fn take_unsaved(&mut self) -> bool {
        self.unsaved.take().is_some()
    }
}

/// The switches that only change one value.
fn switch(config: &mut Config, item: Item) -> Option<&mut bool> {
    Some(match item {
        Item::Sounds => &mut config.sound.on,
        Item::Motion => &mut config.reduce_motion,
        Item::KeySites => &mut config.hide_key_sites,
        Item::Swap => &mut config.comfort.swap,
        Item::Rumble => &mut config.comfort.rumble,
        Item::Contrast => &mut config.comfort.contrast,
        Item::Night => &mut config.comfort.dim_at_night,
        Item::Windowed => &mut config.comfort.windowed,
        Item::Light => &mut config.comfort.light,
        Item::Discord => &mut config.discord.on,
        Item::Browsing => &mut config.discord.browsing,
        _ => return None,
    })
}

/// Moves to the next or previous value, and around at the ends.
fn turn<T: Clone + PartialEq>(now: &mut T, all: &[T], on: bool) {
    let at = all.iter().position(|one| one == now).unwrap_or(0);
    *now = all[(at + if on { 1 } else { all.len() - 1 }) % all.len()].clone();
}

impl App {
    pub fn act_settings(&mut self, action: Action) {
        if action == Action::Accept {
            self.settings.tap = true;
        }
        if self.settings.field.is_some() {
            return self.act_field(action);
        }
        if let Action::Set(spot) = action {
            return self.set(spot);
        }
        if !self.settings.inside {
            return match action {
                Action::Back if self.back_to_yours() => {}
                Action::Back => self.tab = Tab::Library,
                Action::Left => self.menu = true,
                Action::Up | Action::Down => {
                    let at = self.settings.section.index() as i32 + if action == Action::Up { -1 } else { 1 };
                    self.show_section(Section::ALL[at.clamp(0, Section::ALL.len() as i32 - 1) as usize]);
                }
                Action::Right | Action::Accept => self.settings.inside = true,
                _ => {}
            };
        }
        let item = self.settings.item();
        let control = self.settings.control(&self.config, item);
        match (action, control) {
            (Action::Back, Control::Link(Link::Asked(_))) => self.settings.asked = None,
            (Action::Left | Action::Right, Control::Link(Link::Asked(at))) => {
                self.settings.asked = if action == Action::Right { Some(1) } else { at.checked_sub(1) };
            }
            (Action::Up | Action::Down, Control::Numbers(_)) if self.move_chip(action) => {}
            (Action::Up | Action::Down, _) => self.step_row(if action == Action::Up { -1 } else { 1 }),
            (Action::PageStep(step), _) => self.step_row(step * 3),
            (Action::Left, Control::Slider(part, step, _)) => self.slide(item, part - step),
            (Action::Right, Control::Slider(part, step, _)) => self.slide(item, part + step),
            (Action::Left | Action::Right, Control::Style(detailed)) if detailed == (action == Action::Left) => {
                self.set(Spot::Part(item, !detailed as usize));
            }
            (Action::Left | Action::Right, Control::Corner(corner)) => {
                let at = CORNERS.iter().position(|c| *c == corner).unwrap_or(0);
                let next = if action == Action::Left { at.checked_sub(1) } else { Some(at + 1).filter(|at| *at < 4) };
                if let Some(next) = next {
                    self.set(Spot::Part(item, next));
                }
            }
            (Action::Left | Action::Right, Control::List(_)) => self.step_list(item, action == Action::Right),
            (Action::Left | Action::Right, Control::Numbers(_)) if self.move_chip(action) => {}
            (Action::Left, Control::Style(_)) => {}
            (Action::Back | Action::Left, _) => self.settings.leave(),
            (Action::Accept, Control::Style(detailed)) => self.set(Spot::Part(item, !detailed as usize)),
            (Action::Accept, Control::Corner(corner)) => {
                let at = CORNERS.iter().position(|c| *c == corner).unwrap_or(0);
                self.set(Spot::Part(item, (at + 1) % 4));
            }
            (Action::Accept, Control::Numbers(_)) => self.set(Spot::Part(item, self.settings.chip)),
            (Action::Accept, Control::Link(Link::Asked(at))) => self.set(Spot::Part(item, at)),
            (Action::Accept, _) => self.press(item),
            _ => {}
        }
    }

    pub fn find_broken(&mut self) {
        self.settings.jobs.push(Job::Broken);
    }

    pub fn scan_again(&mut self) {
        self.settings.jobs.push(Job::Rescan);
    }

    pub fn show_connections(&mut self) {
        self.show_section(Section::Connections);
        self.settings.inside = true;
        self.cue = Some(Cue::Open);
    }

    fn show_section(&mut self, section: Section) {
        if section != self.settings.section {
            self.settings.section = section;
            self.settings.item = None;
            self.settings.chip = 0;
        }
        self.settings.leave();
    }

    fn step_row(&mut self, step: i32) {
        let settings = &mut self.settings;
        let items = settings.items();
        let at = items.iter().position(|item| *item == settings.item()).unwrap_or(0) as i32;
        let next = items[(at + step).clamp(0, items.len() as i32 - 1) as usize];
        if next != settings.item() {
            settings.item = Some(next);
            settings.asked = None;
            // The numbers are entered from above, at their first line.
            settings.chip = 0;
        }
    }

    /// Moves between the numbers. False if there is none in that direction.
    fn move_chip(&mut self, action: Action) -> bool {
        let at = self.settings.chip;
        let next = match action {
            Action::Left if !at.is_multiple_of(LINE) => at - 1,
            Action::Right if at + 1 != LINE && at + 1 < CHIPS.len() => at + 1,
            Action::Up if at >= LINE => at - LINE,
            Action::Down if at < LINE => (at + LINE).min(CHIPS.len() - 1),
            // The right end has no effect, while going left leaves the panel.
            Action::Right => return true,
            _ => return false,
        };
        self.settings.chip = next;
        true
    }

    fn set(&mut self, spot: Spot) {
        match spot {
            Spot::Section(section) => {
                self.show_section(section);
                self.settings.inside = true;
            }
            Spot::Row(item) => {
                if self.settings.item() != item {
                    self.settings.asked = None;
                }
                (self.settings.inside, self.settings.item) = (true, Some(item));
                if !matches!(self.settings.control(&self.config, item), Control::Link(Link::Asked(_))) {
                    self.press(item);
                }
            }
            Spot::Slide(item, part) => {
                (self.settings.inside, self.settings.item, self.settings.asked) = (true, Some(item), None);
                self.slide(item, part as f32 / 100.0);
            }
            Spot::Part(item, at) => {
                (self.settings.inside, self.settings.item) = (true, Some(item));
                if matches!(self.settings.control(&self.config, item), Control::List(_)) {
                    return self.step_list(item, at == 1);
                }
                let look = &mut self.config.overlay;
                match item {
                    Item::Style => look.detailed = at == 1,
                    Item::Corner => look.corner = CORNERS[at.min(3)],
                    Item::Numbers => {
                        self.settings.chip = at;
                        self.flip_number(at);
                    }
                    Item::Service(service) if at == 0 => return self.connect(service),
                    Item::Service(service) => return self.disconnect(service),
                    _ => return,
                }
                self.cue = Some(Cue::Toggle);
                self.overlay_changed();
            }
            Spot::Stop(_) => {}
        }
    }

    /// Changes a setting from outside this screen.
    pub fn flip(&mut self, item: Item, on: bool) {
        match self.settings.control(&self.config, item) {
            Control::List(_) => self.step_list(item, on),
            _ => self.press(item),
        }
    }

    /// The accept button on most rows.
    fn press(&mut self, item: Item) {
        if let Some(switch) = switch(&mut self.config, item) {
            *switch = !*switch;
            if item == Item::Discord && *switch {
                self.settings.jobs.push(Job::Discord);
            }
            self.look_at_discord();
            self.cue = Some(Cue::Toggle);
            return self.settings.save_soon(0.0);
        }
        match item {
            Item::Autostart => {
                let gone = matches!(self.settings.control(&self.config, item), Control::Nothing);
                // One at a time, or an older answer could win.
                if gone || self.settings.starting.is_some() || self.settings.autostart.is_none() {
                    return;
                }
                let on = !self.settings.starts();
                self.settings.starting = Some(on);
                self.settings.jobs.push(Job::Autostart(Some(on)));
                self.cue = Some(Cue::Toggle);
            }
            Item::Command => self.settings.jobs.push(Job::Copy),
            Item::Combo => {
                let Some(state @ (watcher::State::Off | watcher::State::On)) = &mut self.settings.combo else { return };
                let on = *state == watcher::State::Off;
                *state = if on { watcher::State::On } else { watcher::State::Off };
                self.settings.jobs.push(Job::Combo(Some(on)));
                self.cue = Some(Cue::Toggle);
            }
            Item::Buttons => self.open_sheet(Page::Buttons),
            Item::Test => self.open_sheet(Page::Test),
            Item::Lock => self.open_sheet(Page::Lock),
            Item::Keys => self.open_sheet(Page::Keys),
            Item::Upkeep => self.offer_upkeep(),
            Item::Quit => self.quit = true,
            Item::Show if self.settings.no_overlay.is_none() => {
                self.config.overlay.on = !self.config.overlay.on;
                self.cue = Some(Cue::Toggle);
                self.overlay_changed();
            }
            Item::Service(service) if !configured(&self.config, service) => self.connect(service),
            Item::Service(_) => {
                self.settings.asked = Some(0);
                self.cue = Some(Cue::Open);
            }
            _ if matches!(self.settings.control(&self.config, item), Control::List(_)) => self.step_list(item, true),
            _ => {}
        }
    }

    fn slide(&mut self, item: Item, part: f32) {
        let part = part.clamp(0.0, 1.0);
        if item == Item::Volume {
            let volume = hundredths(part);
            if volume == hundredths(self.config.sound.volume) {
                return;
            }
            self.config.sound.volume = volume as f32 / 100.0;
            self.settings.save_soon(0.4);
        } else {
            let (least, most, step) = SIZES;
            let steps = (part * (most - least) as f32 / step as f32).round() as u32;
            let size = least + steps * step;
            if size == self.config.overlay.size {
                return;
            }
            self.config.overlay.size = size;
            self.overlay_changed();
        }
        self.cue = Some(Cue::Move);
    }

    fn step_list(&mut self, item: Item, on: bool) {
        if item == Item::Country {
            return self.step_country(on);
        }
        const SHOWINGS: [Showing; 3] = [Showing::Everything, Showing::Title, Showing::Nothing];
        let monitors: Vec<_> = [None].into_iter().chain(self.settings.monitors.iter().cloned().map(Some)).collect();
        let languages: Vec<_> = [Language::Automatic].into_iter().chain(Language::ALL).collect();
        let comfort = &mut self.config.comfort;
        let discord = &mut self.config.discord;
        match item {
            Item::Clock => turn(&mut comfort.clock, &[Clock::Automatic, Clock::Hours24, Clock::Hours12], on),
            Item::Language => turn(&mut comfort.language, &languages, on),
            Item::TextSize => turn(&mut comfort.text_size, &Comfort::SIZES, on),
            Item::Tone => turn(&mut self.config.sound.tone, &Tone::ALL, on),
            Item::Saver => turn(&mut comfort.screensaver, &Comfort::MINUTES, on),
            Item::Start => turn(&mut comfort.start, &[Start::Home, Start::Games, Start::Deals], on),
            Item::Frames => turn(&mut comfort.frames, &Comfort::FRAMES, on),
            Item::Monitor => turn(&mut comfort.monitor, &monitors, on),
            Item::Stores => turn(&mut discord.stores, &SHOWINGS, on),
            Item::Consoles => turn(&mut discord.emulated, &SHOWINGS, on),
            Item::Private => turn(&mut discord.private, &[Private::Nothing, Private::Neutral], on),
            Item::ThisGame => {
                let all = [None, Some(Showing::Everything), Some(Showing::Title), Some(Showing::Nothing)];
                let mut choice = self.settings.chosen(&self.config);
                turn(&mut choice, &all, on);
                if let Some((id, _)) = self.settings.sight.as_ref().and_then(|sight| sight.game.as_ref()) {
                    self.config.show_friends(id, &[], choice);
                }
            }
            _ => return,
        }
        self.cue = Some(Cue::Move);
        self.settings.save_soon(0.4);
    }

    fn step_country(&mut self, on: bool) {
        let next = countries::next(self.config.country.as_deref(), on);
        if next == self.config.country {
            return;
        }
        self.config.country = next;
        // Prices are in the currency of the old country.
        self.countries += 1;
        self.deals = None;
        self.market.forget();
        self.offers.clear();
        self.cue = Some(Cue::Move);
        self.settings.save_soon(0.4);
    }

    fn flip_number(&mut self, at: usize) {
        let look = &mut self.config.overlay;
        let number = match at {
            0 => &mut look.fps,
            1 => {
                // It is shown next to the frame rate, so not without it.
                let shown = look.fps && look.frame_time;
                look.fps |= !shown;
                look.frame_time = !shown;
                return;
            }
            2 => &mut look.low,
            3 => &mut look.cpu,
            4 => &mut look.gpu,
            5 => &mut look.ram,
            6 => &mut look.video_memory,
            7 => &mut look.clock,
            _ => &mut look.session,
        };
        *number = !*number;
    }

    fn overlay_changed(&mut self) {
        self.settings.overlay_changed = true;
        self.settings.save_soon(0.25);
    }
}
