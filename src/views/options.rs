//! The options of one game: a card for each group and a panel with the rows of the chosen one, over the game's art.
//!
//! Built like the settings: light words, the white plate, and dark copies that show only on the plate.
use super::{
    Draw, Screen, Slide,
    parts::Cut,
    settings::row::{GREY, HALF, HALF_ON_WHITE, HANDLE, SLIDE, along, centered, lines},
    unit,
};
use crate::{
    backdrop::{Boot, INSET},
    input::Click,
    motion::{Feel, Spring, Still, stretch},
    options::{Control, Options, Row, Section, Spot},
    parts::{Covered, Flow, Icon, Line, Paint, Pose, Press, at, filling, icon, label, panel, pill, plate},
    state::{Action, App},
    theme,
    worker::Worker,
};
use bevy::{
    picking::{
        events::{PointerDrag, PointerPress},
        pointer::PointerButton,
    },
    platform::collections::HashMap,
    prelude::*,
};

const CARD: f32 = 116.0;
const PITCH: f32 = CARD + 14.0;
const ROW: f32 = 104.0;
const RIM: f32 = 16.0;
const PAD: f32 = 34.0;
/// Below the top row, which has the logo and Play.
const LEAST: f32 = 150.0;
const CARD_FILL: Color = Color::srgba(0.063, 0.063, 0.078, 0.90);
const CARD_HERE: Color = Color::srgba(0.27, 0.27, 0.34, 0.72);
const EDGE: Color = Color::srgba(1.0, 1.0, 1.0, 0.01);
/// Widths of words at the right end, and of the choices between two arrows.
const WORDS: f32 = 330.0;
const CHOICE: f32 = 230.0;
/// New rows wait until the old ones are gone, so that words never lie on words.
const LATER: usize = 3;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, (update, animate).chain().run_if(ready).in_set(Draw).after(super::switch))
        .add_observer(|event: On<PointerPress>, sliders: Sliders, app: ResMut<App>, worker: Res<Worker>| {
            slide(event.entity, event.button, event.pointer.position.x, sliders, app, worker);
        })
        .add_observer(|event: On<PointerDrag>, sliders: Sliders, app: ResMut<App>, worker: Res<Worker>| {
            slide(event.entity, event.button, event.pointer.position.x, sliders, app, worker);
        });
}

/// The frame limit, which the mouse can hold.
#[derive(Component)]
struct Slider;

type Sliders<'w, 's> =
    (Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform), With<Slider>>, Single<'w, 's, &'static Window>);

fn slide(
    entity: Entity,
    button: PointerButton,
    pointer: f32,
    (sliders, window): Sliders,
    mut app: ResMut<App>,
    worker: Res<Worker>,
) {
    let Ok((node, place)) = sliders.get(entity) else { return };
    if button == PointerButton::Primary && app.options.is_some() && !app.menu {
        let part = along(node, place, pointer * window.scale_factor());
        app.gamepad = false;
        app.act(Action::Option(Spot::Slide((part * 100.0).round() as u32)), &worker);
    }
}

/// Also while the screen is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Options && slide.seen() > 0.0);
    boot.ready() && (leaving || Screen::of(&app) == Screen::Options)
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Layout {
    screen: Vec2,
    unit: f32,
    card: f32,
    /// Left edge and width of the panel.
    panel: Vec2,
}

impl Layout {
    fn new(screen: Vec2, unit: f32) -> Self {
        let (card, gap, panel) = if screen.x >= 2500.0 { (410.0, 24.0, 860.0) } else { (300.0, 20.0, 760.0) };
        Self { screen, unit, card, panel: Vec2::new(theme::EDGE + card + gap, panel) }
    }

    /// Top of something this high, in the middle if the top row lets it.
    fn top(&self, height: f32) -> f32 {
        ((self.screen.y - height) / 2.0).max(LEAST.min(self.screen.y - height - INSET - 20.0))
    }

    fn card(&self, index: usize, count: usize) -> Rect {
        let top = self.top(PITCH * count as f32 - PITCH + CARD) + index as f32 * PITCH;
        Rect::new(theme::EDGE, top, theme::EDGE + self.card, top + CARD)
    }

    fn panel(&self, rows: usize) -> Rect {
        let height = rows as f32 * ROW + RIM * 2.0;
        let top = self.top(height);
        Rect::new(self.panel.x, top, self.panel.x + self.panel.y, top + height)
    }

    /// A row, measured from the panel.
    fn row(&self, index: usize) -> Rect {
        let top = RIM + index as f32 * ROW;
        Rect::new(RIM, top, self.panel.y - RIM, top + ROW)
    }
}

/// What a row was built from. What only moves is left out.
#[derive(Clone, PartialEq)]
struct Look {
    words: String,
    control: Control,
    stopped: bool,
    changed: bool,
}

impl Look {
    fn of(app: &App, row: Row) -> Self {
        let control = match app.control(row) {
            Control::Switch(_) => Control::Switch(false),
            Control::Slider(..) => Control::Slider(0.0, String::new()),
            other => other,
        };
        Self { words: app.words(row), control, stopped: app.stopped(row).is_some(), changed: app.is_set(row) }
    }
}

struct Twin {
    row: Row,
    light: Entity,
    dark: Entity,
    top: Spring,
    look: Option<Look>,
}

struct Card {
    section: Section,
    light: Entity,
    dark: Entity,
    /// The tile, its icon and the edge, whose colours change with the chosen section.
    parts: [Entity; 3],
    here: Spring,
}

struct Parts {
    panel: Entity,
    dark_panel: Entity,
    plate: Entity,
    cards: Vec<Card>,
}

#[derive(Default)]
struct Memory {
    layout: Option<Layout>,
    /// The options were open in the last frame.
    open: bool,
    parts: Option<Parts>,
    section: Option<Section>,
    sections: Vec<Section>,
    rows: Vec<Twin>,
    /// Top and height of the panel.
    panel: [Spring; 2],
    plate: [Spring; 4],
}

fn update(
    time: Res<Time>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    still: Res<Still>,
    mut app: ResMut<App>,
    screens: Query<(Entity, &Screen)>,
    mut nodes: Query<&mut Node>,
    mut poses: Query<&mut Pose>,
    mut paints: Query<&mut Paint>,
    mut edges: Query<&mut Line>,
    mut presses: Query<&mut Press>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let tapped = app.bypass_change_detection().options.as_mut().is_some_and(|options| std::mem::take(&mut options.tap));
    // On its way out everything stays as it was.
    let Some(options) = &app.options else {
        memory.open = false;
        return;
    };
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Options) else { return };
    let layout = Layout::new(window.size() / scale.0, unit(&window, &scale));
    let (sections, rows) = (options.sections(), options.rows());
    let place = layout.panel(rows.len());
    let fresh = !memory.open || memory.layout != Some(layout) || memory.sections != sections;
    if fresh {
        commands.entity(screen).despawn_related::<Children>();
        // Other cards can come once more is known, but nothing starts again for that.
        let keep = memory.open.then_some(memory.plate);
        *memory = Memory { layout: Some(layout), open: true, ..default() };
        memory.parts = Some(spawn(&mut commands, screen, &layout, &sections, options.section()));
        memory.panel = [Spring::rest(place.min.y), Spring::rest(place.height())];
        memory.plate = keep.unwrap_or_default();
        memory.sections.clone_from(&sections);
    }
    let Some(parts) = &mut memory.parts else { return };

    let index = |section: Section| sections.iter().position(|other| *other == section).unwrap_or(0);
    let old = memory.section.replace(options.section());
    let turned = old.is_some_and(|old| old != options.section());
    let way = match old {
        Some(old) if turned => Vec2::new(0.0, if index(options.section()) > index(old) { 46.0 } else { -46.0 }),
        _ => Vec2::ZERO,
    };
    memory.rows.retain(|line| {
        let stays = !turned && rows.contains(&line.row);
        if !stays {
            for part in [line.light, line.dark] {
                match flows.get_mut(part) {
                    Ok(mut flow) => flow.leave(0, -way * 0.4),
                    Err(_) => commands.entity(part).despawn(),
                }
            }
        }
        stays
    });
    // Most rows wait for their turn to come in, so there is time to build them one by one.
    let mut most = if fresh { usize::MAX } else { 1 };
    let first = memory.rows.is_empty();
    for (order, &row) in rows.iter().enumerate() {
        let at_line = memory.rows.iter().position(|line| line.row == row).unwrap_or_else(|| {
            let place = layout.row(order);
            let start = Pose::at(place.min.x, place.min.y);
            let flow = || Flow::arrive(if turned { LATER } else { 0 } + if first { order } else { 2 }, way);
            let node = || at(0.0, 0.0, place.width(), ROW);
            let click = (Click(Action::Option(Spot::Row(row))), Press::default());
            let light = commands.spawn((node(), start, flow(), click, ChildOf(parts.panel))).id();
            let dark = commands.spawn((node(), start, flow(), Pickable::IGNORE, ChildOf(parts.dark_panel))).id();
            memory.rows.push(Twin { row, light, dark, top: Spring::rest(place.min.y), look: None });
            memory.rows.len() - 1
        });
        let line = &mut memory.rows[at_line];
        if line.look.is_none() {
            if most == 0 {
                continue;
            }
            most -= 1;
        }
        let look = Look::of(&app, row);
        if line.look.as_ref() != Some(&look) {
            for (part, dark) in [(line.light, false), (line.dark, true)] {
                commands
                    .entity(part)
                    .despawn_related::<Children>()
                    .with_children(|parent| fill(parent, &layout, row, &look, dark));
            }
            line.look = Some(look);
        }
    }

    for (spring, goal) in memory.panel.iter_mut().zip([place.min.y, place.height()]) {
        spring.follow(goal, still.feel(Feel::NORMAL), dt);
    }
    let [top, height] = memory.panel.map(|spring| px(spring.at));
    for entity in [parts.panel, parts.dark_panel] {
        if let Ok(mut node) = nodes.get_mut(entity)
            && (node.top != top || node.height != height)
        {
            (node.top, node.height) = (top, height);
        }
    }

    // The plate leans the way a held direction goes.
    let focused = rows.iter().position(|row| *row == options.row()).unwrap_or(0);
    let spot = |at: usize| match options.inside {
        true => {
            let corner = Vec2::new(place.min.x, memory.panel[0].at);
            let row = layout.row(at);
            Rect { min: row.min + corner, max: row.max + corner }
        }
        false => layout.card(at, sections.len()),
    };
    let (now, count) = if options.inside { (focused, rows.len()) } else { (index(options.section()), sections.len()) };
    let mut goal = spot(now);
    let next = now.saturating_add_signed(if app.lean.y > 0.0 { 1 } else { -1 });
    if app.lean.y != 0.0 && !app.menu && next < count {
        let next = spot(next);
        goal = Rect { min: goal.min.lerp(next.min, app.lean.y.abs()), max: goal.max.lerp(next.max, app.lean.y.abs()) };
    }
    let goals = [goal.min.x, goal.min.y, goal.width(), goal.height()];
    if memory.plate[2].at == 0.0 {
        memory.plate = goals.map(Spring::rest);
    }
    for (spring, goal) in memory.plate.iter_mut().zip(goals) {
        spring.follow(goal, still.feel(Feel::QUICK), dt);
    }

    // What is pressed gives way in all its copies, together with the plate.
    let mut give = 1.0;
    let twins =
        parts.cards.iter().map(|card| (card.light, card.dark, !options.inside && card.section == options.section()));
    for (light, dark, here) in
        twins.chain(memory.rows.iter().map(|line| (line.light, line.dark, options.inside && line.row == options.row())))
    {
        if tapped
            && here
            && let Ok(mut press) = presses.get_mut(light)
        {
            press.tap();
        }
        let press = poses.get(light).map_or(1.0, |pose| pose.press);
        if here {
            give = press;
        }
        if let Ok(mut pose) = poses.get_mut(dark)
            && pose.press != press
        {
            pose.press = press;
        }
    }
    let [x, y, width, height] = memory.plate.map(|spring| spring.at);
    if let Ok(mut node) = nodes.get_mut(parts.plate)
        && (node.width != px(width) || node.height != px(height))
    {
        (node.width, node.height) = (px(width), px(height));
    }
    if let Ok(mut pose) = poses.get_mut(parts.plate) {
        let rest = memory.plate.iter().all(|spring| spring.speed() == 0.0);
        let at = Vec2::new(x, y);
        let at = if rest { (at * layout.unit).round() / layout.unit } else { at };
        pose.set_if_neq(Pose { at, scale: stretch(memory.plate[1].speed()) * give, ..default() });
    }

    for line in &mut memory.rows {
        let Some(order) = rows.iter().position(|row| *row == line.row) else { continue };
        line.top.follow(layout.row(order).min.y, still.feel(Feel::NORMAL), dt);
        for part in [line.light, line.dark] {
            if let Ok(mut pose) = poses.get_mut(part)
                && pose.at.y != line.top.at
            {
                pose.at.y = line.top.at;
            }
        }
    }
    for card in &mut parts.cards {
        card.here.follow((card.section == options.section()) as u8 as f32, Feel::QUICK, dt);
        let here = card.here.at.clamp(0.0, 1.0);
        let [tile, sign, edge] = card.parts;
        let colors = [
            (card.light, CARD_FILL.mix(&CARD_HERE, here)),
            (tile, theme::WHITE.with_alpha(0.02 + 0.98 * here)),
            (sign, theme::WHITE.mix(&theme::DARK, here)),
        ];
        for (part, color) in colors {
            if let Ok(mut paint) = paints.get_mut(part) {
                paint.set_if_neq(Paint(color));
            }
        }
        if let Ok(mut line) = edges.get_mut(edge) {
            line.set_if_neq(Line(EDGE.mix(&theme::WHITE, here)));
        }
    }
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout, sections: &[Section], now: Section) -> Parts {
    let round = |radius: f32, node: Node| Node { border_radius: BorderRadius::all(px(radius)), ..node };
    let place = |index: usize| {
        let place = layout.card(index, sections.len());
        at(place.min.x, place.min.y, place.width(), CARD)
    };
    let lights: Vec<_> = (0..sections.len())
        .map(|index| {
            let click = Click(Action::Option(Spot::Section(sections[index])));
            let node = round(26.0, place(index));
            let flow = Flow::arrive(index, Vec2::new(-60.0, 0.0));
            let card =
                (node, BackgroundColor(Color::NONE), Paint(CARD_FILL), Press::default(), click, flow, ChildOf(screen));
            let light = commands.spawn(card).id();
            let [tile, sign] = card_words(commands, light, layout, sections[index], false);
            let edge = Node { border: px(2).all(), ..round(26.0, filling()) };
            let edge = commands
                .spawn((edge, BorderColor::all(Color::NONE), Line(EDGE), Pickable::IGNORE, ChildOf(light)))
                .id();
            (light, [tile, sign, edge])
        })
        .collect();
    let node = || Node { overflow: Overflow::clip(), ..at(layout.panel.x, 0.0, layout.panel.y, 0.0) };
    let light_panel = commands.spawn((panel(round(40.0, node())), ChildOf(screen))).id();
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, 0.0), 32.0), ChildOf(screen))).id();
    let dark = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(screen))).id();
    let cards = lights.into_iter().zip(sections).enumerate();
    let cards = cards.map(|(index, ((light, parts), &section))| {
        let copy = commands.spawn((place(index), Pose::default(), Pickable::IGNORE, ChildOf(dark))).id();
        card_words(commands, copy, layout, section, true);
        Card { section, light, dark: copy, parts, here: Spring::rest((section == now) as u8 as f32) }
    });
    let cards = cards.collect();
    let dark_panel = commands.spawn((node(), Pickable::IGNORE, ChildOf(dark))).id();
    Parts { panel: light_panel, dark_panel, plate, cards }
}

/// Returns the tile and the icon on it.
fn card_words(commands: &mut Commands, parent: Entity, layout: &Layout, section: Section, dark: bool) -> [Entity; 2] {
    let picture = match section {
        Section::Start => Icon::Play,
        Section::Picture => Icon::Program,
        Section::Compatibility => Icon::Pulse,
        Section::Emulator => Icon::Controller,
        Section::Saves => Icon::Disc,
    };
    let ink = if dark { theme::DARK } else { theme::WHITE };
    let tile = Node { border_radius: BorderRadius::all(px(16)), ..centered(at(12.0, 12.0, 76.0, 92.0)) };
    let paint = Paint(ink.with_alpha(if dark { 0.2 } else { 0.02 }));
    let tile = commands.spawn((tile, BackgroundColor(Color::NONE), paint, Pickable::IGNORE, ChildOf(parent))).id();
    let sign = commands.spawn((icon(picture, 36.0, ink), ChildOf(tile))).id();
    let column =
        Node { justify_content: JustifyContent::FlexStart, ..centered(at(108.0, 0.0, layout.card - 125.0, CARD)) };
    let weight = if dark { 700 } else { 600 };
    commands.spawn((column, Pickable::IGNORE, ChildOf(parent))).with_child(label(section.name(), 25.0, weight, ink));
    [tile, sign]
}

#[derive(Component, Clone, Copy)]
struct Moving {
    row: Row,
    dark: bool,
    what: What,
}

#[derive(Clone, Copy)]
enum What {
    Track,
    Knob,
    Fill,
    Handle,
    Value,
}

fn fill(parent: &mut ChildSpawnerCommands, layout: &Layout, row: Row, look: &Look, dark: bool) {
    let ink = if dark { theme::DARK } else { theme::WHITE };
    // What can't be used is see-through.
    let seen = |color: Color| if look.stopped { color.with_alpha(if dark { 0.8 } else { 0.5 }) } else { color };
    let node = Node {
        padding: px(PAD).horizontal(),
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        column_gap: px(24),
        ..at(0.0, 0.0, layout.panel.y - RIM * 2.0, ROW)
    };
    parent.spawn((node, Pickable::IGNORE)).with_children(|line| {
        let column = Node { flex_direction: FlexDirection::Column, row_gap: px(3), flex_shrink: 1.0, ..default() };
        line.spawn((column, Pickable::IGNORE)).with_children(|column| {
            let title = Node { align_items: AlignItems::Center, column_gap: px(12), ..default() };
            column.spawn((title, Pickable::IGNORE)).with_children(|title| {
                title.spawn(label(row.name(), 27.0, if dark { 700 } else { 600 }, seen(ink)));
                if look.changed {
                    title.spawn((pill(sized(9.0, 9.0), ink), Pickable::IGNORE));
                }
            });
            if !look.words.is_empty() {
                column.spawn(lines(&look.words, 20.0, if dark { GREY } else { theme::MUTED }));
            }
        });
        let end = Node { align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
        line.spawn((end, Pickable::IGNORE)).with_children(|end| controls(end, row, look, dark));
    });
}

fn controls(end: &mut ChildSpawnerCommands, row: Row, look: &Look, dark: bool) {
    let moving = |what| Moving { row, dark, what };
    let (ink, paper) = if dark { (theme::DARK, theme::WHITE) } else { (theme::WHITE, theme::DARK) };
    let faint = if dark { HALF_ON_WHITE } else { HALF };
    let quiet = if dark { GREY } else { theme::MUTED };
    // The dark copy lies on top and must let the mouse through.
    let pick = || if dark { Pickable::IGNORE } else { Pickable::default() };
    let click = |part| Click(Action::Option(Spot::Part(row, part)));
    match &look.control {
        // A switch that can do nothing would only look broken.
        Control::Nothing | Control::Switch(_) | Control::Slider(..) if look.stopped => {}
        Control::Nothing => {}
        Control::Switch(_) => {
            end.spawn((pill(sized(84.0, 48.0), faint), moving(What::Track), Pickable::IGNORE)).with_child((
                pill(at(6.0, 6.0, HANDLE, HANDLE), quiet),
                moving(What::Knob),
                Pickable::IGNORE,
            ));
        }
        Control::Slider(..) => {
            end.spawn((sized(SLIDE, 72.0), Slider, pick())).with_children(|slide| {
                slide.spawn((pill(at(0.0, 30.0, SLIDE, 12.0), faint), Pickable::IGNORE));
                slide.spawn((pill(at(0.0, 30.0, 12.0, 12.0), ink), moving(What::Fill), Pickable::IGNORE));
                slide.spawn((pill(at(0.0, 18.0, HANDLE, HANDLE), ink), moving(What::Handle), Pickable::IGNORE));
            });
            let value = Node { width: px(66), justify_content: JustifyContent::FlexEnd, ..default() };
            let words = label("", 27.0, if dark { 700 } else { 600 }, ink);
            end.spawn((value, Pickable::IGNORE)).with_child((words, moving(What::Value)));
        }
        Control::Choice(name) => {
            let arrow = |glyph, part| {
                (centered(sized(48.0, 72.0)), click(part), pick(), children![label(glyph, 34.0, 600, quiet)])
            };
            end.spawn(arrow("‹", 0));
            let middle = Node { overflow: Overflow::clip(), ..centered(sized(CHOICE, 72.0)) };
            end.spawn((middle, Pickable::IGNORE))
                .with_child((label(name.as_str(), 23.0, 600, ink), Cut::new(name.as_str())));
            end.spawn(arrow("›", 1));
        }
        Control::Words(words) => {
            let node = Node { max_width: px(WORDS), overflow: Overflow::clip(), ..default() };
            end.spawn((node, Pickable::IGNORE))
                .with_child((label(words.as_str(), 23.0, 600, quiet), Cut::new(words.as_str())));
        }
        Control::Button(words) => {
            let (fill, ink) = if dark { (ink, paper) } else { (HALF, ink) };
            end.spawn((pill(button(0), fill), Pickable::IGNORE)).with_child(label(*words, 22.0, 700, ink));
        }
        Control::Asked(chosen) => {
            for (index, words) in ["Leave it", "Bring back"].into_iter().enumerate() {
                let (fill, ink) = if index == *chosen { (ink, paper) } else { (faint, ink) };
                end.spawn((pill(button(index), fill), click(index), pick())).with_child(label(words, 22.0, 700, ink));
            }
        }
    }
}

fn button(index: usize) -> Node {
    let margin = px(if index == 0 { 0 } else { 10 }).left();
    Node { height: px(60), padding: px(28).horizontal(), margin, ..centered(default()) }
}

fn sized(width: f32, height: f32) -> Node {
    Node { width: px(width), height: px(height), flex_shrink: 0.0, ..default() }
}

/// Moves switches and the slider to their values, in both copies of a row alike.
fn animate(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    mut values: Local<HashMap<Row, Spring>>,
    mut moving: Query<(&Moving, Option<&mut Paint>, Option<&mut Pose>, Option<&mut Text>, &mut Node)>,
) {
    let dt = time.delta_secs().min(0.05);
    let Some(rows) = app.options.as_ref().map(Options::rows) else { return values.clear() };
    values.retain(|row, _| rows.contains(row));
    let mut said = None;
    for row in rows {
        let target = match app.control(row) {
            Control::Switch(on) => on as u8 as f32,
            Control::Slider(part, words) => {
                said = Some(crate::words::say(&words));
                part
            }
            _ => continue,
        };
        values.entry(row).or_insert(Spring::rest(target)).follow(target, still.feel(Feel::QUICK), dt);
    }
    for (part, paint, pose, text, mut node) in &mut moving {
        let Some(along) = values.get(&part.row).map(|spring| spring.at) else { continue };
        let (ink, paper) = if part.dark { (theme::DARK, theme::WHITE) } else { (theme::WHITE, theme::DARK) };
        let (mut color, mut x) = (None, None);
        match part.what {
            What::Track => color = Some(if part.dark { HALF_ON_WHITE } else { HALF }.mix(&ink, along.clamp(0.0, 1.0))),
            What::Knob => {
                color = Some(if part.dark { GREY } else { theme::MUTED }.mix(&paper, along.clamp(0.0, 1.0)));
                x = Some(along * HANDLE);
            }
            What::Handle => x = Some(along * (SLIDE - HANDLE)),
            What::Fill => {
                let width = px(along * (SLIDE - HANDLE) + HANDLE / 2.0);
                if node.width != width {
                    node.width = width;
                }
            }
            What::Value => {
                if let (Some(mut text), Some(said)) = (text, &said)
                    && text.0 != *said
                {
                    text.0.clone_from(said);
                }
            }
        }
        if let (Some(color), Some(mut paint)) = (color, paint) {
            paint.set_if_neq(Paint(color));
        }
        if let (Some(x), Some(mut pose)) = (x, pose) {
            let wanted = Pose { at: Vec2::new(x, 0.0), ..*pose };
            pose.set_if_neq(wanted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        options::tests::{open, own},
        views::parts::tests::{run, stage},
    };
    use onlauncher_core::{LaunchTarget, Source};

    fn screen(state: App) -> bevy::app::App {
        let mut app = stage(state, Screen::Options);
        app.init_resource::<Still>().add_systems(Update, (update, animate).chain());
        run(&mut app, 1.5);
        app
    }

    fn words(app: &mut bevy::app::App) -> Vec<String> {
        app.world_mut().query::<&Text>().iter(app.world()).map(|text| text.0.clone()).collect()
    }

    #[test]
    fn everything_fits_on_every_screen() {
        for size in [(2580.0, 1080.0), (1920.0, 1080.0), (1728.0, 1080.0), (1500.0, 1080.0)] {
            let layout = Layout::new(Vec2::from(size), 1.0);
            for count in 1..=5 {
                let (card, panel) = (layout.card(count - 1, count), layout.panel(count));
                assert!(card.max.x < panel.min.x && panel.max.x < size.0 - INSET - 46.0);
                assert!(layout.card(0, count).min.y >= 140.0 && panel.min.y >= 140.0);
                assert!(card.max.y.max(panel.max.y) <= size.1 - INSET);
                assert_eq!(layout.row(count - 1).max.y + RIM, panel.height());
            }
        }
    }

    #[test]
    fn another_section_brings_its_rows_and_then_everything_rests() {
        let mut app = screen(own());
        let shown = words(&mut app);
        assert!(
            ["Start", "Saves", "Start options", "Second program"]
                .iter()
                .all(|word| shown.iter().any(|shown| shown == word))
        );
        app.world_mut().resource_mut::<App>().act(Action::Down, &Worker::default());
        run(&mut app, 1.5);
        let shown = words(&mut app);
        assert!(shown.iter().any(|word| word == "Frame limit"));
        app.world_mut().clear_trackers();
        let mut moving = app.world_mut().query_filtered::<Entity, Or<(Changed<Pose>, Changed<Paint>, Changed<Node>)>>();
        run(&mut app, 1.0 / 60.0);
        assert_eq!(moving.iter(app.world()).count(), 0);
    }

    #[test]
    fn a_protected_game_says_why() {
        let steam = LaunchTarget::Uri("steam://rungameid/7".into());
        let reason = "onlauncher leaves this game as it is, because it uses BattlEye.";
        let mut state = open(steam, Source::Steam, Some(reason));
        state.act(Action::Down, &Worker::default());
        let mut app = screen(state);
        assert!(words(&mut app).iter().any(|word| word.contains("because it uses BattlEye")));
    }
}
