use super::*;
use crate::testing::process;

fn game(source: Source, launch: LaunchTarget, dir: Option<&str>) -> Game {
    Game { install_dir: dir.map(Into::into), ..Game::new("x", "Cake", source, launch) }
}

fn uri(source: Source, uri: &str, dir: Option<&str>) -> Signs {
    Signs::of(&game(source, LaunchTarget::Uri(uri.into()), dir), None)
}

fn at(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn child(pid: u32) -> Watch {
    Watch::new(Signs { child: Some(Starter::new(pid, Some(pid.into()))), ..Signs::default() }, &[])
}

#[test]
fn own_program_runs_until_it_closes() {
    let mut watch = child(10);
    let running = [process(10, 1, "/games/cake")];
    assert_eq!(watch.look(at(0), true, &running), Stage::Running);
    assert_eq!(watch.look(at(60), true, &running), Stage::Running);
    assert_eq!(watch.look(at(61), false, &[]), Stage::Running, "it may be restarting");
    assert_eq!(watch.look(at(63), false, &[]), Stage::Ended(at(60)));
}

#[test]
fn follows_a_launcher_that_hands_over() {
    let mut watch = child(10);
    watch.look(at(0), true, &[process(10, 1, "launcher")]);
    watch.look(at(1), true, &[process(10, 1, "launcher"), process(11, 10, "middle"), process(12, 11, "cake")]);
    // The launcher has closed, and the system adopted what it started.
    assert_eq!(watch.look(at(100), false, &[process(12, 1, "cake")]), Stage::Running);
    assert_eq!(watch.look(at(104), false, &[]), Stage::Ended(at(100)));
}

#[test]
fn finds_programs_of_a_closed_launcher_by_group() {
    let mut watch = child(10);
    watch.look(at(0), true, &[process(10, 1, "launcher")]);
    let late = Process { group: 10, ..process(12, 1, "cake") };
    assert_eq!(watch.look(at(50), false, &[late]), Stage::Running);
}

#[test]
fn a_short_gap_is_a_restart() {
    let mut watch = child(10);
    watch.look(at(0), true, &[process(10, 1, "cake")]);
    watch.look(at(30), true, &[process(10, 1, "cake")]);
    assert_eq!(watch.look(at(32), false, &[]), Stage::Running);
    let again = Process { group: 10, ..process(20, 1, "cake") };
    assert_eq!(watch.look(at(32), false, std::slice::from_ref(&again)), Stage::Running);
    assert_eq!(watch.look(at(90), false, &[again]), Stage::Running);
    assert_eq!(watch.look(at(94), false, &[]), Stage::Ended(at(90)));
}

#[test]
fn a_failed_start_is_told_soon() {
    let mut watch = child(10);
    watch.look(at(0), true, &[process(10, 1, "cake")]);
    watch.failed = true;
    assert_eq!(watch.look(at(1), false, &[]), Stage::Ended(at(0)));
}

#[test]
fn waits_for_the_window_of_a_program_that_ran_already() {
    let mut watch = child(10);
    watch.window = Some(false);
    watch.look(at(0), true, &[process(10, 1, "cake")]);
    assert_eq!(watch.look(at(8), false, &[]), Stage::Running);
    // Its window opens, and closes later.
    assert_eq!(watch.look(at(9), true, &[]), Stage::Running);
    watch.window = Some(true);
    assert_eq!(watch.look(at(70), true, &[]), Stage::Running);
    assert!(watch.unchanged(at(71), true, |_, _| false));
    assert_eq!(watch.look(at(75), false, &[]), Stage::Ended(at(71)));

    let mut unknown = Watch::new(Signs::default(), &[]);
    unknown.window = Some(false);
    assert_eq!(unknown.look(at(1), false, &[]), Stage::Starting);
}

#[test]
fn is_back_soon_after_the_window_was_closed() {
    let mut watch = child(10);
    watch.window = Some(true);
    watch.look(at(4), true, &[process(10, 1, "cake")]);
    assert_eq!(watch.look(at(5), false, &[]), Stage::Ended(at(4)));
}

#[test]
fn a_program_can_be_gone_before_the_first_look() {
    assert_eq!(child(10).look(at(3), false, &[]), Stage::Ended(at(0)));
}

#[test]
fn looks_at_everything_only_when_needed() {
    let mut watch = child(10);
    let cake = [process(10, 1, "cake")];
    watch.look(at(0), true, &cake);
    assert!(!watch.unchanged(at(5), false, |_, _| true), "it may still hand over");
    watch.look(at(40), true, &cake);
    assert!(watch.unchanged(at(45), false, |pid, started| (pid, started) == (10, 10)));
    assert!(!watch.unchanged(at(46), false, |_, _| false));
    assert!(!watch.unchanged(at(51), false, |_, _| true), "a full look is due");
    assert_eq!(watch.look(at(47), false, &[]), Stage::Running);
    assert_eq!(watch.look(at(48), false, &[]), Stage::Ended(at(45)));
}

#[test]
fn a_browser_left_open_is_not_the_game() {
    let mut watch = child(10);
    watch.look(at(0), true, &[process(10, 1, "cake")]);
    let left = [Process { group: 10, ..process(11, 1, "/usr/lib/firefox/firefox|https://example.com") }];
    watch.look(at(20), true, &left);
    assert_eq!(watch.look(at(30), false, &left), Stage::Ended(at(20)));
}

#[test]
fn a_reused_process_id_has_no_children() {
    let mut watch = child(10);
    watch.look(at(0), true, &[process(10, 1, "cake")]);
    let other = [Process { started: 500, ..process(10, 1, "other") }, Process { started: 501, ..process(11, 10, "x") }];
    assert_eq!(watch.look(at(30), false, &other), Stage::Ended(at(0)));
}

#[test]
fn steam_games_carry_their_number() {
    let reaper = "/home/me/.local/share/Steam/ubuntu12_32/reaper|SteamLaunch|AppId=620|--|/games/Portal 2/portal2.sh";
    assert!(is_steam_game(&process(5, 1, reaper), 620));
    assert!(!is_steam_game(&process(5, 1, reaper), 62));
    let setup = format!("{reaper}|/games/legacycompat/iscriptevaluator.exe");
    assert!(!is_steam_game(&process(5, 1, &setup), 620));

    assert_eq!(steam_id("steam://rungameid/620"), Some(620));
    assert_eq!(steam_id("steam://rungameid/9223372041183297536"), Some(2_147_483_649));
    assert_eq!(steam_id("heroic://launch/gog/1"), None);
}

#[test]
fn waits_for_a_store_that_updates_first() {
    let mut watch = Watch::new(uri(Source::Epic, "heroic://launch/legendary/Quail", Some("/games/epic/Quail")), &[]);
    let store = process(3, 1, "heroic|heroic://launch/legendary/Quail");
    let setup = process(5, 3, "/games/epic/Quail/setup");
    assert_eq!(watch.look(at(5), false, std::slice::from_ref(&store)), Stage::Starting);
    assert_eq!(watch.look(at(100), false, std::slice::from_ref(&store)), Stage::Slow);
    assert_eq!(watch.look(at(300), false, &[store.clone(), setup]), Stage::Running);
    // It ended after a moment, so it may only have been a step on the way.
    assert_eq!(watch.look(at(308), false, std::slice::from_ref(&store)), Stage::Running);
    assert_eq!(watch.look(at(313), false, &[store]), Stage::Ended(at(0)));
}

fn steam() -> Signs {
    Signs { steam: Some(620), ..Signs::default() }
}

#[test]
fn a_steam_game_is_over_with_its_wrapper() {
    let wrapper = process(5, 3, "reaper|SteamLaunch|AppId=620|--|portal2.sh");
    let mut watch = Watch::new(steam(), &[]);
    assert_eq!(watch.look(at(5), false, &[wrapper.clone(), process(6, 5, "portal2")]), Stage::Running);
    // The game restarts itself inside the wrapper, and that can take a while.
    assert_eq!(watch.look(at(9), false, std::slice::from_ref(&wrapper)), Stage::Running);
    assert_eq!(watch.look(at(40), false, &[wrapper, process(7, 5, "portal2")]), Stage::Running);
    // Steam itself starts it again.
    let again = process(9, 3, "reaper|SteamLaunch|AppId=620|--|portal2.sh");
    assert_eq!(watch.look(at(42), false, &[]), Stage::Running);
    assert_eq!(watch.look(at(42), false, &[again]), Stage::Running);
    let left = process(7, 1, "portal2");
    assert_eq!(watch.look(at(45), false, &[left]), Stage::Ended(at(37)));

    let mut short = Watch::new(steam(), &[]);
    short.look(at(5), false, &[process(5, 3, "reaper|SteamLaunch|AppId=620|--|portal2.sh")]);
    assert_eq!(short.look(at(8), false, &[]), Stage::Ended(at(0)));
}

#[test]
fn joins_a_game_that_already_runs() {
    let running = [process(5, 3, "reaper|SteamLaunch|AppId=620|--|portal2.sh")];
    let mut watch = Watch::new(steam(), &running);
    assert!(watch.joined);
    assert_eq!(watch.look(at(0), false, &running), Stage::Running);
    assert_eq!(watch.look(at(4), false, &running), Stage::Running);
    assert_eq!(watch.look(at(7), false, &[]), Stage::Ended(TOO_SHORT), "not a failed start");

    let other = [process(5, 3, "reaper|SteamLaunch|AppId=10|--|hl.sh")];
    assert!(!Watch::new(steam(), &other).joined);
}

#[test]
fn gives_up_on_a_game_that_never_appears() {
    let mut watch = Watch::new(Signs { steam: Some(620), ..Signs::default() }, &[]);
    assert_eq!(watch.look(GIVE_UP, false, &[]), Stage::Missing);
    let mut unknown = Watch::new(Signs::default(), &[]);
    assert_eq!(unknown.look(at(0), false, &[]), Stage::Unknown);
    assert!(Stage::Unknown.is_final() && Stage::Missing.is_final() && !Stage::Slow.is_final());
}

#[test]
fn steam_games_are_recognised_without_processes() {
    let mut watch = Watch::new(Signs { steam: Some(620), ..Signs::default() }, &[]);
    assert_eq!(watch.look(at(20), true, &[]), Stage::Running);
    assert_eq!(watch.look(at(60), true, &[]), Stage::Running);
    assert_eq!(watch.look(at(64), false, &[]), Stage::Ended(at(40)));
}

#[test]
fn recognises_the_install_folder() {
    let folder = "/games/quail quest";
    for inside in ["/games/Quail Quest/bin/quail", r"Z:\games\Quail Quest\quail.exe"] {
        assert!(is_inside(inside, folder), "{inside}");
    }
    for outside in ["/games/Quail Quest 2/quail", "/games/quail quest", "--dir=/games", ""] {
        assert!(!is_inside(outside, folder), "{outside}");
    }
    assert!(is_inside(r"C:\Games\Quail\q.exe", "/home/me/prefix/drive_c/games/quail"));
    assert!(is_inside(r"D:\Epic\Quail\q.exe", "d:/epic/quail"));
}

#[test]
fn programs_already_open_in_the_folder_do_not_count() {
    let signs = uri(Source::Epic, "heroic://launch/legendary/Quail", Some("/games/epic/Quail"));
    let files = process(4, 1, "dolphin|/games/epic/Quail/saves");
    let mut watch = Watch::new(signs, std::slice::from_ref(&files));
    assert_eq!(watch.look(at(1), false, std::slice::from_ref(&files)), Stage::Starting);
    let game = process(9, 1, "wine|/games/epic/Quail/quail.exe");
    assert_eq!(watch.look(at(9), false, &[files, game]), Stage::Running);
}

#[test]
fn signs_depend_on_the_store() {
    let known = |source, address, dir| uri(source, address, dir).any();
    assert!(known(Source::Steam, "steam://rungameid/10", None));
    assert!(known(Source::Lutris, "lutris:rungameid/1", None));
    assert!(known(Source::Epic, "heroic://launch/legendary/Quail", Some("/games/epic/Quail")));
    assert!(!known(Source::Epic, "heroic://launch/legendary/Quail", None));
    // Far too many programs run from here.
    assert!(!known(Source::Ubisoft, "uplay://launch/1/0", Some("/")));

    // Shortcuts in Steam can name a system folder.
    for shared in ["C:/Windows", "C:/Windows/System32", "D:/WINDOWS/System32/", "/usr/bin"] {
        let signs = uri(Source::Ubisoft, "uplay://launch/1/0", Some(shared));
        assert_eq!(signs, Signs::default(), "{shared}");
    }
    assert!(known(Source::Ubisoft, "uplay://launch/1/0", Some("C:/Windows Games/Cake")));

    let local = LaunchTarget::Exe { path: "/home/me/Downloads/cake".into(), args: vec![] };
    let signs = Signs::of(&game(Source::Local, local, Some("/home/me/Downloads/stuff")), Some(Starter::new(7, None)));
    let home = Some("/home/me/downloads".into());
    assert_eq!(signs, Signs { child: Some(Starter::new(7, None)), home, ..Signs::default() });
    // Every other program is there as well.
    let shared = LaunchTarget::Exe { path: "/usr/bin/cake".into(), args: vec![] };
    assert_eq!(Signs::of(&game(Source::Local, shared, None), None), Signs::default());
}

#[test]
fn lutris_names_its_wrapper_after_the_game() {
    let mut watch = Watch::new(uri(Source::Lutris, "lutris:rungameid/1", None), &[]);
    assert_eq!(watch.look(at(1), false, &[process(4, 1, "lutris-wrapper: Pie")]), Stage::Starting);
    assert_eq!(watch.look(at(2), false, &[process(5, 1, "lutris-wrapper: Cake")]), Stage::Running);
}

/// Uses real programs that only wait.
#[cfg(target_os = "linux")]
#[test]
fn follows_a_real_program_to_its_child() {
    use std::process::Command;
    // The first program ends at once, and leaves another one running for a moment.
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 0.7 & exit 0"]);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let game = game(Source::Local, LaunchTarget::Exe { path: "sh".into(), args: vec![] }, None);
    let before = Before::now(&game);
    let mut session = Session::new(&game, command.spawn().unwrap(), before, None);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(session.look(), Stage::Running);
    let seen = session.watch.seen.unwrap().1;
    assert!(session.child.is_none(), "the first program has ended");
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(session.look(), Stage::Running, "still in the short wait for a restart");
    assert_eq!(session.watch.seen.unwrap().1, seen);
}

#[cfg(target_os = "linux")]
#[test]
fn is_over_once_it_was_stopped() {
    let dir = crate::testing::TempDir::new("stopped");
    let script = dir.program("cake.sh");
    std::fs::write(&script, "#!/bin/sh\nsleep 5\ntouch \"$0.done\"\n").unwrap();
    let game = game(Source::Local, LaunchTarget::Exe { path: script.clone(), args: vec![] }, None);
    let mut command = std::process::Command::new(&script);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let before = Before::now(&game);
    let mut session = Session::new(&game, command.spawn().unwrap(), before, None);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(session.look(), Stage::Running);
    assert_eq!(session.stopper().ask(), Ok(1));
    std::thread::sleep(Duration::from_millis(300));
    assert!(matches!(session.look(), Stage::Ended(_)), "its timer still runs");
}

#[test]
fn finds_minecraft_behind_its_launcher() {
    let launch = LaunchTarget::Exe { path: "prismlauncher".into(), args: vec!["--launch".into(), "Cubes".into()] };
    let signs = Signs::of(&game(Source::Minecraft, launch, Some("/home/me/prism/instances/Cubes")), None);
    let mut watch = Watch::new(signs, &[]);
    let launcher = process(7, 1, "prismlauncher|--launch|Cubes");
    assert_eq!(watch.look(at(9), false, std::slice::from_ref(&launcher)), Stage::Starting);
    let java =
        |name: &str| process(9, 7, &format!("java|-Djava.library.path=/home/me/prism/instances/{name}/natives|-cp"));
    assert_eq!(watch.look(at(20), false, &[java("Cubes 2")]), Stage::Starting);
    assert_eq!(watch.look(at(30), false, &[launcher.clone(), java("Cubes")]), Stage::Running);
    assert_eq!(watch.look(at(90), false, &[launcher.clone(), java("Cubes")]), Stage::Running);
    assert_eq!(watch.look(at(100), false, &[launcher]), Stage::Ended(at(60)));
}

#[test]
fn sees_games_that_were_started_elsewhere() {
    let exe = |path: &str| LaunchTarget::Exe { path: path.into(), args: vec![] };
    let own = game(Source::Local, exe("/games/Cake.exe"), Some("/games"));
    assert!(runs_among(&own, &[process(5, 1, "Z:\\games\\cake.exe")]));
    assert!(runs_among(&own, &[process(5, 1, "wine|/games/Cake.exe")]));
    assert!(!runs_among(&own, &[process(5, 1, "/games/other"), process(0, 0, "")]));
    let steam = game(Source::Steam, LaunchTarget::Uri("steam://rungameid/10".into()), Some("/steam/common/Cake"));
    assert!(!runs_among(&steam, &[process(5, 1, "bash")]));
    #[cfg(target_os = "linux")]
    assert!(runs_among(&steam, &[process(5, 1, "reaper|SteamLaunch|AppId=10")]));
}

#[cfg(target_os = "linux")]
#[test]
fn says_what_the_store_does_and_waits_for_it() {
    let start = Start::default();
    start.follow(true, true);
    start.tell(Wait::Shaders(None));
    assert_eq!(waits(Stage::Missing, &start, true), Stage::Waiting(Wait::Shaders(None)));
    start.tell(Wait::Question);
    assert_eq!(waits(Stage::Slow, &start, true), Stage::Waiting(Wait::Question));
    start.tell(Wait::Steam);
    assert_eq!(waits(Stage::Missing, &start, true), Stage::Missing);
    assert_eq!(waits(Stage::Slow, &start, true), Stage::Slow);
    // The game runs before its window is there.
    assert_eq!(waits(Stage::Running, &start, true), Stage::Opening);
    assert_eq!(waits(Stage::Running, &start, false), Stage::Running);
    let ended = Stage::Ended(Duration::from_secs(70));
    assert_eq!((waits(ended, &start, true), waits(ended, &start, false)), (Stage::Missing, ended));
    // Without a watch for the window.
    start.stop_looking();
    assert_eq!(waits(Stage::Running, &start, true), Stage::Running);
    start.window_seen();
    assert_eq!(waits(ended, &start, true), ended);
    assert!(start.went_well());
    start.fail();
    assert!(!start.went_well());
    assert_eq!(waits(Stage::Starting, &start, true), Stage::Missing);
}
