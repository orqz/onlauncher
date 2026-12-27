//! What the settings do and where the focus is in them. No drawing here.
use crate::{
    sheet::Page,
    sound::Cue,
    state::{Action, App, Tab},
    words,
    worker::{Msg, Worker},
    writing::Blank,
};
use bevy::{clipboard::Clipboard, prelude::*};
use onlauncher_core::{
    autostart::{self, watcher},
    friends, meta, overlay, *,
};
use std::collections::BTreeSet;

#[path = "settings/countries.rs"]
mod countries;
#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;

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

/// Something that needs a key of the user's own.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Service {
    Steam,
    Beat,
    /// Prices on key sites.
    KeySites,
    /// Prices in more stores.
    Stores,
}

impl Service {
    const ALL: [Service; 4] = [Service::Steam, Service::Beat, Service::KeySites, Service::Stores];

    /// Where its row is.
    fn section(self) -> Section {
        match self {
            Service::Steam | Service::Beat => Section::Connections,
            Service::KeySites | Service::Stores => Section::Prices,
        }
    }
}

/// A row in the panel.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Autostart,
    /// Copies what a desktop needs that does not start programs by itself.
    Command,
    Sounds,
    Volume,
    Motion,
    Country,
    /// Key sites on the page of prices.
    KeySites,
    /// Backups, broken entries and the like.
    Upkeep,
    Quit,
    Swap,
    Rumble,
    /// Leads to a page where every button can get another job.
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
    /// Where the files about crashes are.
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
    /// Shows on Discord what is played. The next ones only matter while this is on.
    Discord,
    Stores,
    Consoles,
    /// The game that is selected at home.
    ThisGame,
    Private,
    Browsing,
}

/// What the rows about Discord depend on.
#[derive(Clone, PartialEq, Debug)]
pub struct Sight {
    pub on: bool,
    /// Id and title of the game to show an example of.
    pub game: Option<(String, String)>,
}

/// What stands at the right end of a row.
#[derive(Clone, PartialEq, Debug)]
pub enum Control {
    Nothing,
    Switch(bool),
    /// How far along it is from 0 to 1, how much one step is, and what it says.
    Slider(f32, f32, String),
    Style(bool),
    Corner(Corner),
    /// Goes through a long list with left and right.
    List(String),
    Button(&'static str),
    Numbers([bool; 9]),
    Link(Link),
}

/// How a service is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    Missing,
    Checking,
    Works,
    Refused,
    /// There is a key, but nobody could say whether it works.
    Unsure,
    /// Asks whether to change or to remove the key. The number says which of the two is in focus.
    Asked(usize),
}

/// What can be clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Section(Section),
    Row(Item),
    /// One of several things in a row.
    Part(Item, usize),
    /// A slider, in hundredths of its length.
    Slide(Item, u32),
    Stop(Stop),
}

/// Where the focus is while a key is being typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    Text,
    Page,
    Paste,
    Done,
}

/// One value that is being typed. It has no `Debug`, as it may be a secret.
pub struct Field {
    pub service: Service,
    pub step: usize,
    /// The values before this one.
    done: Vec<String>,
    pub text: String,
    pub stop: Stop,
    pub problem: Option<&'static str>,
}

/// What a field asks for, and where to get it.
pub struct Ask {
    pub title: &'static str,
    pub hint: &'static str,
    pub page: &'static str,
    /// The words on the button that opens the page.
    pub open: &'static str,
    pub secret: bool,
}

const ASKS: [(Service, &[Ask]); 4] = [
    (
        Service::Steam,
        &[
            Ask {
                title: "Steam Web API key",
                hint: "Steam gives it to you for free. Any name will do where it asks for a domain.",
                page: "https://steamcommunity.com/dev/apikey",
                open: "Get the key",
                secret: true,
            },
            Ask {
                title: "Your Steam profile",
                hint: "The address of your profile page or your Steam ID. Your friends list has to be public.",
                page: "https://steamcommunity.com/my",
                open: "Open my profile",
                secret: false,
            },
        ],
    ),
    (
        Service::Beat,
        &[
            Ask {
                title: "Twitch client ID",
                hint: "Times come from IGDB, which belongs to Twitch. Register an application there, of the type \
                   Confidential, with http://localhost as its address.",
                page: "https://dev.twitch.tv/console/apps",
                open: "Get the ID",
                secret: false,
            },
            Ask {
                title: "Twitch client secret",
                hint: "On the same page, choose Manage and then New Secret.",
                page: "https://dev.twitch.tv/console/apps",
                open: "Get the secret",
                secret: true,
            },
        ],
    ),
    (
        Service::KeySites,
        &[Ask {
            title: "GG.deals key",
            hint: "Free with an account there. It adds the best price on key sites, next to the one from official stores.",
            page: "https://gg.deals/api/",
            open: "Get the key",
            secret: true,
        }],
    ),
    (
        Service::Stores,
        &[Ask {
            title: "IsThereAnyDeal key",
            hint: "Free with an account there: register an app and copy its API key. It adds more stores in your own \
               currency, and the lowest price ever.",
            page: "https://isthereanydeal.com/apps/my/",
            open: "Get the key",
            secret: true,
        }],
    ),
];

/// Longer than any key or address, shorter than a document pasted by mistake.
const LONGEST: usize = 200;

impl Field {
    pub fn new(service: Service) -> Self {
        Self { service, step: 0, done: vec![], text: String::new(), stop: Stop::Text, problem: None }
    }

    pub fn ask(&self) -> &'static Ask {
        &service_asks(self.service)[self.step]
    }

    pub fn steps(&self) -> usize {
        service_asks(self.service).len()
    }

    pub fn last(&self) -> bool {
        self.step + 1 == self.steps()
    }

    /// What may be shown of the text.
    pub fn shown(&self) -> String {
        if self.ask().secret { "•".repeat(self.text.chars().count()) } else { self.text.clone() }
    }
}

fn service_asks(service: Service) -> &'static [Ask] {
    ASKS[service as usize].1
}

/// Work that must not hold up a frame.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Job {
    /// Finds out whether onlauncher starts with the PC, after changing it if a value is given.
    Autostart(Option<bool>),
    /// The same for opening it with the buttons of a controller.
    Combo(Option<bool>),
    Check(Service),
    Overlay,
    Copy,
    Paste,
    /// The new key may know of more games.
    Rescan,
    /// Looks for entries that lead nowhere.
    Broken,
    /// Finds out whether Discord is there to show anything.
    Discord,
}

/// What came of it.
pub enum News {
    Autostart(autostart::Status, Option<String>),
    Combo(watcher::State, Option<String>),
    /// The number tells an answer about an older key from one about the current key.
    Checked(Service, u32, Check),
    /// Why this computer can't show the overlay, if it can't.
    Overlay(Option<String>),
    Applied(Option<String>),
    Broken(Vec<library::care::Broken>),
    /// Why nothing shows on Discord right now, if so.
    Discord(Option<String>),
    /// What friends see of a game, and the question this answers.
    Seen(u32, Option<friends::Shown>),
}

/// The game and the settings that an answer from [`friends::discord_preview`] is about.
type Question = (String, Discord, BTreeSet<String>);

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
    /// What was asked for and is not done yet.
    starting: Option<bool>,
    checks: [Option<Check>; 4],
    checking: [bool; 4],
    /// Goes up with every new key.
    round: [u32; 4],
    /// None while there is no Discord application to show anything through. Then there are no rows about it either.
    pub sight: Option<Sight>,
    /// Why nothing shows on Discord right now.
    no_discord: Option<String>,
    asking: Option<Question>,
    /// Goes up with every new question.
    questions: u32,
    /// The last answer, and the id of its game.
    answer: Option<(String, Option<friends::Shown>)>,
    /// Why the overlay can't work here.
    pub no_overlay: Option<String>,
    jobs: Vec<Job>,
    /// Seconds until the settings are written, so that a held slider does not write them on every step.
    unsaved: Option<f32>,
    overlay_changed: bool,
    applying: bool,
    combo: Option<watcher::State>,
    /// Names of the monitors that are connected.
    pub monitors: Vec<String>,
    /// Pressed without a pointer, so that it can give way.
    pub tap: bool,
}

/// Everything that a press can change here, to tell what it did.
pub type Focus = (Section, bool, Item, usize, Option<usize>, Option<(usize, Stop)>);

pub const CHIPS: [&str; 9] = ["FPS", "Frame time", "1% low", "CPU", "GPU", "RAM", "Video memory", "Clock", "Session"];
/// How many of them are in the first line.
pub const LINE: usize = 6;
pub const CORNERS: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
/// Smallest and largest text of the overlay, and one step.
const SIZES: (u32, u32, u32) = (12, 60, 2);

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

    /// The row in focus. It may have gone since it was chosen.
    pub fn item(&self) -> Item {
        let items = self.items();
        self.item.filter(|item| items.contains(item)).unwrap_or(items[0])
    }

    /// What friends see of this game. None while that is being found out.
    pub fn seen(&self, id: &str) -> Option<&Option<friends::Shown>> {
        self.answer.as_ref().filter(|(about, _)| about == id).map(|(_, shown)| shown)
    }

    pub fn focus(&self) -> Focus {
        let field = self.field.as_ref().map(|field| (field.step, field.stop));
        (self.section, self.inside, self.item(), self.chip, self.asked, field)
    }

    fn needs_command(&self) -> bool {
        self.starts() && self.autostart.as_ref().is_some_and(|status| status.note.is_some())
    }

    fn starts(&self) -> bool {
        let known = self.autostart.as_ref().is_some_and(|status| status.state == autostart::State::On);
        self.starting.unwrap_or(known)
    }

    /// Leaves the panel, and forgets what was being typed.
    pub fn leave(&mut self) {
        (self.inside, self.asked, self.field) = (false, None, None);
    }

    pub fn save_soon(&mut self, seconds: f32) {
        self.unsaved = Some(seconds);
    }

    /// Whether a change still waits to be saved. The caller saves it.
    pub fn take_unsaved(&mut self) -> bool {
        self.unsaved.take().is_some()
    }

    fn link(&self, config: &Config, service: Service) -> Link {
        if !configured(config, service) {
            return Link::Missing;
        }
        if let Some(at) = self.asked.filter(|_| self.item() == Item::Service(service)) {
            return Link::Asked(at);
        }
        match &self.checks[service as usize] {
            None => Link::Checking,
            Some(Check::Works) => Link::Works,
            Some(Check::Refused(_)) => Link::Refused,
            Some(Check::Unsure(_)) => Link::Unsure,
        }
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

    /// The small words below the name of a row, and whether they are about something wrong.
    pub fn words(&self, config: &Config, item: Item) -> (String, bool) {
        let fine = |words: &str| (words.to_owned(), false);
        match item {
            Item::Autostart => match self.autostart.as_ref().map(|status| (&status.state, &status.note)) {
                Some((autostart::State::Unavailable(reason), _)) => (reason.clone(), false),
                Some((autostart::State::OtherProgram(_), _)) if !self.starts() => {
                    fine("Another copy of onlauncher starts at the moment")
                }
                // The rest of the note is the command, which has a row of its own.
                Some((_, Some(note))) if self.starts() => {
                    let first = note.split_once(". ").map_or(note.as_str(), |(first, _)| first);
                    (first.trim_end_matches('.').to_owned(), false)
                }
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
            Item::KeySites => fine("Resellers, always apart from official stores"),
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

    /// What was chosen for only the game of the example.
    fn chosen(&self, config: &Config) -> Option<Showing> {
        let (id, _) = self.sight.as_ref()?.game.as_ref()?;
        config.discord.games.get(id).copied()
    }

    fn ask_again(&mut self, config: &Config, service: Service) {
        let at = service as usize;
        self.checks[at] = None;
        self.round[at] += 1;
        self.checking[at] = configured(config, service);
        if self.checking[at] {
            self.jobs.push(Job::Check(service));
        }
    }
}

/// Goes to the next of all, or the one before it, and around at the ends.
fn turn<T: Clone + PartialEq>(now: &mut T, all: &[T], on: bool) {
    let at = all.iter().position(|one| one == now).unwrap_or(0);
    *now = all[(at + if on { 1 } else { all.len() - 1 }) % all.len()].clone();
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

/// The next one in a list that goes round.
/// So that a long title does not push anything away.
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

fn hundredths(part: f32) -> u32 {
    // Someone may have written anything into the file.
    if part.is_finite() { (part.clamp(0.0, 1.0) * 100.0).round() as u32 } else { 0 }
}

fn configured(config: &Config, service: Service) -> bool {
    let set = |value: Option<&str>| value.is_some_and(|value| !value.trim().is_empty());
    let hidden = |value: &Option<Secret>| set(value.as_ref().map(Secret::reveal));
    match service {
        Service::Steam => hidden(&config.steam_api_key) && set(config.steam_profile.as_deref()),
        Service::Beat => set(config.twitch_client_id.as_deref()) && hidden(&config.twitch_client_secret),
        Service::KeySites => hidden(&config.gg_deals_key),
        Service::Stores => hidden(&config.itad_key),
    }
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
            // Numbers are entered from above, at their first line.
            settings.chip = 0;
        }
    }

    /// Moves between the numbers. False when there is none that way.
    fn move_chip(&mut self, action: Action) -> bool {
        let at = self.settings.chip;
        let next = match action {
            Action::Left if !at.is_multiple_of(LINE) => at - 1,
            Action::Right if at + 1 != LINE && at + 1 < CHIPS.len() => at + 1,
            Action::Up if at >= LINE => at - LINE,
            Action::Down if at < LINE => (at + LINE).min(CHIPS.len() - 1),
            // At the right end nothing happens, while going left leaves the panel.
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

    /// Changes a setting from outside of the settings.
    pub fn flip(&mut self, item: Item, on: bool) {
        match self.settings.control(&self.config, item) {
            Control::List(_) => self.step_list(item, on),
            _ => self.press(item),
        }
    }

    /// What A does on most rows.
    fn press(&mut self, item: Item) {
        match item {
            Item::Autostart => {
                let gone = matches!(self.settings.control(&self.config, item), Control::Nothing);
                // One at a time, or an older answer would win.
                if gone || self.settings.starting.is_some() || self.settings.autostart.is_none() {
                    return;
                }
                let on = !self.settings.starts();
                self.settings.starting = Some(on);
                self.settings.jobs.push(Job::Autostart(Some(on)));
                self.cue = Some(Cue::Toggle);
            }
            Item::Command => self.settings.jobs.push(Job::Copy),
            Item::Sounds => {
                self.config.sound.on = !self.config.sound.on;
                self.cue = Some(Cue::Toggle);
                self.settings.save_soon(0.0);
            }
            Item::Motion => {
                self.config.reduce_motion = !self.config.reduce_motion;
                self.cue = Some(Cue::Toggle);
                self.settings.save_soon(0.0);
            }
            Item::KeySites => {
                self.config.hide_key_sites = !self.config.hide_key_sites;
                self.cue = Some(Cue::Toggle);
                self.settings.save_soon(0.0);
            }
            Item::Swap | Item::Rumble | Item::Contrast | Item::Night | Item::Windowed | Item::Light => {
                let comfort = &mut self.config.comfort;
                let switch = match item {
                    Item::Swap => &mut comfort.swap,
                    Item::Rumble => &mut comfort.rumble,
                    Item::Contrast => &mut comfort.contrast,
                    Item::Night => &mut comfort.dim_at_night,
                    Item::Windowed => &mut comfort.windowed,
                    _ => &mut comfort.light,
                };
                *switch = !*switch;
                self.cue = Some(Cue::Toggle);
                self.settings.save_soon(0.0);
            }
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
            Item::Discord | Item::Browsing => {
                let discord = &mut self.config.discord;
                let switch = if item == Item::Discord { &mut discord.on } else { &mut discord.browsing };
                *switch = !*switch;
                if item == Item::Discord && *switch {
                    self.settings.jobs.push(Job::Discord);
                }
                self.look_at_discord();
                self.cue = Some(Cue::Toggle);
                self.settings.save_soon(0.0);
            }
            Item::Stores | Item::Consoles | Item::ThisGame | Item::Private => self.step_list(item, true),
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

    /// Brings the rows about Discord in line with the settings and the selected game.
    fn look_at_discord(&mut self) {
        let sight = friends::discord_ready(&self.config).then(|| Sight {
            on: self.config.discord.on,
            game: self.home_game().map(|game| (game.id.clone(), game.title.clone())),
        });
        if self.settings.sight != sight {
            self.settings.sight = sight;
        }
    }

    /// The game to find out about, if something changed since the last time.
    fn question(&mut self) -> Option<(u32, Game)> {
        let (id, _) = self.settings.sight.as_ref().filter(|sight| sight.on)?.game.as_ref()?;
        let config = &self.config;
        let same = |(about, discord, hidden): &Question| {
            about == id && *discord == config.discord && *hidden == config.library.hidden
        };
        if self.settings.asking.as_ref().is_some_and(same) {
            return None;
        }
        let game = self.games.iter().find(|game| game.id == *id)?.clone();
        self.settings.asking = Some((game.id.clone(), config.discord.clone(), config.library.hidden.clone()));
        self.settings.questions += 1;
        Some((self.settings.questions, game))
    }

    fn step_country(&mut self, on: bool) {
        let next = countries::next(self.config.country.as_deref(), on);
        if next == self.config.country {
            return;
        }
        self.config.country = next;
        // Prices are in the money of the old country.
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

    // ---- Keys ----

    fn connect(&mut self, service: Service) {
        self.settings.asked = None;
        self.settings.field = Some(Field::new(service));
        self.cue = Some(Cue::Open);
    }

    fn disconnect(&mut self, service: Service) {
        self.settings.asked = None;
        self.store(service, [None, None]);
        self.cue = Some(Cue::Toggle);
    }

    fn store(&mut self, service: Service, [first, second]: [Option<String>; 2]) {
        let config = &mut self.config;
        match service {
            Service::Steam => (config.steam_api_key, config.steam_profile) = (first.map(Secret::new), second),
            Service::Beat => {
                (config.twitch_client_id, config.twitch_client_secret) = (first, second.map(Secret::new));
                self.beat.clear();
            }
            Service::KeySites => config.gg_deals_key = first.map(Secret::new),
            Service::Stores => config.itad_key = first.map(Secret::new),
        }
        self.settings.save_soon(0.0);
        self.settings.ask_again(&self.config, service);
        if service == Service::Steam {
            self.settings.jobs.push(Job::Rescan);
        }
    }

    /// Letters go into a field, so they are no shortcuts.
    pub fn filling(&self) -> bool {
        self.tab == Tab::Settings && !self.menu && self.settings.field.is_some()
    }

    pub fn fill_in(&mut self, text: &str) {
        let Some(field) = &mut self.settings.field else { return };
        // No key or address has a space in it, but pasted ones often end with one.
        let room = LONGEST.saturating_sub(field.text.chars().count());
        field.text.extend(text.chars().filter(|c| !c.is_whitespace() && !c.is_control()).take(room));
        field.problem = None;
        self.touch();
    }

    /// Takes away the last letter, or all of them.
    pub fn wipe(&mut self, all: bool) {
        let Some(field) = &mut self.settings.field else { return };
        if all {
            field.text.clear()
        } else {
            _ = field.text.pop()
        }
        field.problem = None;
        self.touch();
    }

    fn act_field(&mut self, action: Action) {
        let Some(field) = &mut self.settings.field else { return };
        match action {
            Action::Back if field.step == 0 => self.settings.field = None,
            Action::Back => {
                field.step -= 1;
                field.text = field.done.pop().unwrap_or_default();
                (field.stop, field.problem) = (Stop::Text, None);
            }
            Action::Up => field.stop = Stop::Text,
            Action::Down if field.stop == Stop::Text => {
                field.stop = if field.text.is_empty() { Stop::Page } else { Stop::Done };
            }
            Action::Left => {
                field.stop = match field.stop {
                    Stop::Done => Stop::Paste,
                    Stop::Paste => Stop::Page,
                    stop => stop,
                }
            }
            Action::Right => {
                field.stop = match field.stop {
                    Stop::Page => Stop::Paste,
                    Stop::Paste => Stop::Done,
                    stop => stop,
                }
            }
            Action::Set(Spot::Stop(stop)) => {
                field.stop = stop;
                if stop != Stop::Text {
                    self.press_stop(stop);
                }
            }
            Action::Accept => {
                let stop = field.stop;
                self.press_stop(stop);
            }
            _ => {}
        }
    }

    fn press_stop(&mut self, stop: Stop) {
        let by_hand = self.gamepad;
        let Some(field) = &mut self.settings.field else { return };
        match stop {
            Stop::Page => {
                let page = field.ask().page;
                field.stop = Stop::Paste;
                self.open_url(page);
            }
            Stop::Paste => self.paste(),
            Stop::Text if by_hand => {
                let ask = field.ask();
                let blank =
                    Blank { text: field.text.clone(), longest: LONGEST, secret: ask.secret, ..Blank::new(ask.title) };
                self.write_text(blank, |app, text| {
                    app.wipe(true);
                    app.fill_in(&text);
                    if let Some(field) = app.settings.field.as_mut().filter(|field| !field.text.is_empty()) {
                        field.stop = Stop::Done;
                    }
                });
            }
            Stop::Text | Stop::Done if field.text.is_empty() => {
                field.problem = Some("Type or paste it first");
                self.cue = Some(Cue::Error);
            }
            Stop::Text | Stop::Done if !field.last() => {
                field.done.push(std::mem::take(&mut field.text));
                field.step += 1;
                (field.stop, field.problem) = (Stop::Text, None);
                self.cue = Some(Cue::Open);
            }
            Stop::Text | Stop::Done => {
                let Some(mut field) = self.settings.field.take() else { return };
                field.done.push(field.text);
                let mut values = field.done.into_iter();
                self.store(field.service, [values.next(), values.next()]);
                self.cue = Some(Cue::Choose);
            }
        }
    }

    fn pasted(&mut self, text: Option<String>) {
        if self.writing.is_some() {
            return self.write_in(&text.unwrap_or_default());
        }
        match text.filter(|text| !text.trim().is_empty()) {
            Some(text) => {
                self.fill_in(&text);
                if let Some(field) = &mut self.settings.field {
                    field.stop = Stop::Done;
                }
                self.cue = Some(Cue::Choose);
            }
            None => {
                if let Some(field) = &mut self.settings.field {
                    field.problem = Some("There is nothing to paste. Copy it first.");
                }
                self.cue = Some(Cue::Error);
                self.touch();
            }
        }
    }

    /// Puts what is on the clipboard into the field.
    pub fn paste(&mut self) {
        if self.filling() || self.writing.is_some() {
            self.settings.jobs.push(Job::Paste);
        }
    }

    pub fn hear(&mut self, news: News) {
        let settings = &mut self.settings;
        match news {
            News::Autostart(status, problem) => {
                settings.autostart = Some(status);
                settings.starting = None;
                if let Some(problem) = problem {
                    self.fail(problem);
                }
            }
            News::Checked(service, round, check) if settings.round[service as usize] == round => {
                if self.tab == Tab::Settings && matches!(check, Check::Refused(_)) {
                    self.cue = Some(Cue::Error);
                }
                self.settings.checking[service as usize] = false;
                self.settings.checks[service as usize] = Some(check);
            }
            News::Combo(state, problem) => {
                settings.combo = Some(state);
                if let Some(problem) = problem {
                    self.fail(problem);
                }
            }
            News::Checked(..) => {}
            News::Overlay(problem) => settings.no_overlay = problem,
            News::Discord(problem) => settings.no_discord = problem,
            News::Seen(question, shown) if question == settings.questions => {
                settings.answer = settings.asking.as_ref().map(|(id, ..)| (id.clone(), shown));
            }
            News::Seen(..) => {}
            News::Broken(broken) => self.offer_broken(broken),
            News::Applied(problem) => {
                settings.applying = false;
                if let Some(problem) = problem {
                    self.fail(format!("The overlay settings could not be written: {problem}"));
                }
            }
        }
    }
}

/// For screenshots: made-up answers, so that nothing is asked and nothing on this computer changes.
#[cfg(any(debug_assertions, feature = "measure"))]
impl App {
    pub fn pretend(&mut self, what: &str) {
        if what == "startup" {
            let note = "Hyprland does not seem to run startup entries by itself. If so, add a command.".to_owned();
            return self
                .hear(News::Autostart(autostart::Status { state: autostart::State::On, note: Some(note) }, None));
        }
        if let Some(what) = what.strip_prefix("discord") {
            // Test copies have no way to a real Discord, whatever is set here.
            self.config.discord_app_id = Some("1".into());
            self.settings.no_discord = (what == "-closed").then(|| "Discord is not open right now".into());
            return self.touch();
        }
        let check = match what {
            "works" => Check::Works,
            "refused" => Check::Refused("Twitch does not know this client ID and secret.".into()),
            _ => Check::Unsure("Twitch could not be reached. You may be offline.".into()),
        };
        self.config.twitch_client_id = Some("made-up".into());
        self.config.twitch_client_secret = Some(Secret::new("made-up"));
        self.settings.checks[Service::Beat as usize] = Some(check);
        self.touch();
    }
}

/// Does the work that a press asked for. The only part of the settings that touches files, services or the clipboard.
pub fn tend(
    time: Res<Time>,
    worker: Res<Worker>,
    mut app: ResMut<App>,
    mut clipboard: Option<ResMut<Clipboard>>,
    mut open: Local<bool>,
    mut looked: Local<Option<Section>>,
) {
    let app = &mut *app;
    let here = app.tab == Tab::Settings;
    if here && !std::mem::replace(&mut *open, here) {
        // Both may have changed since the last visit.
        app.settings.jobs.extend([Job::Autostart(None), Job::Combo(None), Job::Overlay]);
    }
    *open = here;
    let section = here.then_some(app.settings.section);
    if std::mem::replace(&mut *looked, section) != section {
        for service in Service::ALL.into_iter().filter(|service| section == Some(service.section())) {
            let known = matches!(app.settings.checks[service as usize], Some(Check::Works | Check::Refused(_)));
            if !known && !app.settings.checking[service as usize] && configured(&app.config, service) {
                app.settings.ask_again(&app.config, service);
            }
        }
        if section == Some(Section::Connections) && app.config.discord.on && friends::discord_ready(&app.config) {
            app.settings.jobs.push(Job::Discord);
        }
    }
    if section == Some(Section::Connections) {
        app.look_at_discord();
        if let Some((number, game)) = app.question() {
            let config = app.config.clone();
            worker.run(move || Msg::Settings(News::Seen(number, friends::discord_preview(&config, &game))));
        }
    }
    if let Some(left) = &mut app.settings.unsaved {
        *left -= time.delta_secs();
        if *left <= 0.0 || app.quit {
            app.settings.unsaved = None;
            app.save();
        }
    }
    if app.settings.unsaved.is_none() && app.settings.overlay_changed && !app.settings.applying {
        (app.settings.overlay_changed, app.settings.applying) = (false, true);
        let config = app.config.clone();
        worker.run(move || Msg::Settings(News::Applied(overlay::apply(&config).err().map(|e| e.to_string()))));
    }
    for job in std::mem::take(&mut app.settings.jobs) {
        match job {
            // The answer to a change that is under way counts, not one from before it.
            Job::Autostart(None) if app.settings.starting.is_some() => {}
            Job::Autostart(change) => worker.run(move || {
                let problem = change.and_then(|on| autostart::set(on).err()).map(|error| error.to_string());
                Msg::Settings(News::Autostart(autostart::status(), problem))
            }),
            Job::Combo(change) => worker.run(move || {
                let problem = change.and_then(|on| watcher::set(on).err()).map(|error| error.to_string());
                Msg::Settings(News::Combo(watcher::state(), problem))
            }),
            Job::Overlay => worker.run(|| Msg::Settings(News::Overlay(overlay::available().err()))),
            Job::Check(service) => {
                let (config, round) = (app.config.clone(), app.settings.round[service as usize]);
                worker.run(move || {
                    let check = match service {
                        Service::Steam => friends::check_steam(&config),
                        Service::Beat => meta::check_beat(&config),
                        Service::KeySites => meta::deals::check_gg_deals(&config),
                        Service::Stores => meta::deals::check_itad(&config),
                    };
                    Msg::Settings(News::Checked(service, round, check))
                });
            }
            Job::Discord => {
                let config = app.config.clone();
                worker.run(move || {
                    Msg::Settings(News::Discord(match friends::check_discord(&config) {
                        Check::Works => None,
                        Check::Refused(problem) | Check::Unsure(problem) => {
                            Some(problem.trim_end_matches('.').to_owned())
                        }
                    }))
                });
            }
            Job::Rescan => app.rescan(&worker),
            Job::Broken => {
                let (config, installed) = (app.config.clone(), app.stock.installed.clone());
                worker.run(move || Msg::Settings(News::Broken(library::care::broken(&installed, &config))));
            }
            Job::Copy => {
                let copied = autostart::command()
                    .zip(clipboard.as_mut())
                    .is_some_and(|(command, clipboard)| clipboard.set_text(command).is_ok());
                if copied {
                    app.cue = Some(Cue::Choose);
                    app.say("Copied");
                } else {
                    app.fail("It could not be copied");
                }
            }
            Job::Paste => {
                let text = clipboard.as_mut().and_then(|clipboard| clipboard.fetch_text().poll_result()?.ok());
                app.pasted(text);
            }
        }
    }
}
