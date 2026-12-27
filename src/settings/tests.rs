//! Nothing here runs a job, so no file, service or start-up entry of this computer is touched.
use super::*;

fn settings(section: Section) -> App {
    // With a real keyboard, which types into the fields.
    let mut app = App { config: default(), tab: Tab::Settings, gamepad: false, ..default() };
    app.settings.section = section;
    app
}

fn go(app: &mut App, actions: &[Action]) {
    let worker = Worker::default();
    actions.iter().for_each(|action| app.act(*action, &worker));
}

fn fill(app: &mut App, values: [&str; 2]) {
    for value in values.into_iter().filter(|value| !value.is_empty()) {
        app.fill_in(value);
        go(app, &[Action::Accept]);
    }
}

const STEAM: Item = Item::Service(Service::Steam);
const BEAT: Item = Item::Service(Service::Beat);

#[test]
fn the_focus_goes_from_the_menu_to_the_panel_and_back() {
    let mut app = settings(Section::General);
    go(&mut app, &[Action::Down, Action::Down, Action::Down, Action::Down, Action::Right]);
    assert_eq!((app.settings.section, app.settings.inside, app.settings.item()), (Section::Overlay, true, Item::Show));
    go(&mut app, &[Action::Left]);
    assert!(!app.settings.inside && !app.menu);
    go(&mut app, &[Action::Left]);
    assert!(app.menu);
    go(&mut app, &[Action::Right, Action::Back]);
    assert_eq!(app.tab, Tab::Library);
}

#[test]
fn the_volume_goes_in_steps_and_stops_at_the_ends() {
    let mut app = settings(Section::General);
    go(&mut app, &[Action::Right, Action::Down, Action::Down, Action::Down, Action::Right]);
    assert_eq!((app.settings.item(), app.config.sound.volume), (Item::Volume, 0.75));
    app.cue = None;
    go(&mut app, &[Action::Right]);
    assert_eq!(app.cue.take(), Some(Cue::Move));
    go(&mut app, &[Action::Right; 9]);
    app.cue = None;
    go(&mut app, &[Action::Right]);
    assert_eq!((app.config.sound.volume, app.cue), (1.0, Some(Cue::Edge)));
    go(&mut app, &[Action::Set(Spot::Slide(Item::Volume, 33))]);
    assert_eq!(app.config.sound.volume, 0.33);
    assert!(app.settings.unsaved.is_some());
}

#[test]
fn starting_with_the_pc_waits_for_its_answer() {
    let mut app = settings(Section::General);
    let status = |state, note: Option<&str>| autostart::Status { state, note: note.map(String::from) };
    // Nothing is known yet, so nothing can be changed.
    go(&mut app, &[Action::Right, Action::Down, Action::Accept]);
    assert!(app.settings.jobs.is_empty());
    app.hear(News::Autostart(status(autostart::State::Off, None), None));
    go(&mut app, &[Action::Accept, Action::Accept]);
    assert_eq!(app.settings.jobs, [Job::Autostart(Some(true))]);
    assert_eq!(app.settings.control(&app.config, Item::Autostart), Control::Switch(true));

    let note = "Hyprland does not start it. Add this: 'x'";
    app.hear(News::Autostart(status(autostart::State::On, Some(note)), None));
    assert_eq!(app.settings.words(&app.config, Item::Autostart).0, "Hyprland does not start it");
    assert!(app.settings.items().contains(&Item::Command));

    app.hear(News::Autostart(status(autostart::State::Off, None), Some("no".into())));
    assert_eq!(app.settings.control(&app.config, Item::Autostart), Control::Switch(false));
    assert!(app.toast.is_some() && !app.settings.items().contains(&Item::Command));
}

#[test]
fn numbers_are_in_two_lines() {
    let mut app = settings(Section::Overlay);
    go(&mut app, &[Action::Right, Action::Down, Action::Down, Action::Down, Action::Down, Action::Down]);
    assert_eq!((app.settings.item(), app.settings.chip), (Item::Numbers, LINE));
    go(&mut app, &[Action::Accept]);
    assert!(!app.config.overlay.video_memory);
    go(&mut app, &[Action::Up, Action::Accept, Action::Right]);
    // The frame time goes with the frame rate, and brings it back.
    let Control::Numbers(on) = app.settings.control(&app.config, Item::Numbers) else { panic!() };
    assert_eq!(on[..2], [false, false]);
    go(&mut app, &[Action::Accept]);
    assert!(app.config.overlay.fps && app.config.overlay.frame_time);
    go(&mut app, &[Action::Up]);
    assert_eq!(app.settings.item(), Item::Size);
}

#[test]
fn choices_stop_at_their_ends() {
    let mut app = settings(Section::Overlay);
    go(&mut app, &[Action::Right, Action::Down, Action::Right, Action::Right]);
    assert!(app.config.overlay.detailed);
    go(&mut app, &[Action::Left, Action::Left]);
    assert!(!app.config.overlay.detailed && app.settings.inside);
    go(&mut app, &[Action::Down, Action::Right, Action::Right, Action::Right, Action::Right]);
    assert_eq!(app.config.overlay.corner, Corner::BottomRight);
    assert!(app.settings.overlay_changed);
}

#[test]
fn a_key_is_asked_for_one_value_at_a_time() {
    let mut app = settings(Section::Connections);
    go(&mut app, &[Action::Right, Action::Accept]);
    assert!(app.filling());
    go(&mut app, &[Action::Accept]);
    assert!(app.settings.field.as_ref().is_some_and(|field| field.problem.is_some()));
    app.fill_in(" not-a-key\n");
    let field = app.settings.field.as_ref().unwrap();
    assert_eq!((field.text.as_str(), field.shown().as_str()), ("not-a-key", "•••••••••"));
    go(&mut app, &[Action::Accept]);
    // The profile is no secret. Going back keeps the key.
    app.fill_in("someone");
    assert_eq!(app.settings.field.as_ref().unwrap().shown(), "someone");
    go(&mut app, &[Action::Back]);
    assert_eq!(app.settings.field.as_ref().unwrap().text, "not-a-key");
    go(&mut app, &[Action::Accept]);
    fill(&mut app, ["someone", ""]);
    assert!(!app.filling());
    assert_eq!(app.config.steam_api_key.as_ref().map(Secret::reveal), Some("not-a-key"));
    assert_eq!(app.config.steam_profile.as_deref(), Some("someone"));
    assert_eq!(app.settings.jobs, [Job::Check(Service::Steam), Job::Rescan]);
    assert!(!format!("{:?}", app.config).contains("not-a-key"));
}

#[test]
fn a_controller_gets_the_keyboard_on_screen() {
    let mut app = settings(Section::Connections);
    app.gamepad = true;
    go(&mut app, &[Action::Right, Action::Accept, Action::Accept]);
    assert!(app.writing.as_ref().is_some_and(|writing| writing.keys && writing.typist.secret));
    // Starts on the h.
    go(&mut app, &[Action::Accept, Action::Play]);
    let field = app.settings.field.as_ref().unwrap();
    assert_eq!((field.text.as_str(), field.stop), ("h", Stop::Done));
    // Leaving changes nothing.
    go(&mut app, &[Action::Up, Action::Accept, Action::Accept, Action::Back]);
    assert!(app.writing.is_none() && app.settings.field.as_ref().is_some_and(|field| field.text == "h"));
}

#[test]
fn an_answer_about_an_older_key_is_ignored() {
    let mut app = settings(Section::Connections);
    app.settings.item = Some(BEAT);
    app.beat.insert("game".into(), None);
    go(&mut app, &[Action::Right, Action::Accept]);
    fill(&mut app, ["first", "secret"]);
    assert!(app.beat.is_empty());
    let old = app.settings.round[Service::Beat as usize];
    assert_eq!(app.settings.control(&app.config, BEAT), Control::Link(Link::Checking));
    go(&mut app, &[Action::Accept, Action::Accept]);
    fill(&mut app, ["second", "secret"]);
    app.hear(News::Checked(Service::Beat, old, Check::Refused("no".into())));
    assert_eq!(app.settings.control(&app.config, BEAT), Control::Link(Link::Checking));
    app.hear(News::Checked(Service::Beat, old + 1, Check::Works));
    assert_eq!(app.settings.control(&app.config, BEAT), Control::Link(Link::Works));
    assert_eq!(app.settings.control(&app.config, STEAM), Control::Link(Link::Missing));
}

#[test]
fn a_key_can_be_removed() {
    let mut app = settings(Section::Connections);
    app.config.steam_api_key = Some(Secret::new("not-a-key"));
    app.config.steam_profile = Some("someone".into());
    go(&mut app, &[Action::Right, Action::Accept, Action::Back, Action::Accept, Action::Right, Action::Accept]);
    assert!(app.config.steam_api_key.is_none() && app.config.steam_profile.is_none());
    // Without a key, the games it told of have to go.
    assert_eq!(app.settings.jobs, [Job::Rescan]);
    assert!(app.settings.inside);
}

#[test]
fn another_country_forgets_the_prices() {
    let mut app = settings(Section::Prices);
    app.deals = Some(Ok(vec![]));
    app.settings.item = Some(Item::Country);
    go(&mut app, &[Action::Right, Action::Right]);
    let first = app.config.country.clone();
    assert!(first.is_some() && app.deals.is_none());
    go(&mut app, &[Action::Right, Action::Left]);
    assert_eq!(app.config.country, first);
    go(&mut app, &[Action::Left, Action::Left]);
    assert_eq!((app.config.country.as_deref(), app.settings.inside), (None, true));
    // What was asked for the country before comes too late.
    for (number, kept) in [(app.countries - 1, false), (app.countries, true)] {
        app.receive(Msg::Priced(Msg::Deals(Ok(vec![])).into(), number));
        app.receive(Msg::Priced(Msg::Offers("cake".into(), Ok(vec![])).into(), number));
        assert_eq!((app.deals.is_some(), app.offers.contains_key("cake")), (kept, kept));
    }
}

#[test]
fn leaving_the_screen_forgets_what_was_typed() {
    let mut app = settings(Section::Connections);
    go(&mut app, &[Action::Right, Action::Accept]);
    app.fill_in("half");
    go(&mut app, &[Action::Open(Tab::Library), Action::Open(Tab::Settings)]);
    assert!(app.settings.field.is_none() && !app.settings.inside);
}

#[test]
fn comfort_changes_at_once() {
    let mut app = settings(Section::Controller);
    let rows = [Item::Swap, Item::Rumble].map(|item| Action::Set(Spot::Row(item)));
    go(&mut app, &rows);
    assert!(app.config.comfort.swap && !app.config.comfort.rumble);
    let mut app = settings(Section::Comfort);
    go(&mut app, &[Action::Set(Spot::Row(Item::Clock)), Action::Left]);
    // A click goes on and left goes back again.
    assert_eq!(app.config.comfort.clock, Clock::Automatic);
    go(&mut app, &[Action::Left, Action::Left]);
    assert_eq!(app.config.comfort.clock, Clock::Hours24);
    go(&mut app, &[Action::Set(Spot::Row(Item::Saver)), Action::Set(Spot::Part(Item::Saver, 1))]);
    assert_eq!(app.config.comfort.screensaver, 30);
    assert!(app.settings.unsaved.is_some() && app.settings.inside);
}

fn with_discord() -> App {
    let mut app = settings(Section::Connections);
    // Tests have no way to a real Discord.
    app.config.discord_app_id = Some("1".into());
    app.look_at_discord();
    app
}

#[test]
fn nobody_hears_of_discord_without_an_application() {
    let mut app = settings(Section::Connections);
    app.look_at_discord();
    if !friends::discord_ready(&app.config) {
        assert_eq!(app.settings.items(), [STEAM, BEAT, Item::Reports]);
        assert!(app.question().is_none());
    }
    let app = with_discord();
    assert_eq!(app.settings.items()[..3], [STEAM, BEAT, Item::Discord]);
    assert_eq!(app.settings.control(&app.config, Item::Discord), Control::Switch(true));
    assert_eq!(app.settings.control(&app.config, Item::Browsing), Control::Switch(false));
}

#[test]
fn what_friends_see_can_be_changed() {
    let mut app = with_discord();
    go(&mut app, &[Action::Right, Action::Down, Action::Down, Action::Down, Action::Right, Action::Accept]);
    assert_eq!((app.settings.item(), app.config.discord.stores), (Item::Stores, Showing::Nothing));
    go(&mut app, &[Action::Down, Action::Left, Action::Down, Action::Right, Action::Down, Action::Accept]);
    let discord = &app.config.discord;
    assert_eq!((discord.emulated, discord.private, discord.browsing), (Showing::Nothing, Private::Neutral, true));
    // Without the switch the rest does not matter.
    go(&mut app, &[Action::Set(Spot::Row(Item::Discord))]);
    assert!(!app.config.discord.on && app.settings.items() == [STEAM, BEAT, Item::Discord, Item::Reports]);
    go(&mut app, &[Action::Accept]);
    assert!(app.config.discord.on && app.settings.jobs == [Job::Discord] && app.settings.unsaved.is_some());
}

#[test]
fn one_game_can_be_different() {
    let mut app = with_discord();
    let game = ("steam:1".to_owned(), "Crab".to_owned());
    app.settings.sight = Some(Sight { on: true, game: Some(game) });
    (app.settings.inside, app.settings.item) = (true, Some(Item::ThisGame));
    go(&mut app, &[Action::Left]);
    assert_eq!(app.config.discord.games.get("steam:1"), Some(&Showing::Nothing));
    assert_eq!(app.settings.control(&app.config, Item::ThisGame), Control::List("Nothing".into()));
    go(&mut app, &[Action::Right]);
    assert!(app.config.discord.games.is_empty());
}

#[test]
fn an_answer_about_older_settings_is_ignored() {
    let mut app = with_discord();
    app.settings.asking = Some(("steam:1".into(), app.config.discord.clone(), default()));
    app.settings.questions = 2;
    app.hear(News::Seen(1, Some(friends::Shown::browsing())));
    assert_eq!(app.settings.seen("steam:1"), None);
    app.hear(News::Seen(2, None));
    assert_eq!((app.settings.seen("steam:1"), app.settings.seen("steam:2")), (Some(&None), None));
}

#[test]
fn long_titles_get_short() {
    assert_eq!((short("Crab", 4).as_str(), short("Crab Cakes", 6).as_str()), ("Crab", "Crab…"));
}

#[test]
fn a_key_for_prices_is_one_value() {
    let mut app = settings(Section::Prices);
    app.settings.item = Some(Item::Service(Service::KeySites));
    go(&mut app, &[Action::Right, Action::Accept]);
    app.fill_in(" abc-1 ");
    go(&mut app, &[Action::Accept]);
    assert!(app.settings.field.is_none());
    assert_eq!(app.config.gg_deals_key.as_ref().map(Secret::reveal), Some("abc-1"));
    assert_eq!(app.settings.jobs, [Job::Check(Service::KeySites)]);
    // It can be taken away again, and says so when it is wrong.
    let item = Item::Service(Service::KeySites);
    let round = app.settings.round[Service::KeySites as usize];
    app.hear(News::Checked(Service::KeySites, round, Check::Refused("no".into())));
    assert_eq!(app.settings.words(&app.config, item), ("no".into(), true));
    go(&mut app, &[Action::Set(Spot::Part(item, 1))]);
    assert!(app.config.gg_deals_key.is_none());
    go(&mut app, &[Action::Set(Spot::Row(Item::KeySites))]);
    assert!(app.config.hide_key_sites);
}
