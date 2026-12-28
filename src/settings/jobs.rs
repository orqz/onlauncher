//! The only part of the settings that uses files, services or the clipboard.
use super::{Section, Service, Sight, configured};
use crate::{
    sound::Cue,
    state::{App, Tab},
    worker::{Msg, Worker},
};
use bevy::{clipboard::Clipboard, prelude::*};
use onlauncher_core::{
    autostart::{self, watcher},
    friends, meta, overlay, *,
};
use std::collections::BTreeSet;

/// Work that must not delay a frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Job {
    /// Checks whether onlauncher starts with the PC, after changing it if a value is given.
    Autostart(Option<bool>),
    /// The same for opening it with the buttons of a controller.
    Combo(Option<bool>),
    Check(Service),
    Overlay,
    Copy,
    Paste,
    /// The new key may give access to more games.
    Rescan,
    /// Looks for broken entries.
    Broken,
    /// Checks whether Discord is available.
    Discord,
}

/// Results of the jobs.
pub enum News {
    Autostart(autostart::Status, Option<String>),
    Combo(watcher::State, Option<String>),
    /// The number tells an answer about an older key from one about the current key.
    Checked(Service, u32, Check),
    /// Why this computer can't show the overlay, if it can't.
    Overlay(Option<String>),
    Applied(Option<String>),
    Broken(Vec<library::care::Broken>),
    /// Why nothing is shown on Discord right now, if that is so.
    Discord(Option<String>),
    /// What friends see of a game, with the number of the request.
    Seen(u32, Option<friends::Shown>),
}

/// The game and the settings of a request to [`friends::discord_preview`].
pub(super) type Question = (String, Discord, BTreeSet<String>);

impl App {
    /// Updates the rows about Discord for the current settings and game.
    pub(super) fn look_at_discord(&mut self) {
        let sight = friends::discord_ready(&self.config).then(|| Sight {
            on: self.config.discord.on,
            game: self.home_game().map(|game| (game.id.clone(), game.title.clone())),
        });
        if self.settings.sight != sight {
            self.settings.sight = sight;
        }
    }

    /// The game to look up, if something changed since the last time.
    pub(super) fn question(&mut self) -> Option<(u32, Game)> {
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

    pub fn receive_settings(&mut self, news: News) {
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
            News::Overlay(problem) => settings.no_overlay = problem,
            News::Discord(problem) => settings.no_discord = problem,
            News::Seen(question, shown) if question == settings.questions => {
                settings.answer = settings.asking.as_ref().map(|(id, ..)| (id.clone(), shown));
            }
            News::Checked(..) | News::Seen(..) => {}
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

/// Runs the requested jobs.
pub fn update(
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
            // Only the answer to the change counts, not one from before it.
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
