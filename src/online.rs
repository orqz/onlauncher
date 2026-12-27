//! Connects what comes from other places to the interface: friends, sharper art, and the game shown on Discord.
//! The work is done on threads in `onlauncher_core`; here it is only picked up.
use crate::{
    art::Art,
    aside::{Phase, Trip},
    friends::{self, Friends, Playing, Status},
    state::{App, Tab},
    worker::{Msg, Worker},
};
use bevy::{platform::collections::HashMap, prelude::*};
use onlauncher_core::{
    Config, Discord,
    friends::{RichPresence, Status as Seen, Update, Watcher},
    meta::{self, SharpArt, Sharpener},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

/// Seconds the selection rests before sharper art is fetched.
const REST: f32 = 0.35;

#[derive(Resource, Default)]
pub struct Online {
    watcher: Option<Watcher>,
    presence: Option<RichPresence>,
    sharpener: Option<Sharpener>,
    /// The settings that the watcher and Discord were started with.
    settings: Option<Settings>,
    update: Update,
    /// Art of games that friends play and this library does not have. Empty while it is fetched.
    art: HashMap<u32, SharpArt>,
    /// The friends have been heard of at least once since they were connected.
    heard: bool,
    /// The game that art was last fetched for.
    sharp_for: Option<String>,
    /// Id of the running game that Discord was told about, and when it started in Unix seconds.
    shown: Option<(String, u64)>,
    focused: bool,
}

struct Settings {
    key: Option<String>,
    profile: Option<String>,
    links: BTreeMap<String, String>,
    discord: (Option<String>, Discord),
    /// Games hidden in the library are hidden on Discord too.
    hidden: BTreeSet<String>,
}

impl Settings {
    fn of(config: &Config) -> Self {
        Self {
            key: config.steam_api_key.as_ref().map(|key| key.reveal().to_owned()),
            profile: config.steam_profile.clone(),
            links: config.friend_links.clone(),
            discord: (config.discord_app_id.clone(), config.discord.clone()),
            hidden: config.library.hidden.clone(),
        }
    }

    fn fit(&self, config: &Config) -> bool {
        self.key.as_deref() == config.steam_api_key.as_ref().map(|key| key.reveal())
            && self.profile == config.steam_profile
            && self.links == config.friend_links
            && self.discord.0 == config.discord_app_id
            && self.discord.1 == config.discord
            && self.hidden == config.library.hidden
    }
}

impl Online {
    pub fn art(&mut self, appid: u32, art: SharpArt, friends: &mut Friends, app: &App) {
        self.art.insert(appid, art);
        *friends = self.people(app);
    }

    fn people(&self, app: &App) -> Friends {
        let list = self.update.friends.iter().map(|friend| friends::Friend {
            id: friend.id.clone(),
            name: friend.name.clone(),
            avatar: friend.avatar.clone(),
            status: match friend.status {
                Seen::Online => Status::Online,
                Seen::Away => Status::Away,
                Seen::Busy => Status::Busy,
                Seen::Offline => Status::Offline,
            },
            playing: friend.playing.as_ref().map(|playing| {
                let own = app
                    .games
                    .iter()
                    .find(|game| playing.steam_appid.is_some() && game.steam_appid == playing.steam_appid);
                let art = playing.steam_appid.and_then(|id| self.art.get(&id));
                Playing {
                    title: playing.title.clone(),
                    cover: own.and_then(|game| app.cover(game)).or_else(|| art?.cover.clone()),
                    hero: own.and_then(|game| app.hero(game)).or_else(|| art?.hero.clone()),
                    game: own.map(|game| game.id.clone()),
                    steam_appid: playing.steam_appid,
                }
            }),
            profile: friend.accounts.iter().find_map(|account| {
                let id = account.strip_prefix("steam:")?;
                Some(format!("https://steamcommunity.com/profiles/{id}"))
            }),
        });
        Friends {
            connected: self.watcher.is_some(),
            loading: self.watcher.is_some() && !self.heard,
            list: list.collect(),
            problem: self.update.problem.clone(),
        }
    }
}

/// The places around the selection, in the order they are likely to be seen.
fn nearby(at: usize) -> impl Iterator<Item = usize> {
    [Some(at), Some(at + 1), at.checked_sub(1), Some(at + 2), at.checked_sub(2), Some(at + 3)].into_iter().flatten()
}

fn broken(sharp: &SharpArt, art: &Art) -> bool {
    [&sharp.cover, &sharp.hero, &sharp.logo].into_iter().flatten().any(|path| art.failed(path))
}

/// Leaves out what can't be shown even after it was fetched again, so nobody asks for it forever.
fn usable(mut sharp: SharpArt, art: &mut Art) -> SharpArt {
    for path in [&mut sharp.cover, &mut sharp.hero, &mut sharp.logo] {
        path.take_if(|path| !art.renew(path));
    }
    sharp
}

pub fn update(
    trip: Res<Trip>,
    window: Option<Single<&Window>>,
    worker: Res<Worker>,
    mut art: ResMut<Art>,
    mut app: ResMut<App>,
    mut friends: ResMut<Friends>,
    mut online: ResMut<Online>,
) {
    let online = &mut *online;
    let focused = window.is_some_and(|window| window.focused);
    let mut reconnected = false;
    if !online.settings.as_ref().is_some_and(|settings| settings.fit(&app.config)) {
        let was_connected = online.watcher.is_some();
        online.settings = Some(Settings::of(&app.config));
        reconnected = true;
        online.presence = RichPresence::new(&app.config);
        online.watcher = Watcher::new(&app.config);
        online.update = default();
        online.heard = false;
        if was_connected || online.watcher.is_some() {
            *friends = online.people(&app);
        }
    }
    if !std::mem::replace(&mut online.focused, focused) && focused && app.stores.installing && app.playing.is_none() {
        app.rescan(&worker);
    }
    // A running game has the focus, so nothing is asked while somebody plays.
    if let Some(watcher) = &online.watcher {
        watcher.set_active(focused);
        if let Some(update) = watcher.take() {
            online.update = update;
            online.heard = true;
            for id in online.update.friends.iter().filter_map(|friend| friend.playing.as_ref()?.steam_appid) {
                let own = app.games.iter().any(|game| game.steam_appid == Some(id) && app.cover(game).is_some());
                if !own && !online.art.contains_key(&id) {
                    online.art.insert(id, default());
                    worker.run(move || Msg::FriendArt(id, meta::steam_art(id)));
                }
            }
            *friends = online.people(&app);
        }
    }

    let sharpener = online.sharpener.get_or_insert_with(Sharpener::new);
    // From when the game takes the screen until it ends, also while somebody looks in here meanwhile.
    let playing = app
        .playing
        .clone()
        .filter(|id| trip.phase == Phase::Gone || online.shown.as_ref().is_some_and(|(shown, _)| shown == id));
    if playing.as_ref() != online.shown.as_ref().map(|(id, _)| id) || reconnected {
        // Other settings do not make the game start again.
        let since = online.shown.take().filter(|(id, _)| playing.as_ref() == Some(id)).map(|(_, since)| since);
        let now = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let since = since.unwrap_or_else(now);
        let game = playing.as_ref().and_then(|id| app.games.iter().find(|game| game.id == *id));
        match (&online.presence, game) {
            (Some(presence), Some(game)) => presence.play(game, since),
            (Some(presence), None) => presence.browse(),
            (None, _) => {}
        }
        if playing.is_some() {
            // The game needs the network and the disk more.
            sharpener.near(&[]);
            online.sharp_for = None;
        }
        online.shown = playing.map(|id| (id, since));
    }

    for (id, found) in sharpener.take() {
        app.sharp.insert(id, usable(found, &mut art));
        app.touch();
    }
    if let Some(sheet) = &app.shop.sheet {
        let Some(id) = sheet.appid.filter(|_| sheet.game.is_none()) else { return };
        let key = meta::app_key(id);
        if app.sharp.get(&key).is_some_and(|sharp| broken(sharp, &art)) {
            app.sharp.remove(&key);
            online.sharp_for = None;
        } else if focused
            && app.sharp.get(&key).is_none_or(|art| *art == SharpArt::default())
            && online.sharp_for.as_ref() != Some(&key)
        {
            sharpener.near_apps(&[id]);
            online.sharp_for = Some(key);
        }
        return;
    }
    if app.tab == Tab::Deals {
        let Some(deal) = app.sale().get(app.deal) else { return };
        let Some(key) = deal.steam_appid.map(meta::app_key) else { return };
        // Covers show many at once, so theirs are asked for by the line. The same game among others is another question.
        let columns = if app.market.covers() { app.market.columns.clamp(1, 6) } else { 0 };
        let asked = format!("{key} {columns}");
        if app.sharp.get(&key).is_some_and(|sharp| broken(sharp, &art)) {
            app.sharp.remove(&key);
            online.sharp_for = None;
        } else if focused && app.settle > REST && online.sharp_for.as_ref() != Some(&asked) {
            let line = app.deal - app.deal % columns.max(1);
            let around = line.saturating_sub(columns)..line + 2 * columns;
            let ids: Vec<_> = nearby(app.deal).chain(around).filter_map(|at| app.sale().get(at)?.steam_appid).collect();
            sharpener.near_apps(&ids);
            online.sharp_for = Some(asked);
        }
        return;
    }
    let Some(game) = app.game() else { return };
    // Old files get deleted; the picture from disk is there for that.
    if app.sharp.get(&game.id).is_some_and(|sharp| broken(sharp, &art)) {
        let id = game.id.clone();
        app.sharp.remove(&id);
        online.sharp_for = None;
        return;
    }
    if focused && app.settle > REST && online.sharp_for.as_ref() != Some(&game.id) {
        let (shown, at) = app.current();
        let games: Vec<_> = nearby(at).filter_map(|at| Some(&app.games[*shown.get(at)?])).collect();
        sharpener.near(&games);
        online.sharp_for = Some(game.id.clone());
    }
}
