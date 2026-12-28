//! Switches, sliders and buttons at the end of a row, as in the settings and the options of a game.
//!
//! Every row exists twice, light on dark and dark on white. See `cards`.
use crate::{
    input::Click,
    parts::{Paint, Pose, at, centered, label, pill, sized},
    state::App,
    theme,
    worker::Worker,
};
use bevy::{
    picking::{
        events::{PointerDrag, PointerPress},
        pointer::PointerButton,
    },
    prelude::*,
};

/// What is not chosen. It looks like 17% white in a design tool, as the interface mixes colours in linear light.
pub const HALF: Color = Color::srgba(1.0, 1.0, 1.0, 0.035);
const HALF_ON_WHITE: Color = Color::srgba(0.047, 0.047, 0.059, 0.29);
const SLIDE: f32 = 300.0;
const HANDLE: f32 = 36.0;

/// The colours in one of the two copies.
#[derive(Clone, Copy)]
pub struct Inks {
    pub ink: Color,
    pub paper: Color,
    pub faint: Color,
    pub quiet: Color,
}

pub fn inks(dark: bool) -> Inks {
    if dark {
        Inks { ink: theme::DARK, paper: theme::WHITE, faint: HALF_ON_WHITE, quiet: theme::QUIET_DARK }
    } else {
        Inks { ink: theme::WHITE, paper: theme::DARK, faint: HALF, quiet: theme::MUTED }
    }
}

/// Dark letters on white look thinner than white ones on dark.
pub fn weight(dark: bool) -> u16 {
    if dark { 700 } else { 600 }
}

/// The dark copy is on top and must let the mouse through.
pub fn pickable(dark: bool) -> Pickable {
    if dark { Pickable::IGNORE } else { Pickable::default() }
}

#[derive(Clone, Copy)]
pub enum Part {
    Track,
    Knob,
    Fill,
    Handle,
    /// The text next to a slider.
    Value,
}

impl Part {
    /// Shows a switch or slider at this position, from 0 to 1.
    pub fn draw(
        self,
        along: f32,
        dark: bool,
        paint: Option<Mut<Paint>>,
        pose: Option<Mut<Pose>>,
        node: &mut Mut<Node>,
    ) {
        let Inks { ink, paper, faint, quiet } = inks(dark);
        let color = match self {
            Part::Track => Some(faint.mix(&ink, along)),
            Part::Knob => Some(quiet.mix(&paper, along)),
            _ => None,
        };
        if let (Some(color), Some(mut paint)) = (color, paint) {
            paint.set_if_neq(Paint(color));
        }
        let x = match self {
            Part::Knob => along * HANDLE,
            Part::Handle => along * (SLIDE - HANDLE),
            _ => 0.0,
        };
        if let Some(mut pose) = pose {
            let wanted = Pose { at: Vec2::new(x, 0.0), ..*pose };
            pose.set_if_neq(wanted);
        }
        let width = px(along * (SLIDE - HANDLE) + HANDLE / 2.0);
        if matches!(self, Part::Fill) && node.width != width {
            node.width = width;
        }
    }
}

/// `moving` creates the component that marks the moving part.
pub fn switch<C: Component>(end: &mut ChildSpawnerCommands, dark: bool, moving: impl Fn(Part) -> C) {
    let Inks { faint, quiet, .. } = inks(dark);
    let knob = (pill(at(6.0, 6.0, HANDLE, HANDLE), quiet), moving(Part::Knob), Pickable::IGNORE);
    end.spawn((pill(sized(84.0, 48.0), faint), moving(Part::Track), Pickable::IGNORE)).with_child(knob);
}

/// `held` is the component that `drag` looks for.
pub fn slider<C: Component>(
    end: &mut ChildSpawnerCommands,
    dark: bool,
    held: impl Component,
    moving: impl Fn(Part) -> C,
) {
    let Inks { ink, faint, .. } = inks(dark);
    // Taller than the line, so that it is easy to grab.
    end.spawn((sized(SLIDE, 72.0), held, pickable(dark))).with_children(|slide| {
        slide.spawn((pill(at(0.0, 30.0, SLIDE, 12.0), faint), Pickable::IGNORE));
        slide.spawn((pill(at(0.0, 30.0, 12.0, 12.0), ink), moving(Part::Fill), Pickable::IGNORE));
        slide.spawn((pill(at(0.0, 18.0, HANDLE, HANDLE), ink), moving(Part::Handle), Pickable::IGNORE));
    });
    let value = Node { width: px(66), justify_content: JustifyContent::FlexEnd, ..default() };
    end.spawn((value, Pickable::IGNORE)).with_child((label("", 27.0, weight(dark), ink), moving(Part::Value)));
}

/// One of the two arrows around a choice.
pub fn arrow(glyph: &str, dark: bool, click: Click) -> impl Bundle {
    (centered(sized(48.0, 72.0)), click, pickable(dark), children![label(glyph, 34.0, 600, inks(dark).quiet)])
}

/// The only button of a row.
pub fn button(end: &mut ChildSpawnerCommands, words: &str, dark: bool) {
    let Inks { ink, paper, .. } = inks(dark);
    let (fill, ink) = if dark { (ink, paper) } else { (HALF, ink) };
    end.spawn((pill(button_node(0), fill), Pickable::IGNORE)).with_child(label(words, 22.0, 700, ink));
}

/// Two buttons of which one has the focus.
pub fn buttons(
    end: &mut ChildSpawnerCommands,
    words: [&str; 2],
    chosen: usize,
    dark: bool,
    click: impl Fn(usize) -> Click,
) {
    let Inks { ink, paper, faint, .. } = inks(dark);
    for (index, words) in words.into_iter().enumerate() {
        let (fill, ink) = if index == chosen { (ink, paper) } else { (faint, ink) };
        end.spawn((pill(button_node(index), fill), click(index), pickable(dark)))
            .with_child(label(words, 22.0, 700, ink));
    }
}

fn button_node(index: usize) -> Node {
    let margin = px(if index == 0 { 0 } else { 10 }).left();
    Node { height: px(60), padding: px(28).horizontal(), margin, ..centered(default()) }
}

type Sliders<'w, 's, S> =
    (Query<'w, 's, (&'static S, &'static ComputedNode, &'static UiGlobalTransform)>, Single<'w, 's, &'static Window>);

/// Lets the mouse drag sliders with this component. `act` gets the position in percent.
pub fn drag<S: Component>(app: &mut bevy::app::App, act: fn(&mut App, &S, u32, &Worker)) {
    app.add_observer(move |event: On<PointerPress>, sliders: Sliders<S>, app: ResMut<App>, worker: Res<Worker>| {
        slide(event.entity, event.button, event.pointer.position.x, sliders, app, &worker, act);
    })
    .add_observer(move |event: On<PointerDrag>, sliders: Sliders<S>, app: ResMut<App>, worker: Res<Worker>| {
        slide(event.entity, event.button, event.pointer.position.x, sliders, app, &worker, act);
    });
}

fn slide<S: Component>(
    entity: Entity,
    button: PointerButton,
    pointer: f32,
    (sliders, window): Sliders<S>,
    mut app: ResMut<App>,
    worker: &Worker,
    act: fn(&mut App, &S, u32, &Worker),
) {
    let Ok((slider, node, place)) = sliders.get(entity) else { return };
    if button == PointerButton::Primary {
        let part = along(node, place, pointer * window.scale_factor());
        act(&mut app, slider, (part * 100.0).round() as u32, worker);
    }
}

/// The position on a slider for a point on the screen, from 0 to 1.
fn along(node: &ComputedNode, place: &UiGlobalTransform, pointer: f32) -> f32 {
    let scale = node.size.x / SLIDE;
    let left = place.translation.x - node.size.x / 2.0 + HANDLE / 2.0 * scale;
    ((pointer - left) / ((SLIDE - HANDLE) * scale).max(1.0)).clamp(0.0, 1.0)
}
