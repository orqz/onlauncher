//! Nothing here runs a job, so no file, service or start-up entry of this computer is touched.
use super::*;

fn settings(section: Section) -> App {
    let mut app = App { config: default(), tab: Tab::Settings, ..default() };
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
    go(&mut app, &[Action::Down, Action::Down, Action::Right]);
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
    go(&mut app, &[Action::Right, Action::Down, Action::Down, Action::Right]);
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
    go(&mut app, &[Action::Right, Action::Accept]);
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
    let mut app = settings(Section::General);
    app.deals = Some(Ok(vec![]));
    app.settings.item = Some(Item::Country);
    go(&mut app, &[Action::Right, Action::Right]);
    let first = app.config.country.clone();
    assert!(first.is_some() && app.deals.is_none());
    go(&mut app, &[Action::Right, Action::Left]);
    assert_eq!(app.config.country, first);
    go(&mut app, &[Action::Left, Action::Left]);
    assert_eq!((app.config.country.as_deref(), app.settings.inside), (None, true));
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
    let mut app = settings(Section::Comfort);
    go(&mut app, &[Action::Right, Action::Accept, Action::Down, Action::Accept, Action::Down, Action::Left]);
    let comfort = &app.config.comfort;
    assert_eq!((comfort.swap, comfort.rumble, comfort.clock), (true, false, Clock::Hours12));
    go(&mut app, &[Action::Right, Action::Right]);
    assert_eq!(app.config.comfort.clock, Clock::Hours24);
    assert!(app.settings.unsaved.is_some() && app.settings.inside);
}
