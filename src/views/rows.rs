//! A short list of rows with a white plate that travels between them, as in the filters and the list over everything.
use super::home;
use crate::{
    choices::Mark,
    input::Click,
    motion::{Feel, Spring, Still, snap, stretch},
    parts::{Covered, Fade, Flow, Icon, Line, Paint, Pose, Press, at, filling, icon, label, pill, plate},
    state::Action,
    theme,
};
use bevy::{ecs::system::SystemParam, prelude::*};

const PAD: f32 = 30.0;
const RADIUS: f32 = 30.0;
const KNOB: f32 = 36.0;
const SLIDER: f32 = 246.0;
/// Between two groups of rows, with a thin line in it.
const APART: f32 = 17.0;
/// Grey words on the dark panel and on the plate, and the empty part of a switch on both.
const QUIET: [Color; 2] = [theme::MUTED, Color::srgb(0.33, 0.33, 0.36)];
const FAINT: [Color; 2] = [Color::srgba(1.0, 1.0, 1.0, 0.18), Color::srgba(0.047, 0.047, 0.059, 0.18)];

#[derive(Clone, PartialEq, Debug)]
pub enum End {
    Nothing,
    /// There is more behind it.
    Arrow,
    Switch(bool),
    /// From 0 to 1.
    Slider(f32),
    Check(Mark),
}

impl End {
    /// Where the moving part of it belongs.
    fn value(&self) -> f32 {
        match self {
            End::Switch(on) => *on as u8 as f32,
            End::Slider(at) => *at,
            _ => 0.0,
        }
    }

    /// What has to be built again when it changes.
    fn shape(&self) -> Self {
        match self {
            End::Switch(_) => End::Switch(false),
            End::Slider(_) => End::Slider(0.0),
            other => other.clone(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub icon: Option<Icon>,
    pub words: String,
    /// Small, below the words.
    pub note: String,
    /// At the end, before the control.
    pub more: String,
    pub end: End,
    /// The first of a group.
    pub apart: bool,
    pub click: Action,
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Track,
    Knob,
    Fill,
    Handle,
}

struct Moving {
    entity: Entity,
    row: usize,
    dark: usize,
    what: What,
}

/// What drawing a list needs from the world.
#[derive(SystemParam)]
pub struct Kit<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub time: Res<'w, Time>,
    pub still: Res<'w, Still>,
    pub poses: Query<'w, 's, &'static mut Pose>,
    pub fades: Query<'w, 's, &'static mut Fade>,
    pub flows: Query<'w, 's, &'static mut Flow>,
    pub paints: Query<'w, 's, &'static mut Paint>,
    pub children: Query<'w, 's, &'static Children>,
}

impl Kit<'_, '_> {
    pub fn dt(&self) -> f32 {
        self.time.delta_secs().min(0.05)
    }

    pub fn put(&mut self, entity: Entity, at: Vec2, scale: Vec2) {
        home::put(&mut self.commands, &mut self.poses, entity, at, scale);
    }

    pub fn paint(&mut self, entity: Entity, color: Color) {
        if let Ok(mut paint) = self.paints.get_mut(entity) {
            paint.set_if_neq(Paint(color));
        }
    }

    pub fn fade(&mut self, entity: Entity, seen: f32) {
        if let Ok(mut fade) = self.fades.get_mut(entity) {
            fade.set_if_neq(Fade(seen.clamp(0.0, 1.0)));
        }
    }
}

struct Page {
    /// Comes and goes as a whole.
    root: Entity,
    inner: Entity,
    plate: Entity,
    moving: Vec<Moving>,
}

#[derive(Default)]
pub struct Rows {
    page: Option<Page>,
    /// Tells one list from the next, which comes in from the side.
    id: usize,
    shown: Vec<Row>,
    at: Spring,
    here: Spring,
    scroll: Spring,
    values: Vec<Spring>,
}

/// Where rows start, and where the last one ends.
fn tops(rows: &[Row], height: f32) -> (Vec<f32>, f32) {
    let mut y = 0.0;
    let tops = rows.iter().enumerate().map(|(index, row)| {
        y += if row.apart && index > 0 { APART } else { 0.0 };
        y += height;
        y - height
    });
    (tops.collect(), y)
}

/// The height of all rows together.
pub fn whole(rows: &[Row], height: f32) -> f32 {
    tops(rows, height).1
}

impl Rows {
    /// `parent` has to clip and to be as large as `room`.
    pub fn draw(
        &mut self,
        kit: &mut Kit,
        parent: Entity,
        room: Vec2,
        height: f32,
        id: usize,
        rows: &[Row],
        focus: Option<usize>,
        unit: f32,
    ) {
        let dt = kit.dt();
        let shapes: Vec<Row> = rows.iter().map(|row| Row { end: row.end.shape(), ..row.clone() }).collect();
        let (tops, end) = tops(rows, height);
        let at = focus.map_or(0, |at| at.min(rows.len().saturating_sub(1)));
        let top = tops.get(at).copied().unwrap_or(0.0);
        let most = (end - room.y).max(0.0);
        let rest = (top + height / 2.0 - room.y / 2.0).clamp(0.0, most);
        let new = self.page.is_none() || self.id != id;
        if new {
            let side = room.x * 0.5 * if id > self.id { 1.0 } else { -1.0 };
            let first = self.page.is_none();
            if let Some(mut flow) = self.page.take().and_then(|page| kit.flows.get_mut(page.root).ok()) {
                flow.leave(0, Vec2::new(-side, 0.0));
            }
            let root = kit.commands.spawn((filling(), Pickable::IGNORE, ChildOf(parent))).id();
            if !first {
                kit.commands.entity(root).insert(Flow::arrive(1, Vec2::new(side, 0.0)));
            } else {
                kit.commands.entity(root).insert(Flow::arrive(0, Vec2::ZERO));
            }
            (self.id, self.at, self.scroll) = (id, Spring::rest(top), Spring::rest(rest));
            self.here = Spring::rest(focus.is_some() as u8 as f32);
            self.page = Some(Page { root, inner: root, plate: root, moving: vec![] });
        }
        let Some(page) = &mut self.page else { return };
        if new || self.shown != shapes {
            if new || self.values.len() != rows.len() {
                self.values = rows.iter().map(|row| Spring::rest(row.end.value())).collect();
            }
            kit.commands.entity(page.root).despawn_related::<Children>();
            build(&mut kit.commands, page, rows, &tops, room.x, height);
            self.shown = shapes;
        }

        self.at.follow(top, kit.still.feel(Feel::QUICK), dt);
        self.here.follow(focus.is_some() as u8 as f32, Feel::QUICK, dt);
        self.scroll.follow(rest, kit.still.feel(Feel::from(17.0)), dt);
        let here = self.here.at.clamp(0.0, 1.0);
        let (plate, inner) = (page.plate, page.inner);
        let shape = stretch(self.at.speed()) * (0.96 + 0.04 * here);
        kit.put(plate, Vec2::new(0.0, self.at.at), shape);
        kit.put(inner, Vec2::new(0.0, -snap(self.scroll.at, unit)), Vec2::ONE);
        kit.fade(plate, here);
        for (value, row) in self.values.iter_mut().zip(rows) {
            value.follow(row.end.value(), kit.still.feel(Feel::QUICK), dt);
        }
        for part in &page.moving {
            let on = self.values.get(part.row).map_or(0.0, |value| value.at);
            let (ink, paper) = if part.dark == 1 { (theme::DARK, theme::WHITE) } else { (theme::WHITE, theme::DARK) };
            let light = on.clamp(0.0, 1.0);
            match part.what {
                What::Track => kit.paint(part.entity, FAINT[part.dark].mix(&ink, light)),
                What::Knob => {
                    kit.paint(part.entity, QUIET[part.dark].mix(&paper, light));
                    kit.put(part.entity, Vec2::new(36.0 * on, 0.0), Vec2::ONE);
                }
                What::Fill => kit.put(part.entity, Vec2::new((light - 1.0) * SLIDER, 0.0), Vec2::ONE),
                What::Handle => kit.put(part.entity, Vec2::new(light * (SLIDER - KNOB), 0.0), Vec2::ONE),
            }
        }
    }
}

fn build(commands: &mut Commands, page: &mut Page, rows: &[Row], tops: &[f32], width: f32, height: f32) {
    page.inner = commands.spawn((filling(), Pose::default(), Pickable::IGNORE, ChildOf(page.root))).id();
    page.moving.clear();
    layer(commands, page.inner, false, rows, tops, width, height, &mut page.moving);
    let shape = plate(at(0.0, 0.0, width, height), RADIUS.min(height / 2.0));
    page.plate = commands.spawn((shape, Fade(0.0), ChildOf(page.inner))).id();
    let dark = commands.spawn((filling(), Covered(page.plate), Pickable::IGNORE, ChildOf(page.inner))).id();
    layer(commands, dark, true, rows, tops, width, height, &mut page.moving);
}

fn layer(
    commands: &mut Commands,
    parent: Entity,
    dark: bool,
    rows: &[Row],
    tops: &[f32],
    width: f32,
    height: f32,
    moving: &mut Vec<Moving>,
) {
    let side = dark as usize;
    let (ink, paper) = if dark { (theme::DARK, theme::WHITE) } else { (theme::WHITE, theme::DARK) };
    let sized = |width: f32, height: f32| Node { width: px(width), height: px(height), flex_shrink: 0.0, ..default() };
    for (index, (row, top)) in rows.iter().zip(tops).enumerate() {
        if row.apart && index > 0 && !dark {
            let line = at(PAD, top - APART / 2.0 - 1.0, width - 2.0 * PAD, 2.0);
            commands.spawn((pill(line, theme::WHITE.with_alpha(0.12)), Pickable::IGNORE, ChildOf(parent)));
        }
        let node = Node {
            padding: px(PAD).horizontal(),
            column_gap: px(18),
            align_items: AlignItems::Center,
            ..at(0.0, *top, width, height)
        };
        let mut line = commands.spawn((node, ChildOf(parent)));
        if dark {
            line.insert(Pickable::IGNORE);
        } else {
            line.insert((Click(row.click), Press::default()));
        }
        line.with_children(|line| {
            if let Some(picture) = row.icon {
                line.spawn(icon(picture, 30.0, ink));
            }
            let words = Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_width: px(0),
                overflow: Overflow::clip(),
                ..default()
            };
            line.spawn((words, Pickable::IGNORE)).with_children(|words| {
                words.spawn((label(row.words.as_str(), 27.0, 600, ink), super::parts::Cut::new(row.words.as_str())));
                if !row.note.is_empty() {
                    words.spawn(label(row.note.as_str(), 19.0, 500, QUIET[side]));
                }
            });
            let mut mover = |entity, what| moving.push(Moving { entity, row: index, dark: side, what });
            if row.end == End::Slider(0.0) || matches!(row.end, End::Slider(_)) {
                // Nothing in it changes its size, so moving it costs no new layout.
                line.spawn((sized(SLIDER, KNOB), Pickable::IGNORE)).with_children(|slider| {
                    let track = Node { overflow: Overflow::clip(), ..at(0.0, KNOB / 2.0 - 6.0, SLIDER, 12.0) };
                    slider.spawn((pill(track, FAINT[side]), Pickable::IGNORE)).with_children(|track| {
                        mover(track.spawn((pill(at(0.0, 0.0, SLIDER, 12.0), ink), Pickable::IGNORE)).id(), What::Fill);
                    });
                    mover(slider.spawn((pill(at(0.0, 0.0, KNOB, KNOB), ink), Pickable::IGNORE)).id(), What::Handle);
                });
            }
            if !row.more.is_empty() {
                let wide = if matches!(row.end, End::Slider(_)) { px(58) } else { auto() };
                let node =
                    Node { width: wide, justify_content: JustifyContent::FlexEnd, flex_shrink: 0.0, ..default() };
                line.spawn((node, Pickable::IGNORE)).with_child(label(row.more.as_str(), 25.0, 500, QUIET[side]));
            }
            match &row.end {
                End::Nothing | End::Slider(_) => {}
                End::Arrow => {
                    _ = line.spawn((
                        Node { margin: px(-10).left(), ..default() },
                        children![icon(Icon::Next, 26.0, QUIET[side])],
                    ))
                }
                End::Switch(_) => {
                    let mut track = line.spawn((pill(sized(84.0, 48.0), FAINT[side]), Pickable::IGNORE));
                    mover(track.id(), What::Track);
                    track.with_children(|track| {
                        mover(
                            track.spawn((pill(at(6.0, 6.0, KNOB, KNOB), QUIET[side]), Pickable::IGNORE)).id(),
                            What::Knob,
                        );
                    });
                }
                End::Check(mark) => {
                    let on = matches!(mark, Mark::On);
                    let node = Node {
                        border: px(2).all(),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        ..sized(36.0, 36.0)
                    };
                    let edge = if on { ink } else { ink.with_alpha(0.4) };
                    let fill = pill(node, if on { ink } else { ink.with_alpha(0.0) });
                    let mut circle = line.spawn((fill, BorderColor::all(Color::NONE), Line(edge), Pickable::IGNORE));
                    match mark {
                        Mark::On => _ = circle.with_child(icon(Icon::Check, 24.0, paper)),
                        Mark::Some => _ = circle.with_child(icon(Icon::Minus, 22.0, ink)),
                        _ => {}
                    }
                }
            }
        });
    }
}
