//! The user's own keys: which services need one, how it is typed and whether it works.
use super::{Item, Job, Link, Section, Settings, Spot};
use crate::{
    sound::Cue,
    state::{Action, App, Tab},
    writing::Blank,
};
use onlauncher_core::*;

/// A service that needs a key.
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
    pub(super) const ALL: [Service; 4] = [Service::Steam, Service::Beat, Service::KeySites, Service::Stores];

    /// The section with its row.
    pub(super) fn section(self) -> Section {
        match self {
            Service::Steam | Service::Beat => Section::Connections,
            Service::KeySites | Service::Stores => Section::Prices,
        }
    }
}

/// The focus while a key is typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    Text,
    Page,
    Paste,
    Done,
}

/// A value that is being typed. It has no `Debug`, as it may be a secret.
pub struct Field {
    pub service: Service,
    pub step: usize,
    /// The values before this one, for services that need several.
    done: Vec<String>,
    pub text: String,
    pub stop: Stop,
    pub problem: Option<&'static str>,
}

/// The texts of a field, and the page to get the value from.
pub struct Ask {
    pub title: &'static str,
    pub hint: &'static str,
    pub page: &'static str,
    /// The label of the button that opens the page.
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

/// Longer than any key or address, but short enough for a document pasted by mistake.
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

    /// The visible form of the text.
    pub fn shown(&self) -> String {
        if self.ask().secret { "•".repeat(self.text.chars().count()) } else { self.text.clone() }
    }
}

fn service_asks(service: Service) -> &'static [Ask] {
    ASKS[service as usize].1
}

pub(super) fn configured(config: &Config, service: Service) -> bool {
    let set = |value: Option<&str>| value.is_some_and(|value| !value.trim().is_empty());
    let hidden = |value: &Option<Secret>| set(value.as_ref().map(Secret::reveal));
    match service {
        Service::Steam => hidden(&config.steam_api_key) && set(config.steam_profile.as_deref()),
        Service::Beat => set(config.twitch_client_id.as_deref()) && hidden(&config.twitch_client_secret),
        Service::KeySites => hidden(&config.gg_deals_key),
        Service::Stores => hidden(&config.itad_key),
    }
}

impl Settings {
    pub(super) fn link(&self, config: &Config, service: Service) -> Link {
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

    pub(super) fn ask_again(&mut self, config: &Config, service: Service) {
        let at = service as usize;
        self.checks[at] = None;
        self.round[at] += 1;
        self.checking[at] = configured(config, service);
        if self.checking[at] {
            self.jobs.push(Job::Check(service));
        }
    }
}

impl App {
    pub(super) fn connect(&mut self, service: Service) {
        self.settings.asked = None;
        self.settings.field = Some(Field::new(service));
        self.cue = Some(Cue::Open);
    }

    pub(super) fn disconnect(&mut self, service: Service) {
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

    /// Letters go into a field and are no shortcuts.
    pub fn filling(&self) -> bool {
        self.tab == Tab::Settings && !self.menu && self.settings.field.is_some()
    }

    pub fn fill_in(&mut self, text: &str) {
        let Some(field) = &mut self.settings.field else { return };
        // Keys and addresses have no spaces, but pasted ones often end with one.
        let room = LONGEST.saturating_sub(field.text.chars().count());
        field.text.extend(text.chars().filter(|c| !c.is_whitespace() && !c.is_control()).take(room));
        field.problem = None;
        self.touch();
    }

    /// Deletes the last letter, or all of them.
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

    pub(super) fn act_field(&mut self, action: Action) {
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

    pub(super) fn pasted(&mut self, text: Option<String>) {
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

    /// Pastes the clipboard into the field.
    pub fn paste(&mut self) {
        if self.filling() || self.writing.is_some() {
            self.settings.jobs.push(Job::Paste);
        }
    }
}
