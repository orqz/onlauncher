//! The quick menu: music, volume, friends and turning the PC off, over any screen. No drawing here.
use crate::{
    friends::Group,
    sound::Cue,
    state::{Action, App},
    worker::{Msg, Worker},
};
use bevy::prelude::*;
use onlauncher_core::{
    desk::{Charge, Desk, Output, Picture, Power, Press, Song, Speakers, desk, sleeve},
    pad::Place,
};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// Friends that fit.
const FRIENDS: usize = 3;
/// How long a row is held until the PC turns off.
const HOLD: f32 = 0.8;
/// Seconds from one look at the PC to the next while the menu is open.
const LOOK: f32 = 1.0;

/// What a job found out about the PC.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Facts {
    pub speakers: Option<Speakers>,
    pub song: Option<Song>,
    pub battery: Option<Charge>,
    pub online: Option<bool>,
    pub powers: Vec<Power>,
}

pub enum News {
    /// The number tells an answer from before a change from one after it.
    Facts(u32, Facts),
    /// The picture of a song, if it could be had.
    Sleeve(Picture, Option<PathBuf>),
    /// Something was changed, or why it was not.
    Done(Result<(), String>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Main,
    /// The volume card shows where the sound can go.
    Outputs,
    Power,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Search,
    Picker,
    Sleep,
    /// Leads to the page with everything that ends something.
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    Power(Power),
    Close,
}

/// Something that can have the focus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Song(Press),
    Volume,
    SoundTo,
    /// One of the outputs.
    Output(usize),
    /// Someone who plays, as an index into the people of the friends panel.
    Friend(usize),
    Tool(Tool),
    End(End),
}

/// A change to the PC that is waiting for its turn.
enum Order {
    Volume(u32),
    Mute(bool),
    SendTo(Output),
    Press(Press),
    Power(Power),
}

pub struct Quick {
    pub open: bool,
    /// Shown by the menu over a game, which has some of the same things on it.
    pub lent: bool,
    pub page: Page,
    spot: Spot,
    pub facts: Facts,
    pub desk: Arc<dyn Desk>,
    orders: Vec<Order>,
    /// A job is changing something, so the next one waits.
    busy: bool,
    asking: bool,
    round: u32,
    looked: f32,
    /// The picture that was asked for last, and where it is once it is there.
    sleeve: Option<(Picture, Option<PathBuf>)>,
    /// The row that is being held, and how full it is from 0 to 1.
    pub filling: Option<(End, f32)>,
    /// The PC was told to do this, so the screen goes dark.
    pub ending: Option<Power>,
}

impl Default for Quick {
    fn default() -> Self {
        Self {
            open: false,
            lent: false,
            page: Page::Main,
            spot: Spot::Volume,
            facts: default(),
            desk: desk(),
            orders: vec![],
            busy: false,
            asking: false,
            round: 0,
            looked: f32::INFINITY,
            sleeve: None,
            filling: None,
            ending: None,
        }
    }
}

impl App {
    /// Everything that can have the focus, row by row.
    pub fn quick_rows(&self) -> Vec<Vec<Spot>> {
        let quick = &self.quick;
        let can = |power: Power| quick.facts.powers.contains(&power);
        let outputs = quick.facts.speakers.as_ref().map_or(0, |speakers| speakers.outputs.len());
        match quick.page {
            Page::Outputs => (0..outputs).map(|at| vec![Spot::Output(at)]).collect(),
            Page::Power => {
                let powers = [Power::Sleep, Power::Restart, Power::Off].into_iter().filter(|power| can(*power));
                powers.map(End::Power).chain([End::Close]).map(|end| vec![Spot::End(end)]).collect()
            }
            Page::Main => {
                let mut rows = vec![];
                if let Some(song) = &quick.facts.song {
                    let mut buttons = vec![Spot::Song(Press::Pause)];
                    if song.can_go_back {
                        buttons.insert(0, Spot::Song(Press::Previous));
                    }
                    buttons.extend(song.can_go_on.then_some(Spot::Song(Press::Next)));
                    rows.push(buttons);
                }
                if outputs > 0 {
                    rows.push(vec![Spot::Volume]);
                }
                if outputs > 1 {
                    rows.push(vec![Spot::SoundTo]);
                }
                let playing =
                    self.friends.people.iter().enumerate().filter(|(_, person)| person.group == Group::Playing);
                rows.extend(playing.take(FRIENDS).map(|(at, _)| vec![Spot::Friend(at)]));
                let mut tools = vec![Tool::Search, Tool::Picker];
                tools.extend(can(Power::Sleep).then_some(Tool::Sleep));
                tools.push(Tool::Off);
                rows.push(tools.into_iter().map(Spot::Tool).collect());
                rows
            }
        }
    }

    /// Row and column of the focus. What was in focus may have gone.
    fn quick_place(&self) -> (usize, usize) {
        let rows = self.quick_rows();
        let find = |wanted: Spot| {
            rows.iter().enumerate().find_map(|(row, spots)| Some((row, spots.iter().position(|spot| *spot == wanted)?)))
        };
        find(self.quick.spot).or_else(|| find(Spot::Volume)).unwrap_or((0, 0))
    }

    pub fn quick_spot(&self) -> Spot {
        let (row, column) = self.quick_place();
        self.quick_rows()[row][column]
    }

    pub fn toggle_quick(&mut self) {
        self.quick.open = !self.quick.open;
        self.quick.filling = None;
        self.cue = Some(if self.quick.open { Cue::Open } else { Cue::Back });
        if self.quick.open {
            self.quick.page = Page::Main;
            self.quick.looked = f32::INFINITY;
        }
    }

    pub fn act_quick(&mut self, action: Action, worker: &Worker) {
        if self.quick.ending.is_some() {
            return;
        }
        let (row, column) = self.quick_place();
        let rows = self.quick_rows();
        let spot = rows[row][column];
        let mut to = spot;
        match action {
            Action::Quick | Action::View => return self.toggle_quick(),
            Action::Back => match self.quick.page {
                Page::Main => return self.toggle_quick(),
                Page::Outputs => return self.turn_quick(Page::Main, Spot::SoundTo),
                Page::Power => return self.turn_quick(Page::Main, Spot::Tool(Tool::Off)),
            },
            Action::Up | Action::Down => {
                let next = if action == Action::Up { row.checked_sub(1) } else { Some(row + 1) };
                if let Some(next) = next.and_then(|next| rows.get(next)) {
                    // The button in the middle is the one for the music.
                    to = match next[0] {
                        Spot::Song(_) => Spot::Song(Press::Pause),
                        _ => next[column.min(next.len() - 1)],
                    };
                }
            }
            Action::Left | Action::Right if spot == Spot::Volume => return self.step_volume(action == Action::Right),
            Action::Left => to = column.checked_sub(1).map_or(spot, |at| rows[row][at]),
            Action::Right => to = rows[row].get(column + 1).copied().unwrap_or(spot),
            Action::QuickAt(spot) if rows.iter().flatten().any(|known| *known == spot) => {
                self.quick.spot = spot;
                // One click must not turn off a PC.
                if !matches!(spot, Spot::End(End::Power(Power::Restart | Power::Off))) {
                    return self.press_quick(spot, worker);
                }
            }
            Action::Accept => return self.press_quick(spot, worker),
            _ => {}
        }
        self.cue = match action {
            _ if to != spot => Some(Cue::Move),
            Action::Up | Action::Down | Action::Left | Action::Right => Some(Cue::Edge),
            _ => None,
        };
        if to != spot {
            self.quick.spot = to;
            self.quick.filling = None;
        }
    }

    pub fn turn_quick(&mut self, page: Page, spot: Spot) {
        let back = page == Page::Main;
        (self.quick.page, self.quick.spot, self.quick.filling) = (page, spot, None);
        self.cue = Some(if back { Cue::Back } else { Cue::Open });
    }

    /// A pointer went down on something that has to be held.
    pub fn hold_quick(&mut self, end: End) {
        if self.quick.page == Page::Power && self.quick.ending.is_none() {
            (self.quick.spot, self.quick.filling) = (Spot::End(end), Some((end, 0.0)));
            self.touch();
        }
    }

    /// The slider was moved with the mouse.
    pub fn slide_volume(&mut self, percent: u32) {
        self.quick.spot = Spot::Volume;
        self.set_volume(percent);
    }

    /// The picture of the song that is on.
    pub fn sleeve(&self) -> Option<&PathBuf> {
        let wanted = self.quick.facts.song.as_ref()?.picture.as_ref()?;
        self.quick.sleeve.as_ref().filter(|(picture, _)| picture == wanted)?.1.as_ref()
    }

    pub fn press_quick(&mut self, spot: Spot, worker: &Worker) {
        self.cue = Some(Cue::Choose);
        match spot {
            Spot::Song(press) => {
                if let Some(song) = self.quick.facts.song.as_mut().filter(|_| press == Press::Pause) {
                    song.playing = !song.playing;
                }
                self.order(Order::Press(press));
            }
            Spot::Volume => {
                let Some(speakers) = &mut self.quick.facts.speakers else { return };
                speakers.muted = !speakers.muted;
                let muted = speakers.muted;
                self.cue = Some(Cue::Toggle);
                self.order(Order::Mute(muted));
            }
            Spot::SoundTo => {
                let at = self.quick.facts.speakers.as_ref().map_or(0, |speakers| speakers.at);
                self.turn_quick(Page::Outputs, Spot::Output(at));
            }
            Spot::Output(at) => {
                let Some(speakers) = &mut self.quick.facts.speakers else { return };
                let Some(output) = speakers.outputs.get(at).cloned() else { return };
                speakers.at = at;
                self.order(Order::SendTo(output));
                self.turn_quick(Page::Main, Spot::SoundTo);
                self.cue = Some(Cue::Choose);
            }
            Spot::Friend(at) => {
                self.toggle_quick();
                self.visit(at);
                self.cue = Some(Cue::Open);
            }
            Spot::Tool(Tool::Search) => {
                self.toggle_quick();
                self.act(Action::Search, worker);
            }
            Spot::Tool(Tool::Picker) => {
                self.toggle_quick();
                self.act(Action::Picker, worker);
            }
            Spot::Tool(Tool::Sleep) | Spot::End(End::Power(Power::Sleep)) => {
                self.toggle_quick();
                self.order(Order::Power(Power::Sleep));
            }
            Spot::Tool(Tool::Off) => {
                let first =
                    if self.quick.facts.powers.contains(&Power::Off) { End::Power(Power::Off) } else { End::Close };
                self.turn_quick(Page::Power, Spot::End(first));
            }
            Spot::End(End::Close) => self.quit = true,
            Spot::End(end) => {
                self.cue = None;
                self.quick.filling = Some((end, 0.0));
            }
        }
    }

    pub fn step_volume(&mut self, louder: bool) {
        let Some(speakers) = &mut self.quick.facts.speakers else { return };
        let next = speakers.step(louder);
        let heard = speakers.muted && louder;
        self.cue = Some(if next == speakers.percent && !heard { Cue::Edge } else { Cue::Move });
        if heard {
            speakers.muted = false;
            self.order(Order::Mute(false));
        }
        self.set_volume(next);
    }

    fn set_volume(&mut self, percent: u32) {
        let Some(speakers) = &mut self.quick.facts.speakers else { return };
        if std::mem::replace(&mut speakers.percent, percent) != percent {
            // Only the last of many steps matters.
            self.quick.orders.retain(|order| !matches!(order, Order::Volume(_)));
            self.order(Order::Volume(percent));
        }
    }

    fn order(&mut self, order: Order) {
        self.quick.orders.push(order);
        // What was asked before this is about how things were.
        self.quick.round += 1;
        self.touch();
    }

    /// Follows a row that is held. `held` is whether the button is still down.
    fn fill_row(&mut self, held: bool, dt: f32) {
        let Some((end, full)) = self.quick.filling else { return };
        let full = if held { full + dt / HOLD } else { full - dt / HOLD * 2.5 };
        self.quick.filling = (full > 0.0).then_some((end, full.min(1.0)));
        if let (true, End::Power(power)) = (held && full >= 1.0, end) {
            self.quick.filling = None;
            self.quick.ending = Some(power);
            self.cue = Some(Cue::Launch);
        }
    }

    pub fn hear_quick(&mut self, news: News) {
        match news {
            News::Facts(round, facts) => {
                self.quick.asking = false;
                if round == self.quick.round && facts != self.quick.facts {
                    self.quick.facts = facts;
                    self.touch();
                }
            }
            News::Sleeve(picture, path) => {
                if let Some((_, known)) = self.quick.sleeve.as_mut().filter(|(wanted, _)| *wanted == picture) {
                    *known = path;
                    self.touch();
                }
            }
            News::Done(result) => {
                self.quick.busy = false;
                self.quick.looked = LOOK;
                if let Err(problem) = result {
                    self.quick.ending = None;
                    self.fail(problem);
                }
            }
        }
    }
}

/// How long the screen takes to go dark before the PC acts.
pub const DARK: f32 = 0.7;

/// Asks and tells the PC, one job at a time.
pub fn tend(
    time: Res<Time>,
    worker: Res<Worker>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut app: ResMut<App>,
    mut ended: Local<f32>,
) {
    let app = &mut *app;
    let dt = time.delta_secs().min(0.05);
    let held = app.down[Place::Bottom as usize] > 0.0 || mouse.pressed(MouseButton::Left);
    app.fill_row(held, dt);
    if let Some(power) = app.quick.ending {
        let before = *ended;
        *ended += dt;
        if before < DARK && *ended >= DARK {
            app.save();
            app.order(Order::Power(power));
        }
        // The PC said yes, but nothing came of it.
        if *ended > 20.0 {
            app.quick.ending = None;
        }
    } else {
        *ended = 0.0;
    }

    let quick = &mut app.quick;
    if !quick.busy && !quick.orders.is_empty() {
        let (order, desk, facts) = (quick.orders.remove(0), quick.desk.clone(), quick.facts.clone());
        quick.busy = true;
        worker.run(move || Msg::Quick(News::Done(obey(&*desk, order, &facts))));
    }
    let picture = quick.facts.song.as_ref().and_then(|song| song.picture.as_ref());
    if let Some(picture) = picture.filter(|picture| quick.sleeve.as_ref().is_none_or(|(asked, _)| asked != *picture)) {
        let picture = picture.clone();
        quick.sleeve = Some((picture.clone(), None));
        worker.run(move || {
            let path = sleeve(&picture);
            Msg::Quick(News::Sleeve(picture, path))
        });
    }
    quick.looked += dt;
    let idle = !quick.busy && !quick.asking && quick.orders.is_empty();
    if (quick.open || quick.lent) && idle && quick.looked >= LOOK {
        (quick.asking, quick.looked) = (true, 0.0);
        let (desk, round) = (quick.desk.clone(), quick.round);
        let player = quick.facts.song.as_ref().map(|song| song.player.clone());
        worker.run(move || {
            let facts = Facts {
                speakers: desk.speakers(),
                song: desk.song(player.as_deref()),
                battery: desk.battery(),
                online: desk.online(),
                powers: desk.powers(),
            };
            Msg::Quick(News::Facts(round, facts))
        });
    }
}

fn obey(desk: &dyn Desk, order: Order, facts: &Facts) -> Result<(), String> {
    let speakers = || facts.speakers.as_ref().ok_or("The sound of this PC can't be reached".to_owned());
    match order {
        // The level each channel has now decides how the new one is spread.
        Order::Volume(percent) => desk.set_volume(speakers()?, percent),
        Order::Mute(muted) => desk.mute(speakers()?, muted),
        Order::SendTo(output) => desk.send_to(&output),
        Order::Press(press) => {
            desk.press(facts.song.as_ref().ok_or("The player is gone")?, press)?;
            // Players need a moment until they can say what is on now.
            std::thread::sleep(Duration::from_millis(150));
            Ok(())
        }
        Order::Power(power) => desk.power(power),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{friends, state::Tab};
    use onlauncher_core::{Config, desk::Pretend};

    /// Nothing here can reach the PC: the desk is one that only pretends.
    fn menu() -> (App, Arc<Pretend>) {
        let pretend = Arc::new(Pretend::default());
        let mut app = App { config: Config::default(), ..default() };
        app.quick.desk = pretend.clone();
        app.quick.facts = Facts {
            speakers: pretend.speakers(),
            song: pretend.song(None),
            battery: None,
            online: None,
            powers: pretend.powers(),
        };
        app.toggle_quick();
        (app, pretend)
    }

    fn go(app: &mut App, actions: &[Action]) -> Spot {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
        app.quick_spot()
    }

    fn obey_all(app: &mut App, desk: &Pretend) {
        for order in std::mem::take(&mut app.quick.orders) {
            obey(desk, order, &app.quick.facts).unwrap();
        }
    }

    #[test]
    fn opens_on_the_volume_and_goes_back_to_where_it_was() {
        let (mut app, _) = menu();
        assert_eq!(app.quick_spot(), Spot::Volume);
        let zone = app.zone;
        assert_eq!(go(&mut app, &[Action::Up]), Spot::Song(Press::Pause));
        assert_eq!(go(&mut app, &[Action::Left, Action::Left]), Spot::Song(Press::Previous));
        assert_eq!(go(&mut app, &[Action::Down, Action::Down, Action::Down]), Spot::Tool(Tool::Search));
        go(&mut app, &[Action::Back]);
        assert!(!app.quick.open && app.zone == zone && app.toast.is_none());
        // It remembers what was used last.
        assert_eq!(go(&mut app, &[Action::Quick]), Spot::Tool(Tool::Search));
        go(&mut app, &[Action::View]);
        assert!(!app.quick.open);
    }

    #[test]
    fn the_volume_moves_in_steps() {
        let (mut app, desk) = menu();
        go(&mut app, &[Action::Right, Action::Right, Action::Right]);
        // Three steps are one order.
        assert_eq!(app.quick.orders.len(), 1);
        obey_all(&mut app, &desk);
        assert_eq!(desk.speakers().unwrap().percent, 75);
        go(&mut app, &[Action::Accept]);
        obey_all(&mut app, &desk);
        assert!(desk.speakers().unwrap().muted);
        // Louder is meant to be heard.
        go(&mut app, &[Action::Right]);
        obey_all(&mut app, &desk);
        assert_eq!((desk.speakers().unwrap().muted, desk.speakers().unwrap().percent), (false, 80));
    }

    #[test]
    fn an_older_answer_changes_nothing() {
        let (mut app, _) = menu();
        let round = app.quick.round;
        go(&mut app, &[Action::Right]);
        app.hear_quick(News::Facts(round, Facts::default()));
        assert_eq!(app.quick.facts.speakers.as_ref().unwrap().percent, 65);
        app.hear_quick(News::Facts(round + 1, Facts::default()));
        assert!(app.quick.facts.speakers.is_none());
        // Without music, volume and power there is still something to do.
        assert_eq!(app.quick_rows(), [[Tool::Search, Tool::Picker, Tool::Off].map(Spot::Tool)]);
        assert_eq!(go(&mut app, &[Action::Right, Action::Right, Action::Accept]), Spot::End(End::Close));
    }

    #[test]
    fn the_sound_goes_somewhere_else() {
        let (mut app, desk) = menu();
        assert_eq!(go(&mut app, &[Action::Down, Action::Accept]), Spot::Output(0));
        assert_eq!(go(&mut app, &[Action::Down, Action::Accept]), Spot::SoundTo);
        obey_all(&mut app, &desk);
        assert_eq!(desk.speakers().unwrap().output().unwrap().name, "TV");
    }

    #[test]
    fn turning_off_needs_a_long_press() {
        let (mut app, desk) = menu();
        let rights = [Action::Down, Action::Down, Action::Right, Action::Right, Action::Right];
        assert_eq!(go(&mut app, &rights), Spot::Tool(Tool::Off));
        assert_eq!(go(&mut app, &[Action::Accept]), Spot::End(End::Power(Power::Off)));
        // A short press runs back.
        go(&mut app, &[Action::Accept]);
        (0..10).for_each(|_| app.fill_row(true, 0.05));
        (0..10).for_each(|_| app.fill_row(false, 0.05));
        assert!(app.quick.filling.is_none() && app.quick.ending.is_none());
        // Neither does a click, nor holding without having pressed here.
        go(&mut app, &[Action::QuickAt(Spot::End(End::Power(Power::Off)))]);
        (0..40).for_each(|_| app.fill_row(true, 0.05));
        assert!(app.quick.ending.is_none());
        // Moving on lets go.
        go(&mut app, &[Action::Accept, Action::Up]);
        assert!(app.quick.filling.is_none());
        go(&mut app, &[Action::Accept]);
        (0..17).for_each(|_| app.fill_row(true, 0.05));
        assert_eq!(app.quick.ending, Some(Power::Restart));
        assert!(desk.asked().is_empty() && app.quick.orders.is_empty());
        // Nothing can be pressed any more.
        go(&mut app, &[Action::Back, Action::Up]);
        assert_eq!((app.quick.page, app.quick.ending), (Page::Power, Some(Power::Restart)));
    }

    #[test]
    fn friends_who_play_are_in_it() {
        let (mut app, _) = menu();
        app.friends.sync(&friends::tests::people(5, 2, 1), true);
        let friends = app.quick_rows().into_iter().flatten().filter(|spot| matches!(spot, Spot::Friend(_))).count();
        assert_eq!(friends, FRIENDS);
        go(&mut app, &[Action::Down, Action::Down, Action::Accept]);
        assert!(!app.quick.open && app.tab == Tab::Library);
    }
}
