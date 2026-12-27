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
//! `write:words` opens the keyboard on screen with these words.
//! `quick` opens the quick menu of a PC that is made up.
//! `sheet:keys`, `buttons`, `test` or the number of a page of the first start opens that page.
//! `asleep` starts the screen saver and `asleep:off` ends it.
//! `mouse:x:y` moves the mouse to a pixel, `press` and `release` are its left button.
//! `trailer` plays the one of the open page, silently and never in a browser. `trailer:broken` acts as if it failed.
//! `type:abc` also types into the open field. `pretend:works`, `refused`, `offline` or `startup` shows settings that
//! would need a real key or change this computer. `pretend:discord` and `discord-closed` show the rows about Discord.
//! `played` makes up what was played lately, with ratings, notes and shelves, and `played:new` only one evening.
//! `begin` shows the way into a game without starting one, and `end` the way back.
//! `you` opens those hours, `filter:3` changes to a shelf, and `day:4` lists the games of a day.
//! `achieved:240:/dir` makes up so many achievements with the pictures in a folder. `achieved:private`, `offline`,
//! `refused`, `nokey`, `none` and `loading` show the other states. `rated:9` gives half stars, `noted:words` writes a
//! note, `sessions:31` makes them up, and `star:7` clicks half a star, and
//! `spot:all`, `latest`, `rarest`, `rating`, `note` or `help` presses that part of the third page.
//! `facts` makes up genres, lengths and drives, and `collections:5` so many collections. `sift` opens the filters,
//! `lists` the shelves and collections of a game, `choose:3` takes an entry of that list, `picker` asks what to play,
//! `ask` lets it choose and `spin` takes another one.
//! `calm` turns reduced motion on.
//! `ONLAUNCHER_GAMES` can name a JSON file with games to show in place of the real library.
use crate::{
    frames::Case,
    friends::{Friend, Friends, Playing, Status},
    sheet::Page,
    state::{Action, App, Piece, Spot, Strip, Tab, prices::News},
    worker::{Beat, Msg, Worker},
    writing::Blank,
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
    Game, LaunchTarget, Rating, Requirement, Shelf,
    achievements::{Achievement, Achievements},
    history::{self, History, Part, PlaySession},
    library::{
        OwnShot, Update,
        facts::{Controller, Facts},
        owned::Owned,
    },
    meta::BeatTimes,
};
use std::{
    collections::VecDeque,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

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
    let (value, after) = match name {
        "page" | "filter" | "key" | "day" | "star" | "spot" | "choose" => value.split_once(':').unwrap_or((value, "")),
        _ => (value, value),
    };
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
        "calm" => return app.config.reduce_motion = value != "off",
        "say" => return app.say(value),
        // The screen saver, as if nobody had been here for a while.
        "asleep" => return app.asleep = value != "off",
        "sheet" => {
            return app.open_sheet(match value {
                "buttons" => Page::Buttons,
                "test" => Page::Test,
                "keys" => Page::Keys,
                page => Page::Tour(page.parse().unwrap_or(0)),
            });
        }
        // `look:contrast`, `look:large` and `look:largest` turn those settings on.
        "language" => {
            app.config.comfort.language = value.to_owned().into();
            return;
        }
        "look" => {
            script.wait = 0.0;
            match value {
                "contrast" => app.config.comfort.contrast = true,
                size => app.config.comfort.text_size = if size == "large" { 1 } else { 2 },
            }
            return app.touch();
        }
        "pad" => return app.gamepad = value != "off",
        // Made-up deals from a JSON file, or none at all.
        "sale" => {
            let deals = std::fs::read(value).ok().and_then(|b| serde_json::from_slice(&b).ok());
            script.wait = 0.0;
            return app.receive(Msg::Deals(deals.ok_or("Could not connect. Check your internet connection.".into())));
        }
        // The page of made-up prices: `prices:buy`, `wait`, `shops`, `noshops`, `keys`, `abroad`, `none` or `offline`.
        // `prices:real` asks the stores, and `prices:real:1145360:Hades` about that game.
        "prices" => {
            script.wait = 0.0;
            return priced(&mut app, value, &worker);
        }
        // `market:free`, `wishes` or `found:words` makes up what stands there, and `market:row:2`, `search` and `filter`
        // press the buttons at the top.
        "market" => {
            script.wait = 0.0;
            return market(&mut app, value, &worker);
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
            return app.receive(if name == "hours" { hours(id) } else { needs(id, value == "unsure") });
        }
        "achieved" => {
            script.wait = 0.0;
            return achieved(&mut app, value);
        }
        "rated" | "noted" | "sessions" => {
            let Some(id) = app.game().map(|game| game.id.clone()) else { return };
            match name {
                "rated" => app.config.rate(&id, Rating::from_halves(value.parse().unwrap_or(9))),
                "noted" => app.config.write_note(&id, value),
                _ => app.receive(Msg::History(played(&id, value.parse().unwrap_or(31)))),
            }
            script.wait = 0.0;
            return app.touch();
        }
        "owned" => return own(&mut app, value.parse().unwrap_or(100)),
        // Made-up genres, lengths and drives, so that everything can be filtered and picked.
        "facts" => {
            script.wait = 0.0;
            return facts(&mut app);
        }
        // Made-up collections, so many on top of those that are always there.
        "collections" => {
            script.wait = 0.0;
            return collections(&mut app, value.parse().unwrap_or(5));
        }
        "few" => {
            let games = app.games.iter().take(value.parse().unwrap_or(6)).cloned().collect();
            return app.receive(Msg::Library(games));
        }
        // As if the library was read again after the game in focus got another name, lost its logo and was played for an hour.
        "again" => {
            let Some(id) = app.front_game().map(|game| game.id.clone()) else { return };
            let mut games = app.games[..app.installed].to_vec();
            for game in games.iter_mut().filter(|game| game.id == id) {
                (game.title, game.logo, game.playtime) = (value.into(), None, Some(game.playtime.unwrap_or(0) + 61));
            }
            app.sharp.remove(&id);
            return app.receive(Msg::Library(games));
        }
        // Ends the spin with a made-up reason for the game that was picked.
        "because" => {
            app.land_picker();
            if let Some(picker) = &mut app.picker {
                picker.reasons.insert(0, value.into());
            }
            return;
        }
        "trouble" => {
            let owned = Owned { games: vec![], problem: Some(value.into()) };
            let number = app.stores.asked;
            return app.receive(Msg::Owned(owned, number));
        }
        "type" => {
            script.wait = 0.0;
            return app.typed(value);
        }
        // A made-up field, with what is in it.
        "write" => {
            let blank = Blank { text: value.into(), ..Blank::new("Your note") };
            return app.write_text(blank, |app, text| app.say(text));
        }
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
        "trailer" => {
            let known = app.game().and_then(|game| app.detail(game)?.trailer.clone()).is_some();
            if app.shop.sheet.is_some() {
                let at = app
                    .shop
                    .sheet
                    .as_ref()
                    .and_then(|s| s.buttons().iter().position(|b| *b == crate::state::prices::Buy::Trailer));
                return if let Some(at) = at {
                    app.act(Action::Side(at), &worker)
                } else {
                    error!("There is no trailer to play here")
                };
            }
            if !app.page_open || !known || onlauncher_core::meta::trailer::ffmpeg().is_none() {
                return error!("There is no trailer to play here");
            }
            if app.trailer.is_none() {
                app.act(Action::Trailer, &worker);
            }
            if value == "broken" {
                app.trailer_failed("a script said so");
            }
            script.wait = value.parse().unwrap_or(0.0);
            return;
        }
        "played" => return lately(&mut app, value == "new"),
        "year" => Action::Review,
        "pretend" => return app.pretend(value),
        // What it looks like while a game starts, without one.
        "begin" | "end" => {
            script.wait = 0.0;
            if name == "end" {
                return app.land();
            }
            app.from_page = app.page_open;
            (app.launching, app.tab, app.page_open, app.menu) = (true, Tab::Library, false, false);
            return;
        }
        "left" => Action::Left,
        "right" => Action::Right,
        "up" => Action::Up,
        "down" => Action::Down,
        "accept" => Action::Accept,
        "play" => Action::Play,
        // The page of the selected game, and never its Play button.
        "open" if app.page_open => return,
        "open" => Action::Pick(app.selected),
        // Made-up pictures of the user, so many, from a folder: `pictures:12:/dir`.
        "pictures" => {
            let (count, folder) = value.split_once(':').unwrap_or((value, ""));
            let Some(id) = app.game().map(|game| game.id.clone()) else { return };
            let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
            let mut files: Vec<_> = files.collect();
            files.sort();
            let count = count.parse().unwrap_or(12);
            let day = |at: usize| Some(history::Date::today().plus(-3 * at as i64));
            let shots =
                files.into_iter().cycle().take(count).enumerate().map(|(at, path)| OwnShot { path, day: day(at) });
            let shots: Vec<_> = shots.collect();
            script.wait = 0.1;
            app.receive(Msg::Own(id, shots, count));
            (app.strip, app.focus) = (crate::state::Strip::Pictures, 0);
            return;
        }
        // Every third game waits for a made-up update, or none does any more.
        "updates" => {
            if value == "none" {
                return app.receive(Msg::Updates(default()));
            }
            let waiting = app.games.iter().step_by(3).enumerate().map(|(at, game)| {
                let bytes = [Some(1_240_000_000), None, Some(310_000_000)][at % 3];
                (game.id.clone(), Update { bytes, begun: at % 2 == 1 })
            });
            let waiting = waiting.collect();
            app.receive(Msg::Updates(waiting));
            if value == "list" {
                app.offer_updates();
            }
            return;
        }
        // The page of any game, by its title.
        "about" => {
            let Some(at) = app.games.iter().position(|game| game.title == value) else { return error!("No such game") };
            app.bring(at);
            return app.open_page();
        }
        // No store sells the selected game, which adds a button for its prices.
        "unsold" => {
            if let Some(id) = app.game().map(|game| game.id.clone()) {
                app.receive(Msg::Offers(id, Ok(vec![])));
            }
            return;
        }
        "back" => Action::Back,
        "view" => Action::PickOn(Strip::Screenshots, value.parse().unwrap_or(0)),
        "menu" => Action::Menu,
        "quick" => Action::Quick,
        "star" => Action::Yours(Spot::Star(value.parse().unwrap_or(7))),
        // Unlike `accept` this can never open a browser or start a game.
        "spot" => Action::Yours(match value.split(':').next().unwrap_or("") {
            "latest" => Spot::Latest,
            "rarest" => Spot::Rarest,
            "rating" => Spot::Rating,
            "note" => Spot::Note,
            "help" => Spot::Help,
            _ => Spot::All,
        }),
        // Something on the fourth page: a post by its number, or how well the game runs.
        "news" => Action::Piece(if value == "facts" { Piece::Facts } else { Piece::News(value.parse().unwrap_or(0)) }),
        "shelf" => Action::Shelf,
        // As if its saves could not be copied before a start.
        "unsaved" => {
            if let Some(game) = app.game().cloned() {
                app.ask_to_play(game, "There are links in the save folder, so put this backup back by hand.".into());
            }
            return;
        }
        "favourite" => Action::Favourite,
        "options" => Action::Options,
        "sift" => Action::View,
        "lists" => Action::PutOn,
        "choose" => Action::Choose(value.parse().unwrap_or(0)),
        "picker" => Action::Picker,
        // Unlike `accept` this can never start the game that was found.
        "spin" => Action::Trailer,
        "ask" if app.picker.as_ref().is_some_and(|picker| picker.step == crate::picker::Step::Ask) => Action::Play,
        "ask" => return,
        // The wished price on a page of prices.
        "wished" if app.shop.sheet.is_some() => Action::Trailer,
        "all" => Action::AllGames,
        "panel" => Action::Friends,
        "page" => Action::PageStep(value.parse().unwrap_or(1)),
        "you" => Action::You,
        "day" => Action::Day(value.parse().unwrap_or(0)),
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
    // `right:0.05` moves on sooner, to catch animations half way, and so does `filter:2:0.05`.
    script.wait = after.parse().unwrap_or(script.wait);
    app.act(action, &worker);
}

/// Made-up things for Deals, and the buttons of it.
fn market(app: &mut App, value: &str, worker: &Worker) {
    use crate::state::market::{Kind, News, Press};
    use onlauncher_core::meta::deals::*;
    // The buttons alone leave everything real.
    app.market.made_up |= ["free", "wishes", "found", "answer"].iter().any(|made| value.starts_with(made));
    let open = |app: &mut App, kind: Kind| {
        let row = app.market.words.iter().position(|word| word.kind == kind).unwrap_or(0);
        app.act(Action::Market(Press::Word(row)), worker);
    };
    let deals = app.deals.as_ref().and_then(|deals| deals.as_ref().ok()).cloned().unwrap_or_default();
    let hours = |count: u64| now() + count * 3600;
    match value.split_once(':').unwrap_or((value, "")) {
        ("free", _) => {
            let gift = |title: &str, store: &str, source, starts, ends, image: usize| Gift {
                title: title.into(),
                store: store.into(),
                starts,
                ends,
                exact: true,
                worth: Some(Money::new(1999, if source == "GamerPower" { "USD" } else { "EUR" })),
                url: "https://example.com".into(),
                source,
                image: deals.get(image).and_then(|deal| deal.image.clone()),
            };
            let gifts = vec![
                gift("Hollow Knight", "Epic Games Store", "Epic", None, Some(hours(9)), 0),
                gift("Hades", "GOG", "GamerPower", None, Some(hours(70)), 1),
                gift("Celeste", "Epic Games Store", "Epic", Some(hours(60)), Some(hours(230)), 2),
            ];
            app.hear_market(News::Gifts(Ok((gifts, None))));
            open(app, Kind::Free);
        }
        ("wishes", state) => {
            let mut wishes = Wishes::default();
            let mut items = std::collections::HashMap::new();
            for (at, deal) in deals.iter().enumerate().filter(|_| state != "none") {
                let Some(id) = deal.steam_appid else { continue };
                wishes.add(&deal.title, Some(id));
                let target = [Some(800), Some(500), None, None][at % 4];
                target
                    .into_iter()
                    .for_each(|cents| wishes.wait_for(&deal.title, Some(id), Some(Money::new(cents, "EUR"))));
                let price = Price {
                    now: deal.now(),
                    normal: Money::new((deal.normal_price * 100.0).round() as u64, "EUR"),
                    percent: deal.savings_percent,
                    ends: None,
                };
                let price = (at % 4 != 3).then_some(price);
                items.insert(
                    id,
                    Item {
                        id,
                        title: deal.title.clone(),
                        coming: price.is_none(),
                        price,
                        seen: now(),
                        ..Item::default()
                    },
                );
            }
            app.shop.wishes = Some(wishes);
            app.hear_market(News::Wished(items, Default::default(), None));
            open(app, Kind::Wishes);
        }
        ("found", term) => app.market.look_for(term.into()),
        ("answer", what) => {
            let found = deals.iter().enumerate().map(|(at, deal)| {
                let abroad = onlauncher_core::Deal {
                    store: "Fanatical".into(),
                    currency: "USD".into(),
                    us_only: true,
                    about: Some(Money::new(690, "EUR")),
                    ..deal.clone()
                };
                let known = Found { title: deal.title.clone(), steam_appid: deal.steam_appid, ..Found::default() };
                match at % 4 {
                    1 => Found { abroad: vec![abroad], ..known },
                    3 => Found { coming: true, ..known },
                    _ => Found { local: Some(deal.clone()), ..known },
                }
            });
            let found = match what {
                "none" => Ok(vec![]),
                "offline" => Err("Could not connect. Check your internet connection.".into()),
                _ => Ok(found.collect()),
            };
            app.answer_search(found);
        }
        ("row", row) => app.act(Action::Market(Press::Word(row.parse().unwrap_or(0))), worker),
        ("search", _) => app.act(Action::Market(Press::Search), worker),
        ("filter", _) => app.act(Action::Market(Press::Filter), worker),
        ("second", _) => app.act(Action::Market(Press::Second), worker),
        // The games of the first deals, played by friends.
        ("friends", _) => app.friends_play(deals.iter().take(4).filter_map(|deal| deal.steam_appid)),
        // The game in focus went under its wished price.
        ("news", _) => {
            let Some((title, id)) =
                app.game().map(|game| (game.original_title().to_owned(), game.steam_appid.unwrap_or(1)))
            else {
                return;
            };
            let mut wishes = Wishes::default();
            wishes.add(&title, Some(id));
            let bought = onlauncher_core::Deal {
                title: "Celeste".into(),
                price: 7.5,
                normal_price: 20.0,
                currency: "EUR".into(),
                ..Default::default()
            };
            wishes.buy(&bought);
            app.shop.wishes = Some(wishes.clone());
            let price = Money::new(624, "EUR");
            app.hear_shop(crate::state::prices::News::Checked(
                vec![Notice::Under { title, steam_appid: id, price }],
                wishes,
            ));
        }
        _ => error!("Unknown part of Deals {value}"),
    }
}

/// Made-up prices of the selected deal, on the page that shows them.
fn priced(app: &mut App, value: &str, worker: &Worker) {
    use onlauncher_core::{Deal, meta::deals::*};
    const DAY: u64 = 86_400;
    let Some(deal) = app.sale().get(app.deal).cloned() else { return error!("There is no deal to open") };
    // `real:1145360:Hades` asks for that game instead of the selected one.
    let asked = value.strip_prefix("real:").and_then(|game| game.split_once(':'));
    let deal = match asked {
        Some((id, title)) => Deal { title: title.into(), steam_appid: id.parse().ok(), ..Deal::default() },
        None => deal,
    };
    let real = value == "real" || asked.is_some();
    app.shop.made_up = !real;
    app.open_prices(deal.clone(), worker);
    let Some(sheet) = app.shop.sheet.as_ref().filter(|_| !real) else { return };
    let number = sheet.number;
    let offer = |store: &str, cents: u64, saving: u32, us_only: bool| Deal {
        store: store.into(),
        price: cents as f32 / 100.0,
        normal_price: 14.99,
        currency: if us_only { "USD" } else { "EUR" }.into(),
        us_only,
        savings_percent: saving,
        ends: (saving > 0 && !us_only).then(|| now() + 8 * DAY),
        seen: Some(now() - 400),
        about: us_only.then(|| Money::new(cents * 9 / 10, "EUR")),
        url: "https://example.com".into(),
        ..deal.clone()
    };
    let point = |from: u64, until: u64, cents| Point {
        from: now() - from * DAY,
        until: now() - until * DAY,
        now: cents,
        normal: 1499,
    };
    let points = vec![
        point(84, 64, 1499),
        point(63, 56, 899),
        point(55, 32, 1499),
        point(31, 24, 825),
        point(23, 6, 1499),
        point(5, 0, if value == "wait" { 1499 } else { 749 }),
    ];
    let ever = |cents, currency, us_only| Lowest {
        price: Money::new(cents, currency),
        when: Some(now() - 200 * DAY),
        known: Known::Ever("CheapShark"),
        us_only,
    };
    let link = |name| Link { name, url: "https://example.com".into() };
    let advice = |verdict, reason: &str| Some(Advice { verdict, reason: reason.into() });
    let usual = Prices {
        offers: vec![
            offer("Steam", 749, 50, false),
            offer("GOG", 749, 50, false),
            offer("Epic Games Store", 1499, 0, false),
            offer("Fanatical", 899, 40, true),
            offer("Green Man Gaming", 1049, 30, true),
        ],
        links: vec![link("Humble Store")],
        lowest: vec![ever(749, "EUR", false)],
        mark: Some(Mark::BestEver),
        advice: advice(Verdict::Buy, "It was never cheaper."),
        rates_note: Some("\"About\" is worked out with the European Central Bank's rate of 24 December.".into()),
        ..Prices::default()
    };
    let history = History { currency: "EUR".into(), points };
    let prices = match value {
        "offline" => Err("Could not connect. Check your internet connection.".to_owned()),
        "none" => Ok(Prices { offers: vec![], lowest: vec![], mark: None, advice: None, ..usual }),
        "abroad" => Ok(Prices {
            offers: vec![offer("Fanatical", 899, 40, true), offer("Green Man Gaming", 1049, 30, true)],
            lowest: vec![ever(624, "USD", true)],
            mark: Some(Mark::Above(45)),
            advice: None,
            ..usual
        }),
        "wait" => Ok(Prices {
            history,
            offers: vec![offer("Steam", 1499, 0, false), offer("Fanatical", 1349, 10, true)],
            mark: Some(Mark::Above(90)),
            advice: advice(Verdict::Wait, "It was €7.49 in November."),
            ..usual
        }),
        "keys" => Ok(Prices {
            key_sites: Some(KeySites {
                best: Some(Money::new(410, "EUR")),
                page: Some("https://example.com".into()),
                ..KeySites::default()
            }),
            ..usual
        }),
        _ => Ok(Prices { history, ..usual }),
    };
    app.hear_shop(News::Prices(number, prices.map(Box::new)));
    let key = |shop: &str, cents: u64, score: f32| shops::Offer {
        shop: shop.into(),
        score: Some(score),
        price: Money::new(cents, "EUR"),
        platform: "Steam".into(),
        url: format!("https://example.com/{shop}"),
        ..Default::default()
    };
    let shops = match value {
        "shops" => Ok(Some(Box::new(Shops {
            keys: vec![
                shops::Offer { code: Some("CAKE14".into()), by: Some(shops::By::Card), ..key("Key Corner", 602, 4.4) },
                shops::Offer { works: shops::Works::Europe, ..key("Cheap Keys and More", 713, 3.9) },
                shops::Offer { official: true, ..key("Fanatical", 899, 4.6) },
            ],
            gifts: vec![shops::Offer { by: Some(shops::By::PayPal), ..key("Gift House", 367, 4.1) }],
            editions: vec![shops::Offer { edition: Some("Deluxe".into()), ..key("Key Corner", 1420, 4.4) }],
            seen: now() - 130,
            lowest: Some((Money::new(588, "EUR"), now() - 9 * DAY)),
        }))),
        "noshops" => Ok(None),
        _ => return,
    };
    app.hear_shop(News::Shops(number, shops));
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
        game
    });
    let mut owned = Owned { games: games.collect(), problem: None };
    owned.games.sort_by_key(|game| game.title.to_lowercase());
    let number = app.stores.asked;
    app.receive(Msg::Owned(owned, number));
}

fn facts(app: &mut App) {
    let genres = ["Action", "Adventure", "RPG", "Indie", "Strategy", "Puzzle"];
    for (at, game) in app.games.clone().iter().enumerate() {
        let facts = Facts {
            genres: vec![genres[at % 6].into(), genres[(at / 2 + 3) % 6].into()],
            released: Some(1_300_000_000 + at as u64 * 20_000_000),
            controller: (at % 3 != 2).then_some(Controller::Full),
            solo: at % 5 != 4,
            together: at % 2 == 0,
            coop: at % 2 == 0,
            couch: at % 6 == 0,
            hours: (at % 4 != 3).then_some([1.5, 9.0, 24.0, 61.0][at / 4 % 4]),
            size: Some((at as u64 * 7 % 90 + 1) << 30),
            drive: Some(if at % 3 == 0 { "Games" } else { "System" }.into()),
        };
        app.stock.facts.insert(game.id.clone(), facts);
    }
    app.sort_grid();
    app.count_chances();
}

fn collections(app: &mut App, count: usize) {
    let names = [
        "On the couch",
        "Cosy evenings",
        "One more run",
        "Old favourites",
        "Hard ones",
        "A collection with quite a long name to it",
    ];
    let ids: Vec<String> = app.games.iter().map(|game| game.id.clone()).collect();
    for at in 0..count {
        let library = &mut app.config.library;
        let name = library.spare_name(names[at % names.len()]);
        if let Some(id) = library.collect(&name, None) {
            library.sort_in(id, ids.iter().skip(at * 3 % ids.len().max(1)).take(at * 4 + 1).map(String::as_str), true);
        }
    }
    app.sort_grid();
}

/// Made-up sessions of the last three months, and what the user thinks of some games. `new` is only this evening.
fn lately(app: &mut App, new: bool) {
    let today = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let ids: Vec<_> = app.games.iter().map(|game| (game.id.clone(), game.title.clone())).collect();
    let count = ids.len().max(1);
    let session = |ago: u64, which: usize, minutes: u64| {
        let (id, title) = ids.get(which % count).cloned().unwrap_or_default();
        let start = today - ago * 86_400 - minutes * 60;
        PlaySession { id, title, parts: vec![history::Part { start, seconds: minutes * 60 }] }
    };
    let sessions: Vec<_> = match new {
        true => vec![session(0, 0, 100)],
        // Every third or so day without any, and one game more often than the others.
        false => (0..95)
            .filter(|day| day * 7 % 10 > 2)
            .flat_map(|day| {
                let other = 1 + (day * 5 % 4) as usize;
                [session(day, 4, 30 + day * 37 % 95), session(day, other, 20 + day * 53 % 130)]
            })
            .collect(),
    };
    app.receive(Msg::History(History::of(sessions)));
    let games = app.games.clone();
    app.receive(Msg::Library(games));
    if new {
        return;
    }
    let thoughts = [
        (1, 10, 14, "Best one I played this year."),
        (2, 9, 84, ""),
        (3, 7, 188, "Good with friends"),
        (5, 8, 420, ""),
    ];
    for (at, halves, ago, note) in thoughts {
        let Some((id, _)) = ids.get(at) else { continue };
        app.config.put_on(id, Shelf::Finished, today - ago * 86_400);
        app.config.rate(id, Rating::from_halves(halves));
        app.config.write_note(id, note);
    }
    for (at, shelf) in [(4, Shelf::Playing), (6, Shelf::Backlog), (7, Shelf::Backlog)] {
        if let Some((id, _)) = ids.get(at) {
            app.config.put_on(id, shelf, today);
        }
    }
    app.fill_you();
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Made-up achievements of the selected game, or what is said without any.
fn achieved(app: &mut App, value: &str) {
    let Some(id) = app.game().map(|game| game.id.clone()) else { return };
    let answer = match value {
        "loading" => {
            app.page.yours.forget(&id);
            return app.touch();
        }
        "nokey" => Achievements::NotSetUp,
        "private" => Achievements::Private,
        "none" => Achievements::None,
        "refused" => Achievements::Refused("Steam does not accept your key any more.".into()),
        "offline" => Achievements::Unavailable("Could not reach Steam. Check your internet connection.".into()),
        _ => {
            let (count, folder) = value.split_once(':').unwrap_or((value, ""));
            Achievements::Known(made_up(app, count.parse().unwrap_or(240), Path::new(folder)))
        }
    };
    app.receive(Msg::Achievements(id, answer));
}

fn made_up(app: &mut App, count: usize, folder: &Path) -> Vec<Achievement> {
    let list = std::fs::read(folder.join("ach.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let list: Vec<[String; 4]> =
        list.unwrap_or_else(|| vec![["m0.jpg", "Ghost", "Survive for 60s", "95.8"].map(String::from)]);
    let unlocked = count * 2 / 5;
    let mut all: Vec<_> = (0..count)
        .map(|at| {
            let [file, name, about, share] = &list[at % list.len()];
            let unlocked = at < unlocked;
            // Steam has a grey picture for those that are locked.
            let file = if unlocked { file.clone() } else { file.replacen('m', "g", 1) };
            let round = (at / list.len()) as f32;
            Achievement {
                name: if round > 0.0 { format!("{name} {}", round + 1.0) } else { name.clone() },
                description: about.clone(),
                icon: folder.join(file).display().to_string(),
                hidden: at % 9 == 8,
                unlocked,
                when: unlocked.then(|| now() - at as u64 * 130_000),
                share: Some(share.parse::<f32>().unwrap_or(50.0) * 0.8_f32.powf(round)),
            }
        })
        .collect();
    all[unlocked..].sort_by(|a, b| b.share.unwrap_or(0.0).total_cmp(&a.share.unwrap_or(0.0)));
    // They are on this computer already, so nothing is fetched.
    let pictures = all.iter().map(|one| (one.icon.clone(), Some(one.icon.clone().into()))).collect();
    app.receive(Msg::Pictures(pictures));
    all
}

fn played(id: &str, count: u64) -> History {
    let hours = [0.6, 1.8, 0.9, 2.4, 1.2, 0.4, 3.7, 1.5, 0.8, 2.1, 1.1, 0.3, 1.9, 1.4];
    History::of((0..count).map(|at| PlaySession {
        id: id.into(),
        title: String::new(),
        parts: vec![Part {
            start: now() - (count - at) * 2 * 86_400,
            seconds: (hours[(at % 14) as usize] * 3600.0) as u64,
        }],
    }))
}

/// Made-up hours for the selected game, since the real ones need keys.
fn hours(id: String) -> Msg {
    let times =
        BeatTimes { main: Some(15.0), extras: Some(23.4), complete: Some(38.0), source: "IGDB".into(), url: None };
    Msg::Beat(id, Beat { times: Some(times), link: String::new() })
}

fn needs(id: String, unsure: bool) -> Msg {
    let need = |name: &str, ready, hint: &str| Requirement { name: name.into(), ready, hint: hint.into() };
    if unsure {
        let hint = "Dump it from your own PlayStation 2 and add it in the emulator's settings.";
        return Msg::Needs(id, ["DOSBox", "BIOS", "Firmware"].map(|name| need(name, None, hint)).to_vec());
    }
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
