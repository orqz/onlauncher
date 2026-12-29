//! The options of one game: a card for each group and a panel with the rows of the chosen one, on top of the game's
//! art.
//!
//! Built like the settings: light text, the white plate, and dark copies that are only visible on the plate.
use super::{Draw, Screen, settings::row::lines, unit};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still, passed},
    options::{Control, Options, Row, Section, Spot},
    parts::{Cut, Flow, Icon, Line, Paint, Pose, Press, at, centered, label, pill, sized},
    state::{Action, App},
    theme,
    views::{
        cards::{self, CARD},
        control::{Inks, Part, arrow, button, buttons, drag, inks, slider, switch, weight},
        drawn,
        kit::{Kit, moved},
        list::PITCH,
    },
};
use bevy::{platform::collections::HashMap, prelude::*};

const ROW: f32 = 104.0;
const RIM: f32 = 16.0;
const PAD: f32 = 34.0;
/// Below the top row, which has the logo and Play.
const LEAST: f32 = 150.0;
/// Widths of the text at the right end, and of the choices between two arrows.
const WORDS: f32 = 330.0;
const CHOICE: f32 = 230.0;
/// New rows wait until the old ones are gone, so that texts never overlap.
const LATER: usize = 3;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, (update, animate).chain().run_if(drawn(Screen::Options)).in_set(Draw).after(super::switch));
    drag(app, |app, _: &Slider, part, worker| {
        if app.options.is_some() && !app.menu {
            app.gamepad = false;
            app.act(Action::Option(Spot::Slide(part)), worker);
        }
    });
}

/// The frame limit, which can be dragged with the mouse.
#[derive(Component)]
struct Slider;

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

    /// Top of something this high: centred, but below the top row.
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

    /// A row, relative to the panel.
    fn row(&self, index: usize) -> Rect {
        let top = RIM + index as f32 * ROW;
        Rect::new(RIM, top, self.panel.y - RIM, top + ROW)
    }
}

/// What a row was built from, without the values that only move.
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

#[derive(Default)]
struct Memory {
    layout: Option<Layout>,
    /// Whether the options were open in the last frame.
    open: bool,
    parts: Option<cards::Parts>,
    section: Option<Section>,
    sections: Vec<Section>,
    rows: Vec<Twin>,
    /// Top and height of the panel.
    panel: [Spring; 2],
    plate: [Spring; 4],
}

fn update(
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut app: ResMut<App>,
    screens: Query<(Entity, &Screen)>,
    mut nodes: Query<&mut Node>,
    mut edges: Query<&mut Line>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let tapped = app.bypass_change_detection().options.as_mut().is_some_and(|options| std::mem::take(&mut options.tap));
    // While it leaves, everything stays as it was.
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
        kit.commands.entity(screen).despawn_related::<Children>();
        // More cards can appear once more is known, without starting the animation again.
        let keep = memory.open.then_some(memory.plate);
        *memory = Memory { layout: Some(layout), open: true, ..default() };
        let looks: Vec<_> = sections
            .iter()
            .enumerate()
            .map(|(index, section)| (layout.card(index, sections.len()), look(*section)))
            .collect();
        let mut parts = cards::spawn(&mut kit.commands, screen, &looks, layout.panel);
        parts.begin(sections.iter().position(|section| *section == options.section()).unwrap_or(0));
        for (index, card) in parts.cards.iter().enumerate() {
            kit.commands.entity(card.light).insert(Flow::arrive(index, Vec2::new(-60.0, 0.0)));
        }
        memory.parts = Some(parts);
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
                kit.send_away(part, -way * 0.4);
            }
        }
        stays
    });
    // Most rows wait for their turn to appear, so they can be built one by one.
    let mut most = if fresh { usize::MAX } else { 1 };
    let first = memory.rows.is_empty();
    for (order, &row) in rows.iter().enumerate() {
        let at_line = memory.rows.iter().position(|line| line.row == row).unwrap_or_else(|| {
            let place = layout.row(order);
            let start = Pose::at(place.min.x, place.min.y);
            let flow = || Flow::arrive(if turned { LATER } else { 0 } + if first { order } else { 2 }, way);
            let node = || at(0.0, 0.0, place.width(), ROW);
            let click = (Click(Action::Option(Spot::Row(row))), Press::default());
            let light = kit.commands.spawn((node(), start, flow(), click, ChildOf(parts.panel))).id();
            let dark = kit.commands.spawn((node(), start, flow(), Pickable::IGNORE, ChildOf(parts.dark_panel))).id();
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
                kit.commands
                    .entity(part)
                    .despawn_related::<Children>()
                    .with_children(|parent| fill(parent, &layout, row, &look, dark));
            }
            line.look = Some(look);
        }
    }

    parts.stretch(&kit, &mut nodes, &mut memory.panel, place);

    // The plate leans in a held direction.
    let focused = rows.iter().position(|row| *row == options.row()).unwrap_or(0);
    let spot = |at: usize| match options.inside {
        true => {
            let corner = Vec2::new(place.min.x, memory.panel[0].at);
            moved(layout.row(at), corner)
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
    // A pressed part shrinks in all its copies, together with the plate.
    let mut give = 1.0;
    let cards = parts.cards.iter().zip(&sections);
    let cards = cards.map(|(card, section)| (card.light, card.dark, !options.inside && *section == options.section()));
    let lines = memory.rows.iter().map(|line| (line.light, line.dark, options.inside && line.row == options.row()));
    for (light, dark, here) in cards.chain(lines) {
        let press = cards::press(&mut kit, [light, dark], tapped && here);
        if here {
            give = press;
        }
    }
    parts.follow(&mut kit, &mut nodes, &mut memory.plate, goal, layout.unit, give);
    parts.choose(&mut kit, &mut edges, index(options.section()));

    for line in &mut memory.rows {
        let Some(order) = rows.iter().position(|row| *row == line.row) else { continue };
        line.top.follow(layout.row(order).min.y, kit.still.feel(Feel::NORMAL), dt);
        for part in [line.light, line.dark] {
            if let Ok(mut pose) = kit.poses.get_mut(part)
                && pose.at.y != line.top.at
            {
                pose.at.y = line.top.at;
            }
        }
    }
}

fn look(section: Section) -> cards::Look {
    let picture = match section {
        Section::Start => Icon::Play,
        Section::Picture => Icon::Program,
        Section::Compatibility => Icon::Pulse,
        Section::Emulator => Icon::Controller,
        Section::Saves => Icon::Disc,
    };
    (section.name(), picture, Action::Option(Spot::Section(section)))
}

#[derive(Component, Clone, Copy)]
struct Moving {
    row: Row,
    dark: bool,
    part: Part,
}

fn fill(parent: &mut ChildSpawnerCommands, layout: &Layout, row: Row, look: &Look, dark: bool) {
    let Inks { ink, quiet, .. } = inks(dark);
    // Disabled rows are transparent.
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
                title.spawn(label(row.name(), 27.0, weight(dark), seen(ink)));
                if look.changed {
                    title.spawn((pill(sized(9.0, 9.0), ink), Pickable::IGNORE));
                }
            });
            if !look.words.is_empty() {
                column.spawn(lines(&look.words, 20.0, quiet));
            }
        });
        let end = Node { align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
        line.spawn((end, Pickable::IGNORE)).with_children(|end| controls(end, row, look, dark));
    });
}

fn controls(end: &mut ChildSpawnerCommands, row: Row, look: &Look, dark: bool) {
    let moving = |part| Moving { row, dark, part };
    let Inks { ink, quiet, .. } = inks(dark);
    let click = |part| Click(Action::Option(Spot::Part(row, part)));
    match &look.control {
        // A switch without a function would look broken.
        Control::Nothing | Control::Switch(_) | Control::Slider(..) if look.stopped => {}
        Control::Nothing => {}
        Control::Switch(_) => switch(end, dark, moving),
        Control::Slider(..) => slider(end, dark, Slider, moving),
        Control::Choice(name) => {
            end.spawn(arrow("‹", dark, click(0)));
            let middle = Node { overflow: Overflow::clip(), ..centered(sized(CHOICE, 72.0)) };
            end.spawn((middle, Pickable::IGNORE))
                .with_child((label(name.as_str(), 23.0, 600, ink), Cut::new(name.as_str())));
            end.spawn(arrow("›", dark, click(1)));
        }
        Control::Words(words) => {
            let node = Node { max_width: px(WORDS), overflow: Overflow::clip(), ..default() };
            end.spawn((node, Pickable::IGNORE))
                .with_child((label(words.as_str(), 23.0, 600, quiet), Cut::new(words.as_str())));
        }
        Control::Button(words) => button(end, words, dark),
        Control::Asked(chosen) => buttons(end, ["Leave it", "Bring back"], *chosen, dark, click),
    }
}

/// Moves switches and the slider to their values, in both copies of a row.
fn animate(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    mut values: Local<HashMap<Row, Spring>>,
    mut moving: Query<(&Moving, Option<&mut Paint>, Option<&mut Pose>, Option<&mut Text>, &mut Node)>,
) {
    let dt = passed(&time);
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
    for (moving, paint, pose, text, mut node) in &mut moving {
        let Some(along) = values.get(&moving.row).map(|spring| spring.at.clamp(0.0, 1.0)) else { continue };
        if let (Some(mut text), Some(said)) = (text, &said) {
            text.set_if_neq(Text(said.clone()));
        }
        moving.part.draw(along, moving.dark, paint, pose, &mut node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        options::tests::own,
        views::testing::{run, stage},
        worker::Worker,
    };

    fn screen(state: App) -> bevy::app::App {
        let mut app = stage(state, Screen::Options);
        app.add_systems(Update, (update, animate).chain());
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
    #[cfg_attr(not(target_os = "linux"), ignore = "about Linux")]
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
}
