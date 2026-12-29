use super::*;
use crate::{state::yours_tests, testing::go};
use onlauncher_core::{achievements::Achievements, library::Cannot};

/// The options of a game with known abilities.
pub fn open(launch: LaunchTarget, source: Source, no: Option<Cannot>) -> App {
    let mut app = yours_tests::page(Achievements::None, 0);
    let mut game = app.games[0].clone();
    (game.launch, game.source) = (launch, source);
    app.receive(Msg::Library(vec![game.clone()]));
    app.open_options(&Worker::default());
    let able = || no.clone().map_or(Ok(()), Err);
    let abilities = Abilities {
        way: library::way(&game),
        extras: able(),
        gamemode: able(),
        gamescope: able(),
        windows: matches!(game.launch, LaunchTarget::Exe { .. }),
    };
    let runners = vec![Runner { name: "GE-Proton10-1".into(), path: "/none/ge".into() }];
    app.receive(Msg::Options(game.id, News::Known { abilities, runners, emulators: vec![], shortcut: false }));
    app
}

pub fn own() -> App {
    open(LaunchTarget::Exe { path: "/none/cake.exe".into(), args: vec![] }, Source::Local, None)
}

fn at(app: &App) -> (Section, bool, Row) {
    let options = app.options.as_ref().unwrap();
    (options.section, options.inside, options.row())
}

#[test]
#[cfg(target_os = "linux")]
fn the_time_is_only_said_when_somebody_wants_that() {
    let mut app = own();
    let id = app.options.as_ref().unwrap().game.id.clone();
    assert_eq!(app.control(Row::Remind), Control::Choice("Off".into()));
    app.act(Action::Option(Spot::Part(Row::Remind, 1)), &Worker::default());
    app.act(Action::Option(Spot::Part(Row::Remind, 1)), &Worker::default());
    assert_eq!(app.control(Row::Remind), Control::Choice("After 1 hour".into()));
    assert_eq!(app.config.start(&id).remind, Some(60));
    go(&mut app, &[Action::Shelf]);
    assert!(app.config.start(&id).is_usual());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "about Linux")]
fn a_program_has_everything_and_x_puts_it_back() {
    use Action::{Accept, Back, Down, Left, Right, Shelf};
    let mut app = own();
    go(&mut app, &[Down, Right, Down]);
    assert_eq!(at(&app), (Section::Picture, true, Row::Limit));
    go(&mut app, &[Right, Right, Down, Right, Down, Accept]);
    let id = app.options.as_ref().unwrap().game.id.clone();
    let chosen = app.config.start(&id);
    assert_eq!(chosen.gamescope, Some(Gamescope { width: 1280, height: 720, fps: 40 }));
    assert!(chosen.gamemode && app.is_set(Row::Performance));
    go(&mut app, &[Shelf, Action::Up, Shelf, Action::Up, Shelf]);
    assert!(app.config.start(&id).is_usual());
    // Left at the end of the slider has no effect. Back leaves the panel, then the options.
    go(&mut app, &[Left]);
    assert_eq!(at(&app), (Section::Picture, true, Row::Limit));
    go(&mut app, &[Back]);
    assert!(!at(&app).1);
    go(&mut app, &[Down, Right, Right]);
    assert_eq!(app.config.start(&id).runner, Some("/none/ge".into()));
    go(&mut app, &[Back, Back]);
    assert!(app.options.is_none() && app.page_open);
}

#[test]
fn words_are_written_and_checked() {
    let mut app = own();
    go(&mut app, &[Action::Accept, Action::Accept]);
    app.typed("-windowed \"two words\"");
    go(&mut app, &[Action::Play]);
    assert_eq!(app.chosen().args, ["-windowed", "two words"]);
    go(&mut app, &[Action::Down, Action::Accept]);
    app.typed("/none/there");
    go(&mut app, &[Action::Play]);
    assert!(app.chosen().beside.is_none() && app.toast.is_some());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "about Linux")]
fn stores_and_anticheat_have_their_limits() {
    let steam = LaunchTarget::Uri("steam://rungameid/7".into());
    let mut app = open(steam.clone(), Source::Steam, None);
    assert_eq!(app.control(Row::Args), Control::Button("Set in Steam"));
    go(&mut app, &[Action::Down, Action::Right, Action::Down, Action::Right]);
    assert!(app.chosen().is_usual());
    let mut app = open(steam, Source::Steam, Some(Cannot::Protected("BattlEye".into())));
    assert_eq!(app.stopped(Row::Numbers).as_deref(), Some("Left as it is, because it uses BattlEye"));
    go(&mut app, &[Action::Down, Action::Accept, Action::Accept]);
    assert!(app.chosen().is_usual());
    let app = open(LaunchTarget::Uri("epic://cake".into()), Source::Epic, None);
    assert_eq!(app.options.as_ref().unwrap().rows_of(Section::Picture), [Row::Numbers]);
    let app = open(LaunchTarget::Uri(String::new()), Source::Minecraft, None);
    assert!(app.options.is_none());
}

#[test]
fn no_game_starts_while_saves_are_restored() {
    let mut app = own();
    let id = app.options.as_ref().unwrap().game.id.clone();
    app.saving = vec![id.clone()];
    go(&mut app, &[Action::Play]);
    assert!(app.options.is_some() && !app.launching && app.playing.is_none());
    assert!(app.toast.as_ref().is_some_and(|(words, _)| words.contains("being copied")));
    // This stays the same when the options are closed and opened again.
    go(&mut app, &[Action::Back]);
    app.open_options(&Worker::default());
    app.options.as_mut().unwrap().saves = Some(Err("No.".into()));
    assert_eq!(app.stopped(Row::Restore).as_deref(), Some("Copying"));
    go(&mut app, &[Action::Play]);
    assert!(!app.launching);
    app.receive(Msg::Options(id.clone(), News::Restored(Ok(None), false)));
    assert!(
        app.saving.is_empty() && app.toast.as_ref().is_some_and(|(words, _)| words.contains("too old to be checked"))
    );
    // And the other way around.
    app.playing = Some(id);
    assert!(app.stopped(Row::Restore).is_some_and(|words| words.starts_with("Close")));
    app.playing = None;
    go(&mut app, &[Action::Play]);
    assert!(app.launching);
}

#[test]
fn a_program_closes_only_after_two_presses() {
    let mut app = own();
    let id = app.options.as_ref().unwrap().game.id.clone();
    assert!(!app.options.as_ref().unwrap().rows_of(Section::Start).contains(&Row::Crowd), "not while there is room");
    let desk = app.quick.desk.clone();
    app.receive(Msg::Options(id, News::Crowd(desk.crowd())));
    assert_eq!(app.words(Row::Crowd), "Only 3.2 GB of memory is free");
    let options = app.options.as_mut().unwrap();
    (options.section, options.inside, options.row) = (Section::Start, true, Some(Row::Crowd));
    let running = || desk.crowd().unwrap().programs.len();
    // The first answer to the question changes nothing.
    go(&mut app, &[Action::Accept, Action::Accept, Action::Accept]);
    assert!(app.choices.is_none() && app.toast.is_none());
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(running(), 2);
    go(&mut app, &[Action::Accept, Action::Accept, Action::Down, Action::Accept]);
    assert!(app.toast.as_ref().is_some_and(|(words, _)| crate::words::say(words) == "Firefox was asked to close"));
    let since = std::time::Instant::now();
    while running() > 1 && since.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(desk.crowd().unwrap().programs[0].name, "blender");
    assert!(app.options.is_some());
}

#[test]
fn a_copy_comes_back_only_after_a_question() {
    let mut app = own();
    let id = app.options.as_ref().unwrap().game.id.clone();
    let saves = Saves { places: vec!["/none/saves".into()], changed: None };
    let copy =
        |at| Backup { folder: "/none/copy".into(), at, reason: Reason::Asked, files: 2, bytes: 9, checked: true };
    app.receive(Msg::Options(id, News::Saves(Ok(saves), vec![copy(1_800_000_000), copy(1_700_000_000)])));
    let options = app.options.as_mut().unwrap();
    (options.section, options.inside, options.row, options.looked) = (Section::Saves, true, Some(Row::Restore), true);
    go(&mut app, &[Action::Right, Action::Accept]);
    assert_eq!(app.control(Row::Restore), Control::Asked(0));
    // The first answer changes nothing, and so does going back.
    go(&mut app, &[Action::Accept]);
    assert!(app.saving.is_empty());
    go(&mut app, &[Action::Accept, Action::Right, Action::Back]);
    assert!(app.saving.is_empty() && app.options.as_ref().unwrap().asked.is_none());
    assert_eq!(app.options.as_ref().unwrap().backup, 1);
    go(&mut app, &[Action::TabStep(1), Action::Left]);
    assert_eq!((app.options.is_some(), app.options.as_ref().unwrap().backup), (true, 0));
}
