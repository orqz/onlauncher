//! Connects online data to the interface: friends, sharper art, and the Discord status. The work is done on threads in
//! `onlauncher_core`, and this only takes the results.
use crate::{
    art::Art,
    aside::{Phase, Trip},
    friends::{self, Friends, Playing},
    state::{App, Tab},
    worker::{Msg, Worker},
};
use bevy::{platform::collections::HashMap, prelude::*};
use onlauncher_core::{
    Config,
    friends::{RichPresence, Update, Watcher},
    history,
    meta::{self, SharpArt, Sharpener},
};

/// Seconds the selection has to rest before sharper art is fetched.
const REST: f32 = 0.35;

#[derive(Resource, Default)]
pub struct Online {
    watcher: Option<Watcher>,
    presence: Option<RichPresence>,
    sharpener: Option<Sharpener>,
    /// The settings that the watcher and Discord were started with.
    settings: Option<Config>,
    update: Update,
    /// Art of games that friends play and this library does not have. Empty while it loads.
    art: HashMap<u32, SharpArt>,
    /// The friends were received at least once since they were connected.
    heard: bool,
    /// The game that art was last fetched for.
    sharp_for: Option<String>,
    /// Id of the running game in the Discord status, and when it started in Unix seconds.
    shown: Option<(String, u64)>,
    focused: bool,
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
            status: friend.status,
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
            profile: friend.id.strip_prefix("steam:").map(|id| format!("https://steamcommunity.com/profiles/{id}")),
        });
        Friends {
            connected: self.watcher.is_some(),
            loading: self.watcher.is_some() && !self.heard,
            list: list.collect(),
            problem: self.update.problem.clone(),
        }
    }

    /// Requests sharper art for the selection and its neighbours.
    fn sharpen(&mut self, app: &mut ResMut<App>, art: &Art, focused: bool) {
        let sharpener = self.sharpener.get_or_insert_with(Sharpener::new);
        if let Some(sheet) = &app.shop.sheet {
            let Some(id) = sheet.appid.filter(|_| sheet.game.is_none()) else { return };
            let key = meta::app_key(id);
            if drop_broken(&key, app, art) {
                self.sharp_for = None;
            } else if focused
                && app.sharp.get(&key).is_none_or(|sharp| sharp.hero.is_none())
                && self.sharp_for.as_ref() != Some(&key)
            {
                sharpener.near_apps(&[id]);
                self.sharp_for = Some(key);
            }
            return;
        }
        if app.tab == Tab::Deals {
            let Some(deal) = app.sale().get(app.deal) else { return };
            let Some(key) = deal.steam_appid.map(meta::app_key) else { return };
            // Many covers are visible at once, so they are requested line by line. A line with other games is a new
            // request.
            let columns = if app.market.covers() { app.market.columns.clamp(1, 6) } else { 0 };
            let asked = format!("{key} {columns}");
            if drop_broken(&key, app, art) {
                self.sharp_for = None;
            } else if focused && app.settle > REST && self.sharp_for.as_ref() != Some(&asked) {
                let line = app.deal - app.deal % columns.max(1);
                let around = line.saturating_sub(columns)..line + 3 * columns;
                let ids: Vec<_> =
                    nearby(app.deal).chain(around).filter_map(|at| app.sale().get(at)?.steam_appid).collect();
                for key in ids.iter().map(|&id| meta::app_key(id)) {
                    drop_broken(&key, app, art);
                }
                if columns > 0 {
                    sharpener.covers(&ids);
                } else {
                    sharpener.near_apps(&ids);
                }
                self.sharp_for = Some(asked);
            }
            return;
        }
        let Some(game) = app.game() else { return };
        let id = game.id.clone();
        // The picture from disk is used instead.
        if drop_broken(&id, app, art) {
            self.sharp_for = None;
            return;
        }
        if focused && app.settle > REST && self.sharp_for.as_ref() != Some(&id) {
            let (shown, at) = app.current();
            let games: Vec<_> = nearby(at).filter_map(|at| Some(&app.games[*shown.get(at)?])).collect();
            sharpener.near(&games);
            self.sharp_for = Some(id);
        }
    }
}

/// Whether nothing changed that the watcher or Discord need to know. Games hidden in the library are hidden there too.
fn same(old: &Config, new: &Config) -> bool {
    old.steam_api_key == new.steam_api_key
        && old.steam_profile == new.steam_profile
        && old.discord_app_id == new.discord_app_id
        && old.discord == new.discord
        && old.library.hidden == new.library.hidden
}

/// The places around the selection, most likely to be seen first.
fn nearby(at: usize) -> impl Iterator<Item = usize> {
    [Some(at), Some(at + 1), at.checked_sub(1), Some(at + 2), at.checked_sub(2), Some(at + 3)].into_iter().flatten()
}

fn broken(sharp: &SharpArt, art: &Art) -> bool {
    [&sharp.cover, &sharp.hero, &sharp.logo].into_iter().flatten().any(|path| art.failed(path))
}

/// Old files get deleted. True when the art of this game is gone, so that it can be requested again.
fn drop_broken(id: &str, app: &mut ResMut<App>, art: &Art) -> bool {
    let gone = app.sharp.get(id).is_some_and(|sharp| broken(sharp, art));
    if gone {
        app.sharp.remove(id);
    }
    gone
}

/// Leaves out pictures that are broken even after a second download, so they are not requested forever.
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
    if !online.settings.as_ref().is_some_and(|settings| same(settings, &app.config)) {
        let was_connected = online.watcher.is_some();
        online.settings = Some(app.config.clone());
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
    // A running game has the focus, so there are no requests while somebody plays.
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
    // From when the game is on the screen until it ends, even if onlauncher is opened in between.
    let playing = app
        .playing
        .clone()
        .filter(|id| trip.phase == Phase::Gone || online.shown.as_ref().is_some_and(|(shown, _)| shown == id));
    if playing.as_ref() != online.shown.as_ref().map(|(id, _)| id) || reconnected {
        // Other settings do not reset the start time.
        let since = online.shown.take().filter(|(id, _)| playing.as_ref() == Some(id)).map(|(_, since)| since);
        let since = since.unwrap_or_else(history::now);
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
        let mut found = usable(found, &mut art);
        // An answer with only the cover does not remove the other pictures.
        if let Some(old) = app.sharp.get(&id).filter(|old| found.hero.is_none() && !broken(old, &art)) {
            (found.hero, found.logo) = (old.hero.clone(), found.logo.or_else(|| old.logo.clone()));
        }
        app.sharp.insert(id, found);
        app.touch();
    }
    online.sharpen(&mut app, &art, focused);
}
