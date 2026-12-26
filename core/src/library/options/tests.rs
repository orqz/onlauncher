use super::*;
use crate::emulators::host::{TempDir, test_host};

fn game(launch: LaunchTarget) -> Game {
    Game {
        id: "x".into(),
        title: "Cake".into(),
        source: Source::Local,
        platform: "PC".into(),
        launch,
        install_dir: None,
        steam_appid: None,
        cover: None,
        hero: None,
        logo: None,
        playtime: None,
        last_played: None,
        original: None,
    }
}

fn with(options: StartOptions) -> Config {
    let mut config = Config::default();
    config.set_start("x", options);
    config
}

fn clear(_: &Game) -> Verdict {
    Verdict::Clear
}

fn protected(_: &Game) -> Verdict {
    Verdict::Protected("BattlEye".into())
}

fn texts(args: &[OsString]) -> Vec<&str> {
    args.iter().map(|arg| arg.to_str().unwrap()).collect()
}

fn var<'a>(plan: &'a Plan, name: &str) -> Option<&'a str> {
    plan.env.iter().find(|(known, _)| known == name).and_then(|(_, value)| value.to_str())
}

fn everything(dir: &TempDir) -> StartOptions {
    StartOptions {
        args: vec!["-skip intro".into()],
        env: [("A".into(), "b c".into()), ("bad name".into(), "x".into())].into(),
        gamemode: true,
        gamescope: Some(Gamescope { width: 1280, height: 720, fps: 60 }),
        beside: Some(dir.program("tools/timer")),
        ..Default::default()
    }
}

#[test]
fn wraps_in_the_right_order() {
    let dir = TempDir::new("options-order");
    let host = test_host(&dir.0);
    let path = dir.program("games/cake");
    for tool in ["gamescope", "gamemoderun"] {
        dir.program(&format!("bin/{tool}"));
    }
    let game = game(LaunchTarget::Exe { path: path.clone(), args: vec!["own".into()] });
    let made = plan(&game, &with(everything(&dir)), &host, clear).unwrap();
    assert_eq!(made.game.program, dir.0.join("bin/gamescope"));
    let (gamemode, path) = (dir.0.join("bin/gamemoderun"), path.to_str().unwrap().to_owned());
    let wanted =
        ["-f", "-w", "1280", "-h", "720", "-r", "60", "--", gamemode.to_str().unwrap(), &path, "own", "-skip intro"];
    assert_eq!(texts(&made.game.args), wanted);
    assert_eq!(made.env, [("A".into(), "b c".into())]);
    assert_eq!(made.beside.unwrap().program, dir.0.join("tools/timer"));
    assert_eq!(made.note, None);
}

#[test]
fn leaves_games_with_anticheat_alone() {
    let dir = TempDir::new("options-anticheat");
    let host = test_host(&dir.0);
    let path = dir.program("games/cake");
    for tool in ["gamescope", "gamemoderun"] {
        dir.program(&format!("bin/{tool}"));
    }
    let game = game(LaunchTarget::Exe { path: path.clone(), args: vec![] });
    let unknown = |_: &Game| Verdict::Unknown;
    for check in [protected as fn(&Game) -> Verdict, unknown] {
        let made = plan(&game, &with(everything(&dir)), &host, check).unwrap();
        assert_eq!((made.game.program, texts(&made.game.args)), (path.clone(), vec!["-skip intro"]));
        assert!(made.env.is_empty() && made.beside.is_none() && made.note.is_some());
        let can = abilities_on(&game, &host, check);
        assert!(can.extras.is_err() && can.gamemode.is_err() && can.gamescope.is_err());
    }
}

#[test]
fn stores_get_no_options() {
    let dir = TempDir::new("options-store");
    let host = test_host(&dir.0);
    let opener = dir.program("bin/xdg-open");
    let steam = game(LaunchTarget::Uri("steam://rungameid/10".into()));
    let made = plan(&steam, &with(everything(&dir)), &host, clear).unwrap();
    assert_eq!((made.game.program, texts(&made.game.args)), (opener, vec!["steam://rungameid/10"]));
    assert!(made.env.is_empty() && made.beside.is_none());
    let heroic = game(LaunchTarget::Uri("heroic://launch/legendary/a".into()));
    assert_eq!((way(&steam), way(&heroic)), (Way::Steam, Way::Store));
    assert!(abilities_on(&heroic, &host, clear).extras.is_err());
}

#[test]
fn chooses_proton_wine_and_folder() {
    let dir = TempDir::new("options-proton");
    let host = test_host(&dir.0);
    let exe = dir.file("games/cake.exe", b"MZ");
    let game = game(LaunchTarget::Exe { path: exe.clone(), args: vec![] });
    let wine = dir.program("bin/wine");
    let proton = dir.file("tools/GE-Proton10-2/proton", b"").parent().unwrap().to_owned();
    dir.file("tools/GE-Proton9-20/proton", b"");
    let own = dir.program("wines/wine-9/bin/wine");
    let prefix = dir.0.join("windows/cake");
    let mut options = StartOptions { runner: Some(proton.clone()), prefix: Some(prefix.clone()), ..Default::default() };
    let failed = plan(&game, &with(options.clone()), &host, clear).unwrap_err();
    assert!(failed.contains("umu"));

    let umu = dir.program("bin/umu-run");
    let made = plan(&game, &with(options.clone()), &host, clear).unwrap();
    assert_eq!((made.game.program.clone(), texts(&made.game.args)), (umu, vec![exe.to_str().unwrap()]));
    assert_eq!((var(&made, "PROTONPATH"), var(&made, "WINEPREFIX")), (proton.to_str(), prefix.to_str()));
    assert!(prefix.parent().unwrap().is_dir());

    options.runner = Some(own.clone());
    let made = plan(&game, &with(options.clone()), &host, clear).unwrap();
    assert_eq!((made.game.program.clone(), var(&made, "PROTONPATH")), (own.clone(), None));
    options.runner = Some(dir.0.join("gone"));
    assert!(plan(&game, &with(options), &host, clear).unwrap_err().contains("no longer"));

    let names = |runners: Vec<Runner>| runners.into_iter().map(|runner| runner.name).collect::<Vec<_>>();
    let found = runners_in(&host, &[dir.0.join("tools")], &[dir.0.join("wines")]);
    assert_eq!(found.last(), Some(&Runner { name: "Wine".into(), path: wine }));
    assert_eq!(names(found), ["wine-9", "GE-Proton10-2", "GE-Proton9-20", "Wine"]);
}

#[test]
fn flatpaks_get_variables_as_options() {
    let dir = TempDir::new("options-flatpak");
    let host = test_host(&dir.0);
    dir.program("bin/flatpak");
    std::fs::create_dir_all(dir.0.join("flatpak/org.DolphinEmu.dolphin-emu")).unwrap();
    let rom = dir.file("roms/a.rvz", b"");
    let game = game(LaunchTarget::Rom { path: rom, system: "wii".into() });
    let options = StartOptions { env: [("A".into(), "b".into())].into(), ..Default::default() };
    let made = plan(&game, &with(options), &host, clear).unwrap();
    assert_eq!(texts(&made.game.args[..2]), ["run", "--env=A=b"]);
    assert!(made.env.is_empty());
}

#[test]
fn the_line_for_steam_survives_a_shell() {
    let game = game(LaunchTarget::Uri("steam://rungameid/10".into()));
    let dir = TempDir::new("options-line");
    let host = test_host(&dir.0);
    dir.program("bin/gamescope");
    let options = StartOptions {
        args: vec!["-x".into(), "it's; $(rm)".into()],
        env: [("A".into(), "b c".into())].into(),
        gamemode: true,
        gamescope: Some(Gamescope { fps: 60, ..Default::default() }),
        ..Default::default()
    };
    let can = abilities_on(&game, &host, clear);
    // GameMode is not installed here.
    assert_eq!(steam_line(&options, &can), r"A='b c' gamescope -f -r 60 -- %command% -x 'it'\''s; $(rm)'");
    let can = abilities_on(&game, &host, protected);
    assert_eq!(steam_line(&options, &can), r"-x 'it'\''s; $(rm)'");
    assert_eq!(steam_line(&StartOptions::default(), &can), "");
}

#[test]
fn typed_text_becomes_arguments_and_back() {
    let split = |text: &str| split_args(text).unwrap();
    assert_eq!(split(r#" -a "b c"  d'e f' "" $HOME; "#), ["-a", "b c", "de f", "", "$HOME;"]);
    assert!(split_args("\"open").is_err());
    for args in [vec!["a b", "", "it's", "say \"hi\" it's", "\"", "-x"], vec![]] {
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        assert_eq!(split(&join_args(&args)), args);
    }
    let env = split_env(r#"A=1 B="x y" C="#).unwrap();
    assert_eq!(env, [("A", "1"), ("B", "x y"), ("C", "")].map(|(a, b)| (a.into(), b.into())).into());
    assert_eq!(split_env(&join_env(&env)).unwrap(), env);
    assert!(split_env("1A=2").is_err() && split_env("nothing").is_err());
}
