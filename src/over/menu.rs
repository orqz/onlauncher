//! What is in the menu over a game, and what it looks like.
use super::{Over, typing};
use crate::words::name;
use crate::{
    friends::Friends,
    motion::{Feel, Spring, Still},
    parts::{
        Fade, Flow, Icon, Pose,
        board::{self, Board, Card, Head, Items, Row, Tool},
        dark_pill, filling, label,
    },
    quick,
    state::App,
    theme,
    views::quick as shown,
};
use bevy::prelude::*;
use onlauncher_core::desk::{Charge, Press};
use std::time::Duration;

/// Of the board at the right, as on the quick menu.
const RIGHT: f32 = 46.0;
const TOP: f32 = 40.0;
const BOTTOM: f32 = 62.0;
/// What friends can have when everything else is there.
const ROOM: f32 = 94.0;
/// Of the card with what plays, and the gap to the next one.
const SONG: f32 = 194.0;
/// Around the rows of a card, and between two cards.
const AROUND: f32 = 28.0 + 16.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Main,
    /// Whether to close the game.
    Close,
}

/// Something that can have the focus.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Spot {
    #[default]
    Resume,
    Close,
    /// The game was asked, and has time to answer.
    Wait,
    Force,
    Record,
    Picture,
    Microphone,
    /// Discord if it is open, or else whatever has the focus.
    Write,
    Numbers,
    Keep,
    End,
    /// The same as on the quick menu.
    Quick(quick::Spot),
}

impl Spot {
    fn id(self) -> u32 {
        // Above everything that the quick menu uses.
        const OWN: u32 = 1 << 30;
        match self {
            Spot::Quick(spot) => shown::id(spot),
            Spot::Resume => OWN,
            // Different states of one row.
            Spot::Close | Spot::Wait | Spot::Force => OWN + 1,
            Spot::Record => OWN + 2,
            Spot::Picture => OWN + 3,
            Spot::Microphone => OWN + 4,
            Spot::Keep => OWN + 5,
            Spot::End => OWN + 6,
            Spot::Write => OWN + 7,
            Spot::Numbers => OWN + 8,
        }
    }
}

/// The state of the game and its recording.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Facts {
    pub title: String,
    /// In seconds.
    pub played: f32,
    pub recording: Option<Duration>,
    /// It was asked to close.
    pub asked: bool,
    /// It had enough time for that.
    pub force: bool,
    /// How far a held row is, from 0 to 1.
    pub held: f32,
    pub battery: Option<Charge>,
    pub discord: bool,
    /// Whether the numbers in the game are visible. None if it was started without them.
    pub numbers: Option<bool>,
}

#[derive(Default)]
pub struct Menu {
    pub page: Page,
    spot: Spot,
    pub facts: Facts,
}

impl Menu {
    pub fn rows(&self, app: &App) -> Vec<Vec<Spot>> {
        if self.page == Page::Close {
            return vec![vec![Spot::Keep], vec![Spot::End]];
        }
        let theirs = app.quick_rows();
        let useful = |spot: &quick::Spot| {
            matches!(spot, quick::Spot::Song(_) | quick::Spot::Volume | quick::Spot::SoundTo | quick::Spot::Output(_))
        };
        let theirs = theirs.into_iter().filter(|row| row.iter().all(useful));
        let theirs = theirs.map(|row| row.into_iter().map(Spot::Quick).collect());
        if app.quick.page == quick::Page::Outputs {
            return theirs.collect();
        }
        let close = match (self.facts.asked, self.facts.force) {
            (false, _) => Spot::Close,
            (true, false) => Spot::Wait,
            (true, true) => Spot::Force,
        };
        let mut tools = vec![Spot::Record, Spot::Picture, Spot::Microphone, Spot::Write];
        tools.extend(self.facts.numbers.map(|_| Spot::Numbers));
        let own = [vec![Spot::Resume], vec![close], tools];
        own.into_iter().chain(theirs).collect()
    }

    fn place(&self, rows: &[Vec<Spot>]) -> (usize, usize) {
        // By id, since a row may have changed its state.
        let mine = |spot: &Spot| spot.id() == self.spot.id();
        let place = rows.iter().enumerate().find_map(|(row, spots)| Some((row, spots.iter().position(mine)?)));
        place.unwrap_or((0, 0))
    }

    pub fn chosen(&self, app: &App) -> Spot {
        let rows = self.rows(app);
        let (row, column) = self.place(&rows);
        rows.get(row).and_then(|row| row.get(column)).copied().unwrap_or_default()
    }

    /// `by` is how many rows down, or columns to the right.
    pub fn step(&mut self, app: &App, down: isize, right: isize) {
        let rows = self.rows(app);
        let (row, column) = self.place(&rows);
        let Some(next) = row.checked_add_signed(down).and_then(|row| rows.get(row)) else { return };
        let column = match next[0] {
            // The button in the middle is the one for the music.
            Spot::Quick(quick::Spot::Song(_)) if down != 0 => {
                let middle = |spot: &Spot| *spot == Spot::Quick(quick::Spot::Song(Press::Pause));
                next.iter().position(middle).unwrap_or(0)
            }
            _ => column.min(next.len() - 1),
        };
        if let Some(spot) = column.checked_add_signed(right).and_then(|column| next.get(column)) {
            self.spot = *spot;
        }
    }

    pub fn turn(&mut self, page: Page) {
        (self.page, self.spot) = (page, if page == Page::Main { Spot::Close } else { Spot::Keep });
    }

    pub fn go(&mut self, spot: Spot) {
        self.spot = spot;
    }

    fn board(&self, app: &App, friends: &Friends) -> Board {
        let facts = &self.facts;
        let focus = Some(self.chosen(app).id());
        if self.page == Page::Close {
            let row = |spot: Spot, picture, words| Row { height: 104.0, ..Row::new(spot.id(), picture, words) };
            let rows = vec![row(Spot::Keep, Icon::Play, "Keep playing"), row(Spot::End, Icon::Close, "Close the game")];
            return Board {
                // Names of games can be too long for words of this size.
                head: Head::Words(
                    "Close the game?".into(),
                    format!("{}: what is not saved is lost", name(&short(&facts.title))),
                ),
                cards: vec![Card { id: 12, items: Items::Rows(rows), last: false }],
                focus,
                centered: true,
                ..default()
            };
        }
        let notes = facts.battery.map(|charge| shown::note(Icon::Controller, Some(charge)));
        let head = Head::Time(crate::clock::now(app.config.comfort.clock), notes.into_iter().collect());
        if app.quick.page == quick::Page::Outputs {
            return Board { head, cards: shown::sound(app).into_iter().collect(), focus, ..default() };
        }
        let resume = Row { note: played(facts), ..Row::new(Spot::Resume.id(), Icon::Play, "Back to the game") };
        let row = |picture, words| Row::new(Spot::Close.id(), picture, words);
        let close = match (facts.asked, facts.force) {
            (false, _) => row(Icon::Close, "Close the game"),
            (true, false) => Row { note: "It gets a moment to save".into(), ..row(Icon::Close, "Closing") },
            (true, true) => Row { hold: true, ..row(Icon::Close, "Hold to force it to close") },
        };
        let tool = |spot: Spot, picture, words: String| Tool { id: spot.id(), picture, words };
        let record = facts.recording.map_or("Record".into(), |length| format!("Stop  {}", clock(length)));
        let voice = if app.config.comfort.microphone { "Mic on" } else { "Mic off" };
        let mut tools = vec![
            tool(Spot::Record, Icon::Record, record),
            tool(Spot::Picture, Icon::Camera, "Screenshot".into()),
            tool(Spot::Microphone, Icon::Microphone, voice.into()),
            tool(Spot::Write, Icon::Chat, if facts.discord { "Discord" } else { "Type" }.into()),
        ];
        let numbers = facts.numbers.map(|shown| if shown { "FPS on" } else { "FPS off" });
        tools.extend(numbers.map(|words| tool(Spot::Numbers, Icon::Pulse, words.into())));
        let mut cards = vec![
            Card { id: 10, items: Items::Rows(vec![resume, close]), last: false },
            Card { id: 11, items: Items::Tools(tools), last: false },
        ];
        let song = shown::song(app);
        let room = ROOM + if song.is_none() { SONG } else { 0.0 };
        let most = ((room - AROUND) / shown::FRIEND).max(0.0) as usize;
        cards.extend(song.into_iter().chain(shown::sound(app)).chain(shown::people(app, friends, most)));
        Board { head, cards, focus, filled: facts.held, centered: false }
    }
}

fn played(facts: &Facts) -> String {
    match (facts.played / 60.0) as u64 {
        0 => name(&short(&facts.title)),
        minutes => format!("{} for {}", name(&short(&facts.title)), crate::you::time(minutes * 60)),
    }
}

/// Such as "1:05".
fn clock(length: Duration) -> String {
    let seconds = length.as_secs();
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

/// Cuts what does not fit on one line.
fn short(title: &str) -> String {
    const MOST: usize = 28;
    if title.chars().count() <= MOST {
        return title.into();
    }
    let kept: String = title.chars().take(MOST).collect();
    format!("{}…", kept.trim_end())
}

/// Fills the surface. Everything else is in it.
#[derive(Component, Default)]
pub struct Root {
    seen: Spring,
    board: Option<Entity>,
    note: Option<(String, Entity)>,
    hints: Option<(typing::Hints, Entity)>,
}

pub fn root() -> impl Bundle {
    (Root::default(), filling(), BackgroundGradient::default(), Pickable::IGNORE)
}

pub fn draw(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    friends: Res<Friends>,
    mut over: ResMut<Over>,
    root: Option<Single<(Entity, &mut Root, &mut BackgroundGradient)>>,
    mut boards: Query<(&mut Board, &mut Pose, &mut Fade), Without<Flow>>,
    mut flows: Query<&mut Flow>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    let Some(root) = root else { return };
    let (entity, mut root, mut gradient) = root.into_inner();
    let root = &mut *root;
    let dt = time.delta_secs().min(0.05);

    let before = root.seen.at;
    let open = over.menu.is_some();
    root.seen.follow(open as u8 as f32, if open { Feel::NORMAL } else { Feel::QUICK }, dt);
    let seen = root.seen.at.clamp(0.0, 1.0);
    if before != root.seen.at {
        let dark = |part: f32| theme::GROUND.with_alpha(part * seen);
        *gradient = LinearGradient::to_right(vec![
            ColorStop::new(dark(0.45), percent(0)),
            ColorStop::new(dark(0.62), percent(50)),
            ColorStop::new(dark(0.98), percent(76)),
        ])
        .into();
    }

    let away = if still.0 { 0.0 } else { (1.0 - root.seen.at) * (board::WIDTH + RIGHT) };
    let fade = Fade((seen * 3.0).min(1.0));
    let content = over.menu.as_ref().map(|menu| menu.board(&app, &friends));
    match (root.board, content) {
        (None, Some(content)) => {
            let node = Node {
                position_type: PositionType::Absolute,
                right: px(RIGHT),
                top: px(TOP),
                bottom: px(BOTTOM),
                width: px(board::WIDTH),
                ..default()
            };
            let parts = (node, content, Pose::at(away, 0.0), fade, Pickable::IGNORE, ChildOf(entity));
            root.board = Some(commands.spawn(parts).id());
        }
        (Some(board), None) if seen < 0.004 => {
            commands.entity(board).despawn();
            root.board = None;
        }
        (Some(board), content) => {
            if let Ok((mut board, mut pose, mut old)) = boards.get_mut(board) {
                // On its way out it keeps showing what it had.
                if let Some(content) = content {
                    board.set_if_neq(content);
                }
                if pose.at.x != away {
                    pose.at.x = away;
                }
                old.set_if_neq(fade);
            }
        }
        (None, None) => {}
    }

    let hints = over.typing.as_ref().map(|typing| typing.hints(&app));
    if hints != root.hints.as_ref().map(|(hints, _)| *hints) {
        let old = root.hints.take();
        let fresh = old.is_none();
        match (old, hints) {
            (Some((_, old)), None) => {
                if let Ok(mut flow) = flows.get_mut(old) {
                    flow.leave(0, Vec2::new(0.0, -30.0));
                }
            }
            (Some((_, old)), Some(_)) => commands.entity(old).despawn(),
            (None, _) => {}
        }
        root.hints = hints.map(|hints| (hints, typing::draw(hints, fresh, &app, entity, &mut commands)));
    }

    let words = over.note.as_ref().map(|(words, _)| words);
    if words != root.note.as_ref().map(|(words, _)| words) {
        if let Some((_, old)) = root.note.take()
            && let Ok(mut flow) = flows.get_mut(old)
        {
            flow.leave(0, Vec2::new(0.0, -30.0));
        }
        root.note = words.map(|words| (words.clone(), note(words, entity, &mut commands)));
    }

    // Nothing is left to see.
    let empty = |entity| children.get(entity).map_or(0, |parts| parts.len()) == 0;
    let calm = !open && over.note.is_none() && over.typing.is_none();
    if calm && root.board.is_none() && empty(entity) && over.keyboard.is_none_or(empty) {
        over.tear_down(&mut commands);
    }
}

/// A message in the middle of the upper edge.
fn note(words: &str, root: Entity, commands: &mut Commands) -> Entity {
    let line = Node { justify_content: JustifyContent::Center, top: px(TOP), height: px(72), ..filling() };
    let pill = Node { align_items: AlignItems::Center, padding: UiRect::horizontal(px(34)), ..default() };
    let words = label(words, 25.0, 600, theme::WHITE);
    let flow = Flow::arrive(0, Vec2::new(0.0, -30.0));
    commands.spawn((line, flow, Fade(0.0), ChildOf(root), children![(dark_pill(pill), children![words])])).id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::Config;

    fn app() -> App {
        App { config: Config::default(), ..default() }
    }

    fn menu(asked: bool, force: bool) -> Menu {
        Menu { facts: Facts { title: "Cake".into(), asked, force, ..default() }, ..default() }
    }

    #[test]
    fn force_is_only_offered_after_asking() {
        let second = |mut menu: Menu| {
            menu.step(&app(), 1, 0);
            menu.chosen(&app())
        };
        assert_eq!(second(menu(false, false)), Spot::Close);
        assert_eq!(second(menu(true, false)), Spot::Wait);
        assert_eq!(second(menu(true, true)), Spot::Force);
    }

    #[test]
    fn the_question_starts_on_the_safe_answer() {
        let (app, mut menu) = (app(), menu(false, false));
        menu.turn(Page::Close);
        assert_eq!(menu.chosen(&app), Spot::Keep);
        menu.turn(Page::Main);
        assert_eq!(menu.chosen(&app), Spot::Close);
        // The focus stays on the row when it says something else.
        menu.facts.asked = true;
        assert_eq!(menu.chosen(&app), Spot::Wait);
    }

    #[test]
    fn moves_in_both_directions() {
        let (app, mut menu) = (app(), menu(false, false));
        menu.step(&app, -1, 0);
        assert_eq!(menu.chosen(&app), Spot::Resume);
        menu.step(&app, 1, 0);
        menu.step(&app, 1, 0);
        menu.step(&app, 0, 1);
        assert_eq!(menu.chosen(&app), Spot::Picture);
        menu.step(&app, 0, -1);
        menu.step(&app, 0, -1);
        assert_eq!(menu.chosen(&app), Spot::Record);
    }

    #[test]
    fn everything_in_focus_is_on_the_board() {
        let (app, friends) = (app(), Friends::default());
        for (asked, force) in [(false, false), (true, false), (true, true)] {
            let mut menu = menu(asked, force);
            for page in [Page::Main, Page::Close] {
                menu.turn(page);
                for spot in menu.rows(&app).into_iter().flatten() {
                    menu.go(spot);
                    let board = menu.board(&app, &friends);
                    let known = board.cards.iter().any(|card| match &card.items {
                        Items::Rows(rows) => rows.iter().any(|row| Some(row.id) == board.focus),
                        Items::Tools(tools) => tools.iter().any(|tool| Some(tool.id) == board.focus),
                        Items::Song(_) => false,
                    });
                    assert!(known, "{spot:?}");
                }
            }
        }
    }

    #[test]
    fn numbers_are_only_offered_where_they_work() {
        let (app, mut menu) = (app(), menu(false, false));
        let offered = |menu: &Menu| menu.rows(&app).concat().contains(&Spot::Numbers);
        assert!(!offered(&menu));
        menu.facts.numbers = Some(false);
        assert!(offered(&menu));
    }

    #[test]
    fn recordings_have_a_clock() {
        assert_eq!(clock(Duration::from_secs(65)), "1:05");
        assert_eq!(clock(Duration::from_secs(3661)), "1:01:01");
    }
}
