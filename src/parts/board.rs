//! A column of cards with rows, buttons and the music that plays, such as the quick menu.
//!
//! Whoever owns the board says what is on it with `Board`, on every frame if they like; only what changed is built
//! again. What the mouse does comes back as `Touched`. The board takes the height of its node, and knows nothing about
//! the window it is in.
use super::{
    Animate, Covered, Fit, Flow, Icon, Paint, Pose, Press, at, avatar, filling, icon, label, picture, pill, plate,
};
use crate::{
    motion::{Feel, Spring, Still, snap},
    theme,
    views::{Draw, parts::Cut},
};
use bevy::{
    camera::NormalizedRenderTarget,
    picking::{
        events::{PointerClick, PointerDrag, PointerPress},
        pointer::{Location, PointerButton},
    },
    prelude::*,
};
use std::path::PathBuf;

/// How wide a board is made to be.
pub const WIDTH: f32 = 640.0;
const GAP: f32 = 16.0;
const PAD: f32 = 14.0;
const TOP: f32 = 76.0;
const ROW: f32 = WIDTH - 2.0 * PAD;
const SLEEVE: f32 = 150.0;
const CIRCLE: f32 = 84.0;
const TOOLS: f32 = 166.0;
/// The line of a slider, and where it starts in its row.
const SLIDE: f32 = 270.0;
const SLIDE_AT: f32 = 212.0;
const HANDLE: f32 = 36.0;
const CARD: Color = Color::srgba(0.102, 0.102, 0.122, 0.985);
/// Colours are mixed as light, so these are fainter than they look.
const FAINT: Color = Color::srgba(1.0, 1.0, 1.0, 0.0165);
const BED: f32 = 0.055;
const GREY: Color = Color::srgb(0.353, 0.353, 0.384);

/// Everything on it. Ids are the owner's own; no two things on one board may share one.
#[derive(Component, Clone, Default, PartialEq, Debug)]
#[require(Pose, State)]
pub struct Board {
    pub head: Head,
    pub cards: Vec<Card>,
    /// What the plate is on.
    pub focus: Option<u32>,
    /// How far a row that has to be held is filled, from 0 to 1.
    pub filled: f32,
    /// In the middle of its height instead of at the top.
    pub centered: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Head {
    /// The time, and small things to know at the other end: their words turn red when they matter.
    Time(String, Vec<(Icon, String, bool)>),
    /// Large words, with a small line for what is worth knowing.
    Words(String, String),
}

impl Default for Head {
    fn default() -> Self {
        Head::Words(String::new(), String::new())
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Card {
    pub id: u32,
    pub items: Items,
    /// It lies at the bottom, whatever is above it.
    pub last: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Items {
    Rows(Vec<Row>),
    /// Round buttons with a word below them.
    Tools(Vec<Tool>),
    Song(Sleeve),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub id: u32,
    pub height: f32,
    pub face: Face,
    pub words: String,
    /// Smaller words below.
    pub note: String,
    pub end: End,
    /// A press is not enough: `Board::filled` shows how long it is held.
    pub hold: bool,
}

impl Row {
    pub fn new(id: u32, picture: Icon, words: impl Into<String>) -> Self {
        Self {
            id,
            height: 88.0,
            face: Face::Icon(picture),
            words: words.into(),
            note: String::new(),
            end: End::Nothing,
            hold: false,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Face {
    /// Words alone.
    Bare,
    Icon(Icon),
    /// Their picture, or the first letter of their name.
    Person(Option<PathBuf>, Color),
}

#[derive(Clone, PartialEq, Debug)]
pub enum End {
    Nothing,
    /// Leads to a choice.
    Value(String),
    /// In percent. It may be more than 100.
    Slider(u32),
    Cover(Option<PathBuf>),
    /// A button or key.
    Sign(super::prompt::Prompt),
    /// One of several, and whether it is the one.
    Chosen(bool),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tool {
    pub id: u32,
    pub picture: Icon,
    pub words: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Sleeve {
    pub picture: Option<PathBuf>,
    pub title: String,
    pub artist: String,
    /// Back, the one in the middle, and on. None for what this player can't do.
    pub buttons: [Option<(u32, Icon)>; 3],
}

/// Something on a board was used with the mouse.
#[derive(Message, Clone, Copy, PartialEq, Debug)]
pub struct Touched {
    pub board: Entity,
    pub id: u32,
    pub how: How,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Click,
    /// The button went down on a row that has to be held.
    Hold,
    /// A slider was moved, to this many percent.
    Slide(u32),
}

/// The part that takes the mouse.
#[derive(Component)]
struct Target {
    board: Entity,
    id: u32,
    hold: bool,
}
#[derive(Component)]
struct Slider {
    board: Entity,
    id: u32,
}
/// Parts of a slider that follow its value.
#[derive(Component)]
enum Live {
    Fill(Entity, u32),
    Handle(Entity, u32),
}
#[derive(Component)]
struct Number(Entity, u32);

/// What is on screen.
#[derive(Component, Default)]
struct State {
    layers: Option<Layers>,
    head: Option<(Head, Entity)>,
    cards: Vec<Shown>,
    /// Left, top, width, height and roundness of the plate, and how strong the bed of a held row is.
    spot: Option<[Spring; 5]>,
    bed: Spring,
    slides: Vec<(u32, Spring)>,
}

#[derive(Clone, Copy)]
struct Layers {
    bed: Entity,
    plate: Entity,
    dark: Entity,
}

struct Shown {
    card: Card,
    light: Entity,
    dark: Entity,
    top: Spring,
    height: Spring,
}

pub fn plugin(app: &mut bevy::app::App) {
    app.add_message::<Touched>()
        // It also has to be drawn while the rest of the app has made way for a game.
        .add_systems(Update, draw.after(Draw).before(Animate))
        .add_observer(
            |mut event: On<PointerClick>,
             targets: Query<&Target>,
             sliders: Query<(), With<Slider>>,
             mut touched: MessageWriter<Touched>| {
                // A slider is moved and not pressed.
                if sliders.contains(event.entity) {
                    event.propagate(false);
                } else if event.button == PointerButton::Primary
                    && let Ok(target) = targets.get(event.entity)
                {
                    event.propagate(false);
                    touched.write(Touched { board: target.board, id: target.id, how: How::Click });
                }
            },
        )
        .add_observer(
            |event: On<PointerPress>,
             targets: Query<&Target>,
             sliders: Sliders,
             windows: Query<&Window>,
             mut touched: MessageWriter<Touched>| {
                if event.button != PointerButton::Primary {
                    return;
                }
                if let Ok(target) = targets.get(event.entity)
                    && target.hold
                {
                    touched.write(Touched { board: target.board, id: target.id, how: How::Hold });
                }
                touched.write_batch(slide(event.entity, &event.pointer.location(), &sliders, &windows));
            },
        )
        .add_observer(
            |event: On<PointerDrag>, sliders: Sliders, windows: Query<&Window>, mut touched: MessageWriter<Touched>| {
                if event.button == PointerButton::Primary {
                    touched.write_batch(slide(event.entity, &event.pointer.location(), &sliders, &windows));
                }
            },
        );
}

type Sliders<'w, 's> = Query<'w, 's, (&'static Slider, &'static ComputedNode, &'static UiGlobalTransform)>;

/// What dragging on a slider asks for. The pointer is measured in units of its window, and nodes in pixels.
fn slide(entity: Entity, pointer: &Location, sliders: &Sliders, windows: &Query<&Window>) -> Option<Touched> {
    let (slider, node, place) = sliders.get(entity).ok()?;
    let NormalizedRenderTarget::Window(window) = pointer.target else { return None };
    let x = pointer.position.x * windows.get(window.entity()).ok()?.scale_factor();
    let scale = node.size.x / SLIDE;
    let left = place.translation.x - node.size.x / 2.0 + HANDLE / 2.0 * scale;
    let part = ((x - left) / ((SLIDE - HANDLE) * scale).max(1.0)).clamp(0.0, 1.0);
    Some(Touched { board: slider.board, id: slider.id, how: How::Slide((part * 100.0).round() as u32) })
}

impl Items {
    fn height(&self) -> f32 {
        match self {
            Items::Rows(rows) => rows.iter().map(|row| row.height).sum::<f32>() + 2.0 * PAD,
            Items::Tools(_) => TOOLS,
            Items::Song(_) => SLEEVE + 2.0 * PAD,
        }
    }

    /// Where something is in its card, how round it is, and whether it has to be held.
    fn find(&self, id: u32) -> Option<(Rect, f32, bool)> {
        match self {
            Items::Rows(rows) => {
                let at = rows.iter().position(|row| row.id == id)?;
                let top = PAD + rows[..at].iter().map(|row| row.height).sum::<f32>();
                Some((Rect::new(PAD, top, PAD + ROW, top + rows[at].height), 32.0, rows[at].hold))
            }
            Items::Tools(tools) => {
                let at = tools.iter().position(|tool| tool.id == id)?;
                Some((around(tool_middle(at, tools.len()), CIRCLE), CIRCLE / 2.0, false))
            }
            Items::Song(song) => {
                let at = song.buttons.iter().position(|button| button.is_some_and(|(known, _)| known == id))?;
                let size = if at == 1 { 72.0 } else { 60.0 };
                Some((around(song_middle(at), size), size / 2.0, false))
            }
        }
    }

    /// The same without what a slider shows, which moves without being built again.
    fn still(&self) -> Self {
        let mut still = self.clone();
        if let Items::Rows(rows) = &mut still {
            for row in rows {
                if let End::Slider(value) = &mut row.end {
                    *value = 0;
                }
            }
        }
        still
    }
}

fn around(middle: Vec2, size: f32) -> Rect {
    Rect::from_center_size(middle, Vec2::splat(size))
}

fn tool_middle(at: usize, count: usize) -> Vec2 {
    let wide = ROW / count.max(1) as f32;
    Vec2::new(PAD + (at as f32 + 0.5) * wide, PAD + 12.0 + CIRCLE / 2.0)
}

fn song_middle(at: usize) -> Vec2 {
    Vec2::new([206.0, 284.0, 362.0][at], 123.0)
}

impl Board {
    /// Top of the head, and of every card, on a board of this height.
    fn tops(&self, height: f32) -> (f32, Vec<f32>) {
        let count = self.cards.len() as f32;
        let all = self.cards.iter().map(|card| card.items.height()).sum::<f32>() + (count - 1.0).max(0.0) * GAP;
        // The words above are not counted, so that the cards are what is in the middle.
        let head = match &self.head {
            Head::Words(_, note) if !note.is_empty() => TOP + 48.0,
            _ => TOP,
        };
        let mut y = if self.centered { ((height - all) / 2.0 + 24.0).max(head + GAP) } else { head + GAP };
        let head = y - GAP - head;
        let tops = self.cards.iter().map(|card| {
            let mine = card.items.height();
            // What does not fit goes on below, where the window ends a little later than the board.
            let top = if card.last { y.max(height - mine) } else { y };
            y = top + mine + GAP;
            top
        });
        (head, tops.collect())
    }

    /// Where something is on the board, how round it is, and whether it has to be held.
    fn find(&self, id: u32, height: f32) -> Option<(Rect, f32, bool)> {
        let (_, tops) = self.tops(height);
        self.cards.iter().zip(tops).find_map(|(card, top)| {
            let (area, round, hold) = card.items.find(id)?;
            let by = Vec2::new(0.0, top);
            Some((Rect { min: area.min + by, max: area.max + by }, round, hold))
        })
    }
}

fn draw(
    time: Res<Time>,
    still: Res<Still>,
    mut boards: Query<(Entity, &Board, &mut State, &ComputedNode)>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<(&mut Pose, &mut Node), Without<Live>>,
    mut paints: Query<&mut Paint>,
    mut lives: Query<(&Live, &mut Pose, &mut Node)>,
    mut numbers: Query<(&Number, &mut Text)>,
    mut commands: Commands,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, board, mut state, node) in &mut boards {
        let unit = 1.0 / node.inverse_scale_factor().max(0.001);
        let height = node.size().y / unit;
        if height <= 0.0 {
            continue;
        }
        let state = &mut *state;
        let layers = *state.layers.get_or_insert_with(|| layers(&mut commands, entity));
        let (head_top, tops) = board.tops(height);
        let fresh = state.cards.is_empty() && state.head.is_none();
        let from = Vec2::new(if fresh { 0.0 } else { 80.0 }, 0.0);

        // The words above.
        if state.head.as_ref().is_none_or(|(head, _)| *head != board.head) {
            // The time changes in place; another kind of head comes and goes.
            let same = matches!((&state.head, &board.head), (Some((Head::Time(..), _)), Head::Time(..)));
            if let Some((_, old)) = state.head.take() {
                match flows.get_mut(old) {
                    Ok(mut flow) if !same => flow.leave(0, Vec2::ZERO),
                    _ => commands.entity(old).despawn(),
                }
            }
            let new = head(&mut commands, entity, &board.head, head_top);
            if !same {
                commands.entity(new).insert(Flow::arrive(0, from));
            }
            state.head = Some((board.head.clone(), new));
        }

        // Cards that are gone, new, or different.
        state.cards.retain(|shown| {
            let stays = board.cards.iter().any(|card| card.id == shown.card.id);
            if !stays {
                for part in [shown.light, shown.dark] {
                    match flows.get_mut(part) {
                        Ok(mut flow) => flow.leave(0, Vec2::ZERO),
                        Err(_) => commands.entity(part).despawn(),
                    }
                }
            }
            stays
        });
        for (order, (card, top)) in board.cards.iter().zip(&tops).enumerate() {
            let wanted = Card { items: card.items.still(), ..card.clone() };
            let tall = card.items.height();
            let at_card = state.cards.iter().position(|shown| shown.card.id == card.id);
            let shown = match at_card {
                Some(at) => &mut state.cards[at],
                None => {
                    let place = || Pose::at(0.0, *top);
                    let node = || Node {
                        border_radius: BorderRadius::all(px(44)),
                        overflow: Overflow::clip(),
                        ..at(0.0, 0.0, WIDTH, tall)
                    };
                    let flow = || Flow::arrive(order + 1, from);
                    let light = commands
                        .spawn((node(), BackgroundColor(Color::NONE), Paint(CARD), place(), flow(), ChildOf(entity)))
                        .id();
                    let dark = commands.spawn((node(), place(), flow(), Pickable::IGNORE, ChildOf(layers.dark))).id();
                    fill(&mut commands, entity, light, &card.items, false);
                    fill(&mut commands, entity, dark, &card.items, true);
                    let (top, height) = (Spring::rest(*top), Spring::rest(tall));
                    state.cards.push(Shown { card: wanted, light, dark, top, height });
                    continue;
                }
            };
            if shown.card != wanted {
                for (part, dark) in [(shown.light, false), (shown.dark, true)] {
                    commands.entity(part).despawn_related::<Children>();
                    fill(&mut commands, entity, part, &card.items, dark);
                }
                shown.card = wanted;
            }
            shown.top.follow(*top, still.feel(Feel::NORMAL), dt);
            shown.height.follow(tall, still.feel(Feel::NORMAL), dt);
            for part in [shown.light, shown.dark] {
                let Ok((mut pose, mut node)) = poses.get_mut(part) else { continue };
                let place = Vec2::new(0.0, snap(shown.top.at, unit));
                if pose.at != place {
                    pose.at = place;
                }
                if node.height != px(shown.height.at) {
                    node.height = px(shown.height.at);
                }
            }
        }

        // The plate, which is as wide as a held row is full.
        if let Some((area, round, hold)) = board.focus.and_then(|id| board.find(id, height)) {
            let full = if hold { board.filled.clamp(0.0, 1.0) } else { 1.0 };
            let goals = [area.min.x, area.min.y, area.width(), area.height(), round];
            let spot = state.spot.get_or_insert(goals.map(Spring::rest));
            for (spring, goal) in spot.iter_mut().zip(goals) {
                spring.follow(goal, still.feel(Feel::QUICK), dt);
            }
            state.bed.follow(hold as u8 as f32, Feel::QUICK, dt);
            let [x, y, wide, tall, round] = spot.map(|spring| snap(spring.at, unit));
            for (part, wide) in [(layers.bed, wide), (layers.plate, wide * full)] {
                let Ok((mut pose, mut node)) = poses.get_mut(part) else { continue };
                if pose.at != Vec2::new(x, y) {
                    pose.at = Vec2::new(x, y);
                }
                let radius = BorderRadius::all(px(round));
                if node.width != px(wide) || node.height != px(tall) || node.border_radius != radius {
                    (node.width, node.height, node.border_radius) = (px(wide), px(tall), radius);
                }
            }
            if let Ok(mut paint) = paints.get_mut(layers.bed) {
                paint.set_if_neq(Paint(theme::WHITE.with_alpha(BED * state.bed.at.clamp(0.0, 1.0))));
            }
        }

        // Sliders follow their values.
        for (id, value) in board.sliders() {
            if !state.slides.iter().any(|(known, _)| *known == id) {
                state.slides.push((id, Spring::rest(value as f32)));
            }
            let Some((_, spring)) = state.slides.iter_mut().find(|(known, _)| *known == id) else { continue };
            spring.follow(value as f32, still.feel(Feel::from(30.0)), dt);
        }
    }

    for (live, mut pose, mut node) in &mut lives {
        let (Live::Fill(board, id) | Live::Handle(board, id)) = *live;
        let Ok((_, _, state, _)) = boards.get(board) else { continue };
        let Some((_, spring)) = state.slides.iter().find(|(known, _)| *known == id) else { continue };
        // Louder than all of it is still the end of the line.
        let along = (spring.at / 100.0).clamp(0.0, 1.0) * (SLIDE - HANDLE);
        match live {
            Live::Fill(..) if node.width != px(along + HANDLE / 2.0) => node.width = px(along + HANDLE / 2.0),
            Live::Handle(..) if pose.at.x != along => pose.at.x = along,
            _ => {}
        }
    }
    for (&Number(board, id), mut text) in &mut numbers {
        let Some(value) = boards.get(board).ok().and_then(|(_, board, ..)| board.slider(id)) else { continue };
        let words = value.to_string();
        if text.0 != words {
            text.0 = words;
        }
    }
}

impl Board {
    fn slider(&self, wanted: u32) -> Option<u32> {
        self.sliders().find(|(id, _)| *id == wanted).map(|(_, value)| value)
    }

    /// Every slider and its value.
    fn sliders(&self) -> impl Iterator<Item = (u32, u32)> {
        let rows = self.cards.iter().filter_map(|card| match &card.items {
            Items::Rows(rows) => Some(rows),
            _ => None,
        });
        rows.flatten().filter_map(|row| match row.end {
            End::Slider(value) => Some((row.id, value)),
            _ => None,
        })
    }
}

fn layers(commands: &mut Commands, board: Entity) -> Layers {
    let bed =
        (at(0.0, 0.0, 0.0, 0.0), BackgroundColor(Color::NONE), Paint(Color::NONE), Pose::default(), Pickable::IGNORE);
    let bed = commands.spawn((bed, ZIndex(1), ChildOf(board))).id();
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, 0.0), 32.0), ZIndex(2), ChildOf(board))).id();
    let dark = commands.spawn((filling(), Covered(plate), Pickable::IGNORE, ZIndex(3), ChildOf(board))).id();
    Layers { bed, plate, dark }
}

fn head(commands: &mut Commands, board: Entity, head: &Head, top: f32) -> Entity {
    let node = Node { padding: px(30).horizontal(), ..at(0.0, top, WIDTH, TOP) };
    match head {
        Head::Time(time, notes) => commands
            .spawn((
                Node { align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween, ..node },
                Pickable::IGNORE,
                ChildOf(board),
            ))
            .with_children(|row| {
                row.spawn(label(time, 62.0, 800, theme::WHITE));
                let end = Node { align_items: AlignItems::Center, column_gap: px(30), ..default() };
                row.spawn((end, Pickable::IGNORE)).with_children(|end| {
                    for (picture, words, bad) in notes {
                        let pair = Node { align_items: AlignItems::Center, column_gap: px(14), ..default() };
                        end.spawn((pair, Pickable::IGNORE)).with_children(|pair| {
                            pair.spawn(icon(*picture, 34.0, theme::WHITE));
                            if !words.is_empty() {
                                pair.spawn(label(words, 25.0, 600, if *bad { theme::BAD } else { theme::WHITE }));
                            }
                        });
                    }
                });
            })
            .id(),
        Head::Words(words, note) => commands
            .spawn((
                Node { flex_direction: FlexDirection::Column, row_gap: px(10), ..node },
                Pickable::IGNORE,
                ChildOf(board),
            ))
            .with_children(|column| {
                column.spawn(label(words, 62.0, 800, theme::WHITE));
                if !note.is_empty() {
                    column
                        .spawn((cut_line(), Pickable::IGNORE))
                        .with_child((label(note, 23.0, 600, theme::SOFT), Cut::new(note)));
                }
            })
            .id(),
    }
}

/// Words that are too long for this end with an ellipsis.
fn cut_line() -> Node {
    Node { width: percent(100), min_width: px(0), overflow: Overflow::clip(), ..default() }
}

/// What is on a card. The dark copy shows where the plate is.
fn fill(commands: &mut Commands, board: Entity, card: Entity, items: &Items, dark: bool) {
    let ink = if dark { theme::DARK } else { theme::WHITE };
    commands.entity(card).with_children(|card| match items {
        Items::Rows(rows) => {
            let mut top = PAD;
            for row in rows {
                fill_row(card, board, row, top, dark);
                top += row.height;
            }
        }
        Items::Tools(tools) => {
            for (index, tool) in tools.iter().enumerate() {
                let area = around(tool_middle(index, tools.len()), CIRCLE);
                circle(card, board, area, tool.id, tool.picture, 34.0, if dark { None } else { Some(FAINT) }, ink);
                if !dark {
                    let words = Node {
                        justify_content: JustifyContent::Center,
                        ..at(area.center().x - 80.0, area.max.y + 10.0, 160.0, 24.0)
                    };
                    card.spawn((words, Pickable::IGNORE)).with_child(label(&tool.words, 20.0, 600, theme::SOFT));
                }
            }
        }
        Items::Song(song) => {
            if !dark {
                let node = Node {
                    border_radius: BorderRadius::all(px(30)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..at(PAD, PAD, SLEEVE, SLEEVE)
                };
                card.spawn((node, BackgroundColor(Color::NONE), Paint(theme::tint(&song.title)), Pickable::IGNORE))
                    .with_children(|sleeve| {
                        sleeve.spawn(icon(Icon::Disc, 54.0, theme::WHITE.with_alpha(0.4)));
                        let cover = Node { border_radius: BorderRadius::all(px(30)), ..filling() };
                        sleeve.spawn(picture(song.picture.clone(), 320, Fit::Cover(1.0), cover));
                    });
                for (top, words, size, weight, color) in
                    [(19.0, &song.title, 27.0, 700, theme::WHITE), (53.0, &song.artist, 21.0, 500, theme::MUTED)]
                {
                    let line = Node { overflow: Overflow::clip(), ..at(190.0, top, 420.0, size * 1.3) };
                    card.spawn((line, Pickable::IGNORE))
                        .with_child((label(words, size, weight, color), Cut::new(words)));
                }
            }
            for (index, button) in song.buttons.iter().enumerate() {
                let &Some((id, picture)) = button else { continue };
                let middle = index == 1;
                let area = around(song_middle(index), if middle { 72.0 } else { 56.0 });
                let paper = (middle && !dark).then_some(FAINT);
                circle(card, board, area, id, picture, if middle { 34.0 } else { 30.0 }, paper, ink);
            }
        }
    });
}

fn circle(
    card: &mut ChildSpawnerCommands,
    board: Entity,
    area: Rect,
    id: u32,
    picture: Icon,
    size: f32,
    paper: Option<Color>,
    ink: Color,
) {
    let node = Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..at(area.min.x, area.min.y, area.width(), area.height())
    };
    let mut button = card.spawn(pill(node, paper.unwrap_or(Color::NONE)));
    if ink == theme::DARK {
        button.insert(Pickable::IGNORE);
    } else {
        button.insert((Target { board, id, hold: false }, Press::default()));
    }
    button.with_child(icon(picture, size, ink));
}

fn fill_row(card: &mut ChildSpawnerCommands, board: Entity, row: &Row, top: f32, dark: bool) {
    let ink = if dark { theme::DARK } else { theme::WHITE };
    let quiet = if dark { GREY } else { theme::MUTED };
    let large = row.height > 95.0;
    let left = match row.face {
        Face::Person(..) => 14.0,
        Face::Bare => 30.0,
        Face::Icon(_) if large => 34.0,
        Face::Icon(_) => 30.0,
    };
    let node = Node {
        padding: UiRect { left: px(left), right: px(28), ..default() },
        column_gap: px(if large { 24 } else { 18 }),
        align_items: AlignItems::Center,
        ..at(PAD, top, ROW, row.height)
    };
    let mut line = card.spawn(node);
    if dark {
        line.insert(Pickable::IGNORE);
    } else {
        line.insert(Target { board, id: row.id, hold: row.hold });
    }
    line.with_children(|line| {
        match &row.face {
            Face::Bare => {}
            Face::Icon(picture) => _ = line.spawn(icon(*picture, if large { 36.0 } else { 32.0 }, ink)),
            Face::Person(path, color) => _ = line.spawn(avatar(&row.words, path.clone(), *color, Some(theme::ONLINE))),
        }
        let words = Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            overflow: Overflow::clip(),
            ..default()
        };
        let size = if large {
            29.0
        } else if matches!(row.face, Face::Person(..)) || row.height < 60.0 {
            23.0
        } else {
            27.0
        };
        line.spawn((words, Pickable::IGNORE)).with_children(|words| {
            words.spawn((label(&row.words, size, 700, ink), Cut::new(&row.words)));
            if !row.note.is_empty() {
                words.spawn((label(&row.note, 19.0, 500, quiet), Cut::new(&row.note)));
            }
        });
        match &row.end {
            End::Nothing => {}
            End::Value(value) => {
                let room = Node { max_width: px(330), flex_shrink: 0.0, overflow: Overflow::clip(), ..default() };
                line.spawn((room, Pickable::IGNORE)).with_child((label(value, 27.0, 500, quiet), Cut::new(value)));
                line.spawn(icon(Icon::Next, 26.0, quiet));
            }
            End::Sign(sign) => _ = line.spawn(super::prompt::prompt(*sign, (row.height - 12.0).min(48.0), ink)),
            End::Chosen(chosen) => {
                if *chosen {
                    line.spawn(icon(Icon::Check, 32.0, ink));
                }
            }
            End::Cover(path) => {
                let node = Node {
                    width: px(44),
                    height: px(54),
                    flex_shrink: 0.0,
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                };
                line.spawn(picture(path.clone(), 128, Fit::Cover(44.0 / 54.0), node));
            }
            End::Slider(value) => {
                // Taller than the line, so that it is easy to grab.
                let mut slide = line.spawn(at(SLIDE_AT, 0.0, SLIDE, row.height));
                if dark {
                    slide.insert(Pickable::IGNORE);
                } else {
                    slide.insert(Slider { board, id: row.id });
                }
                let middle = row.height / 2.0;
                slide.with_children(|slide| {
                    let faint = if dark { theme::DARK.with_alpha(0.32) } else { theme::WHITE.with_alpha(0.03) };
                    slide.spawn((pill(at(0.0, middle - 6.0, SLIDE, 12.0), faint), Pickable::IGNORE));
                    slide.spawn((
                        pill(at(0.0, middle - 6.0, 12.0, 12.0), ink),
                        Live::Fill(board, row.id),
                        Pickable::IGNORE,
                    ));
                    slide.spawn((
                        pill(at(0.0, middle - HANDLE / 2.0, HANDLE, HANDLE), ink),
                        Live::Handle(board, row.id),
                        Pickable::IGNORE,
                    ));
                });
                let number = Node { width: px(80), justify_content: JustifyContent::FlexEnd, ..default() };
                line.spawn((number, Pickable::IGNORE))
                    .with_child((label(value.to_string(), 27.0, 600, ink), Number(board, row.id)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Board {
        let rows = vec![
            Row { end: End::Slider(60), ..Row::new(1, Icon::Speaker, "Volume") },
            Row { hold: true, ..Row::new(2, Icon::Power, "Turn off") },
        ];
        let tools = ["Search", "Sleep"].iter().zip(3..).map(|(words, id)| Tool {
            id,
            picture: Icon::Moon,
            words: (*words).into(),
        });
        Board {
            head: Head::Time("18:20".into(), vec![]),
            cards: vec![
                Card { id: 0, items: Items::Rows(rows), last: false },
                Card { id: 1, items: Items::Tools(tools.collect()), last: true },
            ],
            focus: Some(1),
            ..default()
        }
    }

    #[test]
    fn cards_follow_each_other_and_the_last_lies_at_the_bottom() {
        let board = board();
        let (head, tops) = board.tops(900.0);
        assert_eq!((head, &*tops), (0.0, &[92.0, 900.0 - TOOLS][..]));
        // Too low for everything: nothing overlaps.
        assert_eq!(board.tops(300.0).1, [92.0, 92.0 + 204.0 + GAP]);
        let (held, _, hold) = board.find(2, 900.0).unwrap();
        assert!(hold && held.min == Vec2::new(PAD, 92.0 + PAD + 88.0));
        let (tool, round, _) = board.find(4, 900.0).unwrap();
        assert!(round == CIRCLE / 2.0 && tool.max.x < WIDTH && tool.min.x > WIDTH / 2.0);
        assert!(board.find(9, 900.0).is_none());
    }

    #[test]
    fn a_slider_moves_without_being_built_again() {
        let (mut louder, quiet) = (board(), board());
        let Items::Rows(rows) = &mut louder.cards[0].items else { unreachable!() };
        rows[0].end = End::Slider(65);
        assert!(louder != quiet && louder.cards[0].items.still() == quiet.cards[0].items.still());
        assert_eq!((louder.slider(1), louder.slider(2)), (Some(65), None));
    }
}
