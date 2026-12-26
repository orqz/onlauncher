//! Takes screenshots from a script, to check the look without touching a controller.
//!
//! `ONLAUNCHER_SHOTS` is a list such as `wait:3,shot:/tmp/a.png,right,accept,shot:/tmp/b.png`.
//! `hold:right:2` holds a key for two seconds, `wheel:-3` turns the mouse wheel and `swipe:-300` moves two fingers.
//! `sale:/tmp/deals.json` shows made-up deals, and `sale:` acts as if the stores can't be reached.
//! `down:0,strip:/tmp/move:12:3` saves every third frame, twelve in all, as if the screen ran at exactly 180 Hz.
//! `frame:/tmp/a.png` is a `shot` that goes on with the next frame.
//! `owned:200` adds so many made-up games to install, `trouble:words` fails to reach Steam, `type:words` types.
//! `friends:3` connects made-up friends, three of them in a game. `friends:3:30` has thirty offline instead of ten,
//! `friends:none`, `friends:loading` and `friends:trouble` show the other states, `sorry:words` keeps the friends and
//! says what is wrong, `plays:Theo:Megabonk` starts a game, `away:Theo` and `gone:Theo` change where somebody is.
//! `hours` and `needs` make up how long the selected game takes and what is missing to play it.
//! `mouse:x:y` moves the mouse to a pixel, `press` and `release` are its left button.
//! `type:abc` also types into the open field. `pretend:works`, `refused`, `offline` or `startup` shows settings that
//! would need a real key or change this computer.
//! `ONLAUNCHER_GAMES` can name a JSON file with games to show in place of the real library.
use crate::{
    frames::Case,
    friends::{Friend, Friends, Playing, Status},
    state::{Action, App, Strip, Tab},
    worker::{Beat, Msg, Worker},
};
use bevy::{
    input::{
        ButtonState, InputSystems,
        mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    },
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    time::{TimeSystems, TimeUpdateStrategy},
    window::WindowEvent,
};
use onlauncher_core::{
    Game, LaunchTarget, Requirement,
    library::owned::{Owned, OwnedGame},
    meta::BeatTimes,
};
use std::{collections::VecDeque, time::Duration};

#[derive(Resource)]
struct Script {
    steps: VecDeque<String>,
    wait: f32,
    held: Option<KeyCode>,
    strip: Option<Strips>,
}

struct Strips {
    path: String,
    /// Frames so far, the number of pictures, and the frames from one picture to the next.
    at: usize,
    count: usize,
    every: usize,
}

pub fn plugin(app: &mut bevy::app::App) {
    let Ok(script) = std::env::var("ONLAUNCHER_SHOTS") else { return };
    app.insert_resource(Script {
        steps: script.split(',').map(String::from).collect(),
        wait: 0.0,
        held: None,
        strip: None,
    })
    .add_systems(First, strip.after(crate::motion::keep_pace).before(TimeSystems))
    .add_systems(PreUpdate, (games, step).chain().after(InputSystems));
}

/// Swaps the games in once the real scan is done, so it can't replace them.
fn games(mut app: ResMut<App>, mut done: Local<bool>) {
    if *done || app.loading {
        return;
    }
    *done = true;
    let Some(path) = std::env::var_os("ONLAUNCHER_GAMES") else { return };
    let games = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    app.receive(Msg::Library(games.expect("ONLAUNCHER_GAMES must be a JSON list of games")));
}

/// Saving takes longer than a frame lasts, so the clock is told otherwise. Waits while a game has the screen.
fn strip(
    mut script: ResMut<Script>,
    mut clock: ResMut<TimeUpdateStrategy>,
    window: Query<(), With<Window>>,
    mut commands: Commands,
) {
    let Some(strip) = script.strip.as_mut().filter(|_| !window.is_empty()) else { return };
    *clock = TimeUpdateStrategy::ManualDuration(Duration::from_secs(1) / 180);
    if strip.at.is_multiple_of(strip.every) {
        let path = format!("{}-{:02}.png", strip.path, strip.at / strip.every);
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    strip.at += 1;
    if strip.at >= strip.count * strip.every {
        script.strip = None;
    }
}

fn step(
    time: Res<Time<Real>>,
    worker: Res<Worker>,
    mut script: ResMut<Script>,
    mut app: ResMut<App>,
    mut case: ResMut<Case>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut friends: ResMut<Friends>,
    mut wheel: MessageWriter<MouseWheel>,
    mut mouse: MessageWriter<WindowEvent>,
    window: Option<Single<Entity, With<Window>>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    script.wait -= time.delta_secs();
    if script.wait > 0.0 || script.strip.is_some() {
        return;
    }
    if let Some(key) = script.held.take() {
        keys.release(key);
    }
    let Some(step) = script.steps.pop_front() else {
        exit.write(AppExit::Success);
        return;
    };
    let (name, value) = step.split_once(':').unwrap_or((&step, ""));
    // Long enough for a screenshot to be written, or for the interface to settle.
    script.wait = 0.4;
    let mut scroll = |unit, y| {
        if let Some(window) = &window {
            wheel.write(MouseWheel { unit, x: 0.0, y, window: **window, phase: TouchPhase::Moved });
        }
    };
    let action = match name {
        "wait" => {
            script.wait = value.parse().unwrap_or(1.0);
            return;
        }
        "shot" => {
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(std::path::PathBuf::from(value)));
            return;
        }
        "strip" => {
            let mut parts = value.split(':');
            let path = parts.next().unwrap_or_default().to_owned();
            let mut number = |usual: usize| parts.next().and_then(|n| n.parse().ok()).unwrap_or(usual).max(1);
            script.strip = Some(Strips { path, at: 0, count: number(12), every: number(3) });
            script.wait = 0.0;
            return;
        }
        "frame" => {
            script.wait = 0.0;
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(std::path::PathBuf::from(value)));
            return;
        }
        "case" => {
            case.0 = value.into();
            script.wait = 0.0;
            return;
        }
        "hold" => {
            let (key, seconds) = value.split_once(':').unwrap_or((value, "1"));
            let key = match key {
                "left" => KeyCode::ArrowLeft,
                "right" => KeyCode::ArrowRight,
                "up" => KeyCode::ArrowUp,
                _ => KeyCode::ArrowDown,
            };
            keys.press(key);
            script.held = Some(key);
            script.wait = seconds.parse().unwrap_or(1.0);
            return;
        }
        "wheel" | "swipe" => {
            script.wait = 0.0;
            let unit = if name == "wheel" { MouseScrollUnit::Line } else { MouseScrollUnit::Pixel };
            return scroll(unit, value.parse().unwrap_or(-1.0));
        }
        "say" => return app.say(value),
        // Made-up deals from a JSON file, or none at all.
        "sale" => {
            let deals = std::fs::read(value).ok().and_then(|b| serde_json::from_slice(&b).ok());
            script.wait = 0.0;
            return app.receive(Msg::Deals(deals.ok_or("Could not connect. Check your internet connection.".into())));
        }
        "friends" => {
            script.wait = 0.0;
            return *friends = people(value, &app);
        }
        "sorry" => return friends.problem = Some(value.into()),
        "plays" | "away" | "gone" => {
            let (name, title) = value.split_once(':').unwrap_or((value, ""));
            if let Some(friend) = friends.list.iter_mut().find(|friend| friend.name == name) {
                friend.playing = (step.starts_with("plays")).then(|| playing(title, &app));
                friend.status = match step.split(':').next() {
                    Some("gone") => Status::Offline,
                    Some("away") => Status::Away,
                    _ => Status::Online,
                };
            }
            friends.list.sort_by_key(|friend| (friend.playing.is_none(), friend.status == Status::Offline));
            script.wait = 0.0;
            return;
        }
        "hours" | "needs" => {
            let Some(id) = app.game().map(|game| game.id.clone()) else { return };
            return app.receive(if name == "hours" { hours(id) } else { needs(id) });
        }
        "owned" => return own(&mut app, value.parse().unwrap_or(100)),
        "few" => {
            let games = app.games.iter().take(value.parse().unwrap_or(6)).cloned().collect();
            return app.receive(Msg::Library(games));
        }
        "trouble" => {
            let owned = Owned { games: vec![], problem: Some(value.into()) };
            let number = app.stores.asked;
            return app.receive(Msg::Owned(owned, number));
        }
        "type" => return app.typed(value),
        "mouse" => {
            let Some(window) = window else { return };
            let (x, y) = value.split_once(':').unwrap_or((value, "0"));
            let position = Vec2::new(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
            mouse.write(CursorMoved { window: *window, position, delta: None }.into());
            script.wait = 0.1;
            return;
        }
        "press" | "release" => {
            let Some(window) = window else { return };
            let state = if name == "press" { ButtonState::Pressed } else { ButtonState::Released };
            mouse.write(MouseButtonInput { button: MouseButton::Left, state, window: *window }.into());
            script.wait = 0.1;
            return;
        }
        "pretend" => return app.pretend(value),
        "left" => Action::Left,
        "right" => Action::Right,
        "up" => Action::Up,
        "down" => Action::Down,
        "accept" => Action::Accept,
        "play" => Action::Play,
        // The page of the selected game, and never its Play button.
        "open" if app.page_open => return,
        "open" => Action::Pick(app.selected),
        "back" => Action::Back,
        "view" => Action::PickOn(Strip::Screenshots, value.parse().unwrap_or(0)),
        "menu" => Action::Menu,
        "all" => Action::AllGames,
        "panel" => Action::Friends,
        "page" => Action::PageStep(value.parse().unwrap_or(1)),
        "games" => Action::Open(Tab::Search),
        "search" => Action::Search,
        "filter" => Action::Filter(value.parse().unwrap_or(0)),
        "key" => Action::Key(value.parse().unwrap_or(0)),
        "settings" => Action::Open(Tab::Settings),
        "library" => Action::Open(Tab::Library),
        "deals" => Action::Open(Tab::Deals),
        "add" => Action::Open(Tab::Add),
        _ => return error!("Unknown step {step}"),
    };
    // `right:0.05` moves on sooner, to catch animations half way.
    if !["page", "filter", "key"].contains(&name) {
        script.wait = value.parse().unwrap_or(script.wait);
    }
    app.act(action, &worker);
}

/// Made-up games that are not installed, with the pictures of those that are. Every fifth has none.
fn own(app: &mut App, count: usize) {
    let real = app.games[..app.installed].to_vec();
    let games = (0..count).zip(real.iter().cycle()).map(|(index, like)| {
        let title = format!("{} {}", ["Quiet", "Second", "Lost", "Golden"][index / real.len() % 4], like.title);
        let mut game = Game { id: format!("steam:made-up-{index}"), title, steam_appid: None, ..like.clone() };
        // Nothing can be installed from a script.
        game.launch = LaunchTarget::Uri(String::new());
        if index % 5 == 4 {
            (game.cover, game.hero, game.logo) = (None, None, None);
        }
        OwnedGame { game }
    });
    let mut owned = Owned { games: games.collect(), problem: None };
    owned.games.sort_by_key(|owned| owned.game.title.to_lowercase());
    let number = app.stores.asked;
    app.receive(Msg::Owned(owned, number));
}

/// Made-up hours for the selected game, since the real ones need keys.
fn hours(id: String) -> Msg {
    let times =
        BeatTimes { main: Some(15.0), extras: Some(23.4), complete: Some(38.0), source: "IGDB".into(), url: None };
    Msg::Beat(id, Beat { times: Some(times), link: String::new() })
}

fn needs(id: String) -> Msg {
    let need = |name: &str, ready, hint: &str| Requirement { name: name.into(), ready, hint: hint.into() };
    Msg::Needs(
        id,
        vec![
            need("PCSX2 emulator", Some(true), "Found on this computer."),
            need(
                "PlayStation 2 BIOS",
                Some(false),
                "Dump it from your own PlayStation 2 and add it in the emulator's settings.",
            ),
        ],
    )
}

fn playing(title: &str, app: &App) -> Playing {
    let own = app.games.iter().find(|game| game.title == title);
    Playing {
        title: title.into(),
        cover: own.and_then(|game| app.cover(game)),
        hero: own.and_then(|game| app.hero(game)),
        game: own.map(|game| game.id.clone()),
        steam_appid: None,
    }
}

/// Made-up friends: how many play something, and how many are offline.
fn people(value: &str, app: &App) -> Friends {
    let nobody = Friends { connected: true, ..default() };
    match value {
        "none" => return nobody,
        "loading" => return Friends { loading: true, ..nobody },
        "trouble" => {
            let problem = Some("Could not reach Steam. Check your internet connection.".into());
            return Friends { problem, ..nobody };
        }
        _ => {}
    }
    let (count, offline) = value.split_once(':').unwrap_or((value, "10"));
    let count = count.parse().unwrap_or(0);
    let titles = ["R.E.P.O.", "Brawlhalla", "Megabonk"];
    let here =
        ["Mika", "Jonas", "Lena", "Theo", "Ada", "Sam", "Nico"].into_iter().enumerate().map(|(index, name)| Friend {
            id: name.into(),
            name: name.into(),
            status: match name {
                "Sam" => Status::Away,
                "Nico" => Status::Busy,
                _ => Status::Online,
            },
            playing: (index < count).then(|| playing(titles[index % 3], app)),
            ..default()
        });
    let names = ["Rosa", "Kai", "Emil", "Bo", "Wren", "Vera", "Pim", "Ida", "Dan", "Hugo"];
    let gone = (0..offline.parse().unwrap_or(10)).map(|index: usize| Friend {
        id: format!("gone-{index}"),
        name: names[index % names.len()].into(),
        ..default()
    });
    Friends { list: here.chain(gone).collect(), ..nobody }
}
