//! Against a made-up Discord in a folder of its own.
use super::activity::tests::{game, listing};
use super::*;
use crate::model::Source;

#[test]
fn off_without_an_application_or_the_switch() {
    let config = |id: Option<&str>, on| Config {
        discord_app_id: id.map(Into::into),
        discord: Discord { on, ..Discord::default() },
        ..Config::default()
    };
    for id in ["abc", "12 34", "123456789012345678901"] {
        assert!(RichPresence::new(&config(Some(id), true)).is_none());
    }
    assert!(RichPresence::new(&config(Some("123"), false)).is_none());
    assert!(RichPresence::new(&config(Some("123"), true)).is_some());
    assert_eq!(discord_ready(&config(Some(" "), true)), !APPLICATION_ID.is_empty());
    assert!(APPLICATION_ID.bytes().all(|b| b.is_ascii_digit()));
}

#[test]
fn games_hidden_in_the_library_are_hidden_here() {
    let mut config = Config::default();
    config.discord.games.insert("one".into(), Showing::Everything);
    config.library.hidden.insert("one".into());
    assert_eq!(discord_preview(&config, &game(Source::Steam, "Crab")), None);
}

#[test]
fn old_settings_keep_loading() {
    let config: Config =
        serde_json::from_str(r#"{ "discord_app_id": "1", "discord": { "stores": "Title" } }"#).unwrap();
    assert!(config.discord.on && config.discord.stores == crate::model::Showing::Title);
    assert_eq!(serde_json::from_str::<Config>("{}").unwrap().discord, Discord::default());
}

#[cfg(unix)]
mod pretend {
    use super::*;
    use crate::model::Private;
    use crate::testing::TempDir;
    use serde_json::{Value, json};
    use std::os::unix::net::{UnixListener, UnixStream};

    const PATIENCE: Duration = Duration::from_secs(20);

    /// Listens like Discord does.
    struct Server(UnixListener);

    impl Server {
        fn open(dir: &TempDir) -> Self {
            let path = dir.0.join("discord-ipc-0");
            let _ = std::fs::remove_file(&path);
            Self(UnixListener::bind(path).unwrap())
        }

        fn greet(&self) -> UnixStream {
            let (mut client, _) = self.0.accept().unwrap();
            client.set_read_timeout(Some(PATIENCE)).unwrap();
            assert_eq!(pipe::read_frame(&mut client).unwrap(), (0, json!({ "v": 1, "client_id": "123" })));
            pipe::write_frame(&mut client, 1, &json!({ "evt": "READY" })).unwrap();
            client
        }
    }

    fn read_activity(client: &mut UnixStream) -> Value {
        pipe::read_frame(client).unwrap().1["args"]["activity"].take()
    }

    fn answer(client: &mut UnixStream, activity: &Value) {
        pipe::write_frame(client, 1, &json!({ "evt": null, "data": activity })).unwrap();
    }

    fn refuse(client: &mut UnixStream) {
        pipe::write_frame(client, 1, &json!({ "evt": "ERROR", "data": { "code": 4000 } })).unwrap();
    }

    /// Waits until the other side hangs up, and answers what it still sent.
    fn end_connection(client: &mut UnixStream) {
        loop {
            match pipe::read_frame(client) {
                Ok((_, said)) => {
                    // The other side may be gone already.
                    let _ = pipe::write_frame(client, 1, &json!({ "evt": null, "data": said["args"]["activity"] }));
                }
                Err(error) => {
                    let late = matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut);
                    return assert!(!late, "still connected");
                }
            }
        }
    }

    fn start(dir: &TempDir, settings: Discord) -> RichPresence {
        let base = dir.0.clone();
        let world = World {
            places: Box::new(move || pipe::places_in(&base)),
            listing: Box::new(|game| (game.title != "Unlisted").then(|| listing(&game.title))),
            again: Duration::from_millis(100),
            gap: Duration::from_millis(1),
        };
        RichPresence::start("123".into(), settings, world)
    }

    #[test]
    fn shows_and_clears_at_once() {
        let dir = TempDir::new("discord-show");
        let discord = Server::open(&dir);
        let presence = start(&dir, Discord::default());
        presence.play(&game(Source::Steam, "Crab"), 5);
        let mut client = discord.greet();
        let shown = read_activity(&mut client);
        assert_eq!((&shown["name"], &shown["timestamps"]["start"]), (&json!("Crab"), &json!(5)));
        answer(&mut client, &shown);
        // Said again after a while, unchanged.
        assert_eq!(read_activity(&mut client), shown);
        answer(&mut client, &shown);
        presence.clear();
        end_connection(&mut client);
    }

    #[test]
    fn continues_without_what_discord_rejects() {
        let dir = TempDir::new("discord-forms");
        let discord = Server::open(&dir);
        let presence = start(&dir, Discord::default());
        presence.play(&game(Source::Steam, "Crab"), 5);
        let mut client = discord.greet();
        assert_eq!(read_activity(&mut client)["name"], "Crab");
        // Taken, but under the name of the application.
        answer(&mut client, &json!({ "name": "onlauncher" }));
        let second = read_activity(&mut client);
        assert_eq!((&second["name"], &second["details"]), (&Value::Null, &json!("Crab")));
        assert!(second["assets"].is_object());
        refuse(&mut client);
        let third = read_activity(&mut client);
        assert!(third["status_display_type"].is_number());
        assert!(third["assets"].is_null() && third["buttons"].is_null());
        answer(&mut client, &third);
        // What did not work is not tried again.
        assert_eq!(read_activity(&mut client), third);
    }

    #[test]
    fn finds_discord_when_it_starts_later_or_again() {
        let dir = TempDir::new("discord-later");
        let presence = start(&dir, Discord::default());
        presence.play(&game(Source::Steam, "Crab"), 5);
        thread::sleep(Duration::from_millis(150));
        for _ in 0..2 {
            let discord = Server::open(&dir);
            let mut client = discord.greet();
            let shown = read_activity(&mut client);
            assert_eq!(shown["name"], "Crab");
            answer(&mut client, &shown);
        }
    }

    #[test]
    fn private_games_do_not_even_connect() {
        let dir = TempDir::new("discord-private");
        let discord = Server::open(&dir);
        let presence = start(&dir, Discord { browsing: true, ..Discord::default() });
        presence.play(&game(Source::Local, "secret.exe"), 5);
        presence.play(&game(Source::Steam, "Unlisted"), 5);
        thread::sleep(Duration::from_millis(50));
        discord.0.set_nonblocking(true).unwrap();
        assert_eq!(discord.0.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        discord.0.set_nonblocking(false).unwrap();
        presence.browse();
        let mut client = discord.greet();
        let shown = read_activity(&mut client);
        assert_eq!((&shown["name"], &shown["details"]), (&json!("onlauncher"), &json!("Browsing games")));
        answer(&mut client, &shown);
        drop(presence);
        end_connection(&mut client);
    }

    #[test]
    fn a_neutral_line_has_no_other_facts() {
        let dir = TempDir::new("discord-neutral");
        let discord = Server::open(&dir);
        let presence = start(&dir, Discord { private: Private::Neutral, ..Discord::default() });
        presence.play(&game(Source::Local, "secret.exe"), 5);
        let mut client = discord.greet();
        let shown = read_activity(&mut client);
        assert_eq!(shown["name"], "a game");
        assert!(shown["details"].is_null() && shown["buttons"].is_null() && !shown.to_string().contains("secret"));
    }
}
