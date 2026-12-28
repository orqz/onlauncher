//! The rows of the settings, with their values and texts.
use super::{Service, Settings, configured, countries};
use crate::words;
use onlauncher_core::{
    autostart::{self, watcher},
    meta, overlay, *,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    #[default]
    General,
    Comfort,
    Controller,
    Screen,
    Overlay,
    Connections,
    Prices,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Section::General,
        Section::Comfort,
        Section::Controller,
        Section::Screen,
        Section::Overlay,
        Section::Connections,
        Section::Prices,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Autostart,
    /// Copies the command for desktops that do not start programs by themselves.
    Command,
    Sounds,
    Volume,
    Motion,
    Country,
    /// Key sites on the page of prices.
    KeySites,
    Upkeep,
    Quit,
    Swap,
    Rumble,
    /// Opens the page where buttons can get another job.
    Buttons,
    Test,
    Keys,
    Clock,
    TextSize,
    Contrast,
    Saver,
    Night,
    /// Opens onlauncher from anywhere.
    Combo,
    /// The kid lock.
    Lock,
    Tone,
    Language,
    /// Opens the folder with crash reports.
    Reports,
    Start,
    Windowed,
    Monitor,
    Frames,
    Light,
    Show,
    Style,
    Corner,
    Size,
    Numbers,
    Service(Service),
    /// Shows the current game on Discord. The next ones only matter while this is on.
    Discord,
    Stores,
    Consoles,
    /// The game that is selected at home.
    ThisGame,
    Private,
    Browsing,
}

/// The state behind the rows about Discord.
#[derive(Clone, PartialEq, Debug)]
pub struct Sight {
    pub on: bool,
    /// Id and title of the game in the example.
    pub game: Option<(String, String)>,
}

/// The control at the right end of a row.
#[derive(Clone, PartialEq, Debug)]
pub enum Control {
    Nothing,
    Switch(bool),
    /// Position from 0 to 1, size of a step, and text.
    Slider(f32, f32, String),
    Style(bool),
    Corner(Corner),
    /// A long list, changed with left and right.
    List(String),
    Button(&'static str),
    Numbers([bool; 9]),
    Link(Link),
}

/// The state of a service.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    Missing,
    Checking,
    Works,
    Refused,
    /// There is a key, but it could not be checked.
    Unsure,
    /// Asks whether to change or to remove the key. The number is the answer in focus.
    Asked(usize),
}

pub const CHIPS: [&str; 9] = ["FPS", "Frame time", "1% low", "CPU", "GPU", "RAM", "Video memory", "Clock", "Session"];

/// Numbers in the first line.
pub const LINE: usize = 6;

pub const CORNERS: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];

/// Smallest and largest text of the overlay, and the size of a step.
pub(super) const SIZES: (u32, u32, u32) = (12, 60, 2);

impl Settings {
    pub fn items(&self) -> Vec<Item> {
        match self.section {
            Section::General => {
                let mut items = vec![
                    Item::Language,
                    Item::Autostart,
                    Item::Sounds,
                    Item::Volume,
                    Item::Tone,
                    Item::Start,
                    Item::Upkeep,
                    Item::Quit,
                ];
                if self.needs_command() {
                    items.insert(2, Item::Command);
                }
                items
            }
            Section::Comfort => vec![
                Item::TextSize,
                Item::Contrast,
                Item::Motion,
                Item::Clock,
                Item::Saver,
                Item::Night,
                Item::Combo,
                Item::Lock,
            ],
            Section::Controller => vec![Item::Swap, Item::Buttons, Item::Rumble, Item::Test, Item::Keys],
            Section::Screen => {
                let mut items = vec![Item::Windowed, Item::Monitor, Item::Frames, Item::Light];
                items.retain(|item| *item != Item::Monitor || self.monitors.len() > 1);
                items
            }
            Section::Overlay => vec![Item::Show, Item::Style, Item::Corner, Item::Size, Item::Numbers],
            Section::Prices => {
                vec![Item::Country, Item::Service(Service::Stores), Item::KeySites, Item::Service(Service::KeySites)]
            }
            Section::Connections => {
                let mut items = vec![Item::Service(Service::Steam), Item::Service(Service::Beat)];
                if let Some(sight) = &self.sight {
                    items.push(Item::Discord);
                    if sight.on {
                        items.extend([Item::Stores, Item::Consoles]);
                        items.extend(sight.game.is_some().then_some(Item::ThisGame));
                        items.extend([Item::Private, Item::Browsing]);
                    }
                }
                items.push(Item::Reports);
                items
            }
        }
    }

    fn needs_command(&self) -> bool {
        self.starts() && self.autostart.as_ref().is_some_and(|status| status.note.is_some())
    }

    pub fn control(&self, config: &Config, item: Item) -> Control {
        let look = &config.overlay;
        match item {
            Item::Autostart => match self.autostart.as_ref().map(|status| &status.state) {
                Some(autostart::State::Unavailable(_)) => Control::Nothing,
                _ => Control::Switch(self.starts()),
            },
            Item::Command => Control::Button("Copy"),
            Item::Sounds => Control::Switch(config.sound.on),
            Item::Volume => {
                let volume = hundredths(config.sound.volume);
                Control::Slider(volume as f32 / 100.0, 0.05, volume.to_string())
            }
            Item::Motion => Control::Switch(config.reduce_motion),
            Item::Country => Control::List(match config.country.as_deref() {
                Some(code) => countries::name(code).unwrap_or(code).to_owned(),
                None => "Automatic".into(),
            }),
            Item::KeySites => Control::Switch(!config.hide_key_sites),
            Item::Upkeep => Control::Button("Open"),
            Item::Quit | Item::Reports => Control::Nothing,
            Item::Swap => Control::Switch(config.comfort.swap),
            Item::Rumble => Control::Switch(config.comfort.rumble),
            Item::Clock => Control::List(match config.comfort.clock {
                Clock::Automatic => "Automatic".into(),
                Clock::Hours24 => "18:20".into(),
                Clock::Hours12 => "6:20 PM".into(),
            }),
            Item::Combo => match &self.combo {
                Some(watcher::State::Taken | watcher::State::Unavailable(_)) | None => Control::Nothing,
                Some(state) => Control::Switch(*state == watcher::State::On),
            },
            Item::Buttons => Control::Button("Change"),
            Item::Test => Control::Button("Try"),
            Item::Lock => Control::Button("Lock"),
            Item::Language => Control::List(match config.comfort.language {
                Language::Automatic => "Automatic".into(),
                chosen => words::name(chosen.name()),
            }),
            Item::Tone => Control::List(match config.sound.tone {
                Tone::Usual => "Usual".into(),
                Tone::Deep => "Deep".into(),
                Tone::Bright => "Bright".into(),
            }),
            Item::Keys => Control::Button("Show"),
            Item::TextSize => {
                Control::List(["Normal", "Large", "Largest"][config.comfort.text_size.min(2) as usize].into())
            }
            Item::Contrast => Control::Switch(config.comfort.contrast),
            Item::Saver => Control::List(match config.comfort.screensaver {
                0 => "Never".into(),
                minutes => format!("After {minutes} minutes"),
            }),
            Item::Night => Control::Switch(config.comfort.dim_at_night),
            Item::Start => Control::List(match config.comfort.start {
                Start::Home => "Home".into(),
                Start::Games => "All games".into(),
                Start::Deals => "Deals".into(),
            }),
            Item::Windowed => Control::Switch(config.comfort.windowed),
            Item::Monitor => Control::List(config.comfort.monitor.clone().unwrap_or_else(|| "Main monitor".into())),
            Item::Frames => Control::List(match config.comfort.frames {
                0 => "As the screen".into(),
                frames => format!("{frames} a second"),
            }),
            Item::Light => Control::Switch(config.comfort.light),
            Item::Show if self.no_overlay.is_some() => Control::Nothing,
            Item::Show => Control::Switch(look.on),
            Item::Style => Control::Style(look.detailed),
            Item::Corner => Control::Corner(look.corner),
            Item::Size => {
                let (least, most, step) = SIZES;
                let part = (look.size.clamp(least, most) - least) as f32 / (most - least) as f32;
                Control::Slider(part, step as f32 / (most - least) as f32, look.size.to_string())
            }
            Item::Numbers => {
                let look = [
                    look.fps,
                    look.fps && look.frame_time,
                    look.low,
                    look.cpu,
                    look.gpu,
                    look.ram,
                    look.video_memory,
                    look.clock,
                    look.session,
                ];
                Control::Numbers(look)
            }
            Item::Service(service) => Control::Link(self.link(config, service)),
            Item::Discord => Control::Switch(config.discord.on),
            Item::Stores => Control::List(showing(config.discord.stores).into()),
            Item::Consoles => Control::List(showing(config.discord.emulated).into()),
            Item::ThisGame => Control::List(self.chosen(config).map_or("Like the others", showing).into()),
            Item::Private => Control::List(match config.discord.private {
                Private::Nothing => "Nothing".into(),
                Private::Neutral => "\u{201c}a game\u{201d}".into(),
            }),
            Item::Browsing => Control::Switch(config.discord.browsing),
        }
    }

    /// The small text below the name of a row, and whether it reports a problem.
    pub fn words(&self, config: &Config, item: Item) -> (String, bool) {
        let fine = |words: &str| (words.to_owned(), false);
        match item {
            Item::Autostart => match self.autostart.as_ref().map(|status| (&status.state, &status.note)) {
                Some((autostart::State::Unavailable(reason), _)) => (reason.clone(), false),
                Some((autostart::State::OtherProgram(_), _)) if !self.starts() => {
                    fine("Another copy of onlauncher starts at the moment")
                }
                Some((_, Some(note))) if self.starts() => fine(note),
                _ => fine(""),
            },
            Item::Command => fine("Add it to your desktop's own startup settings"),
            Item::Motion => fine("Short fades instead of travel"),
            Item::Country => match &config.country {
                Some(_) => fine(""),
                None => {
                    let code = meta::price_country(config);
                    (format!("{}, from this computer", countries::name(&code).unwrap_or(&code)), false)
                }
            },
            Item::KeySites => fine("Prices from resellers, found by AllKeyShop"),
            Item::Swap => fine("The two buttons change places on every controller"),
            Item::Rumble => fine("A short tap when a game starts or something is wrong"),
            Item::Upkeep => fine("Covers, backups and lists"),
            Item::Language => match config.comfort.language {
                Language::Automatic => (
                    format!(
                        "{}, from this computer",
                        words::name(Language::Automatic.or_system().unwrap_or(Language::English).name())
                    ),
                    false,
                ),
                Language::English => fine(""),
                _ => fine("Not checked by native speakers yet"),
            },
            Item::Reports => fine("Made only when onlauncher crashes, and never sent. In ~/.onlauncher/reports"),
            Item::Lock => fine("Only favourites play. The PC itself stays open"),
            Item::Test => fine("Shows every button and stick you use"),
            Item::Keys => fine("F1 shows this everywhere"),
            Item::Buttons => fine("Give every button the job you like"),
            Item::Combo => match &self.combo {
                Some(watcher::State::Taken) => fine("A helper on this PC already does this"),
                Some(watcher::State::Unavailable(why)) => (why.clone(), false),
                _ => fine("Hold shoulders, triggers and PS or Xbox button"),
            },
            Item::Contrast => fine("Grey words and thin lines stand out more"),
            Item::Saver => fine("Art of your games with the time"),
            Item::Night => fine("Darker art from 10 in the evening to 7"),
            Item::Start => fine("What you see first"),
            Item::Windowed => fine("F11 does the same until you quit"),
            Item::Monitor => match &config.comfort.monitor {
                Some(name) if !self.monitors.contains(name) => fine("Not connected at the moment"),
                _ => fine(""),
            },
            Item::Frames => fine("Fewer frames use less power"),
            Item::Light => fine("Simpler art and at most 60 frames, for a slow PC"),
            Item::Show => match &self.no_overlay {
                Some(reason) => (reason.clone(), true),
                None => (format!("{} hides it", overlay::HOTKEY), false),
            },
            Item::Style if !config.overlay.detailed && on_the_right(config.overlay.corner) => {
                fine("The corners on the right always have the list")
            }
            Item::Size => fine("Needs a game restart"),
            Item::Service(service) => match &self.checks[service as usize] {
                Some(Check::Refused(problem)) if configured(config, service) => (problem.clone(), true),
                Some(Check::Unsure(problem)) if configured(config, service) => (problem.clone(), false),
                _ => fine(match service {
                    Service::Steam => "See who is online and what they play",
                    Service::Beat if configured(config, service) => "Times from IGDB",
                    Service::Beat => "Needs your own free IGDB key",
                    Service::KeySites if config.hide_key_sites => "Only used while key sites are on",
                    Service::KeySites => "The best price on key sites, from GG.deals",
                    Service::Stores => "Prices in your currency, from IsThereAnyDeal",
                }),
            },
            Item::Discord => match &self.no_discord {
                Some(problem) if config.discord.on => (problem.clone(), false),
                _ => fine("Friends see what you play"),
            },
            Item::Consoles => fine("Unknown ones without a title"),
            Item::ThisGame => (
                self.sight.iter().find_map(|sight| Some(short(&sight.game.as_ref()?.1, 26))).unwrap_or_default(),
                false,
            ),
            Item::Private => fine("Hidden, adult and own programs"),
            Item::Browsing => fine("Says that you are browsing games"),
            _ => fine(""),
        }
    }

    /// The setting for only the game in the example.
    pub(super) fn chosen(&self, config: &Config) -> Option<Showing> {
        let (id, _) = self.sight.as_ref()?.game.as_ref()?;
        config.discord.games.get(id).copied()
    }
}

pub fn title(item: Item) -> &'static str {
    match item {
        Item::Autostart => "Start with the PC",
        Item::Command => "Start command",
        Item::Sounds => "Sounds",
        Item::Volume => "Volume",
        Item::Motion => "Reduce motion",
        Item::Country => "Country for prices",
        Item::KeySites => "Key sites",
        Item::Upkeep => "Look after your library",
        Item::Quit => "Close onlauncher",
        Item::Swap => "Swap confirm and back",
        Item::Rumble => "Rumble",
        Item::Clock => "Clock",
        Item::Buttons => "Buttons",
        Item::Test => "Controller test",
        Item::Lock => "Kid lock",
        Item::Language => "Language",
        Item::Reports => "Error reports",
        Item::Tone => "Sound of the menus",
        Item::Keys => "All keys",
        Item::TextSize => "Text size",
        Item::Contrast => "High contrast",
        Item::Saver => "Screen saver",
        Item::Night => "Darker at night",
        Item::Combo => "Open with the controller",
        Item::Start => "Start with",
        Item::Windowed => "In a window",
        Item::Monitor => "Monitor",
        Item::Frames => "Frame limit",
        Item::Light => "Light mode",
        Item::Show => "Show in games",
        Item::Style => "Style",
        Item::Corner => "Corner",
        Item::Size => "Text size",
        Item::Numbers => "Numbers",
        Item::Service(Service::Steam) => "Steam friends",
        Item::Service(Service::Beat) => "How long to beat",
        Item::Service(Service::KeySites) => "Key site prices",
        Item::Service(Service::Stores) => "More stores",
        Item::Discord => "Discord status",
        Item::Stores => "Store games",
        Item::Consoles => "Console games",
        Item::ThisGame => "Only this game",
        Item::Private => "Private games",
        Item::Browsing => "While no game runs",
    }
}

fn showing(showing: Showing) -> &'static str {
    match showing {
        Showing::Everything => "Everything",
        Showing::Title => "Only the title",
        Showing::Nothing => "Nothing",
    }
}

/// Shortens a title, so that it does not push anything away.
pub fn short(words: &str, most: usize) -> String {
    if words.chars().count() <= most {
        return words.to_owned();
    }
    let start: String = words.chars().take(most - 1).collect();
    format!("{}…", start.trim_end())
}

pub fn on_the_right(corner: Corner) -> bool {
    matches!(corner, Corner::TopRight | Corner::BottomRight)
}

pub(super) fn hundredths(part: f32) -> u32 {
    // The file can contain any number.
    if part.is_finite() { (part.clamp(0.0, 1.0) * 100.0).round() as u32 } else { 0 }
}
