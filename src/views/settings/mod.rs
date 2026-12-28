//! The settings: cards, a panel with the rows of the chosen one, and a preview of the overlay.
//!
//! From back to front: the cards and the panel with light text, the white plate, and dark copies of the text that are
//! only visible on the plate. The same plate moves between the cards, the rows and the keys being typed.
mod field;
mod friends_see;
mod place;
mod preview;
pub(super) mod row;

use super::{Draw, Screen, Slide, unit};
use crate::{
    backdrop::{Boot, INSET},
    friends::Friends,
    input::Click,
    motion::{Feel, Spring, Still, passed},
    parts::{Fade, Flow, Icon, Line, Paint, Pose, Press, at, filling},
    settings::{Control, Item, Section, Service, Spot, Stop},
    state::{Action, App},
    theme,
    views::{
        cards,
        control::drag,
        drawn,
        kit::{Kit, moved},
    },
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use place::Layout;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(PostStartup, setup).add_systems(
        Update,
        (
            shade,
            (measure, update, turn, row::animate, field::update, preview::update, friends_see::update)
                .chain()
                .run_if(drawn(Screen::Settings)),
        )
            .in_set(Draw)
            .after(super::switch),
    );
    drag(app, |app, slider: &row::Slide, part, worker| {
        app.gamepad = false;
        app.menu = false;
        app.act(Action::Set(Spot::Slide(slider.0, part)), worker);
    });
}

/// Darkens the art behind the cards and at the bottom of this screen.
#[derive(Component)]
struct Shade;

fn setup(mut images: ResMut<Assets<Image>>, mut commands: Commands) {
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(INSET),
        right: px(INSET),
        top: px(INSET),
        bottom: px(INSET),
        border_radius: BorderRadius::all(px(44)),
        ..default()
    };
    let picture =
        ImageNode { image: images.add(shadow()), image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() };
    commands.spawn((Shade, node, picture, Paint(theme::WHITE), Fade(0.0), Pickable::IGNORE, GlobalZIndex(-9)));
}

/// The same shade as on the home screen. The interface mixes colours in linear light, which needs a stronger one for
/// the same look.
fn shadow() -> Image {
    let size = UVec2::new(1024, 256);
    let ramp = |from: f32, to: f32, x: f32| ((x - from) / (to - from)).clamp(0.0, 1.0);
    let dots = (0..size.x * size.y).flat_map(|i| {
        let (x, y) = ((i % size.x) as f32 / size.x as f32, (i / size.x) as f32 / size.y as f32);
        let left = (0.722 - 0.373 * ramp(0.0, 0.24, x)) * (1.0 - ramp(0.24, 0.46, x));
        let below = 0.659 * ramp(0.64, 1.0, y);
        let through = (1.0 - left) * (1.0 - below);
        // A little noise, or the steps between shades would be visible.
        let noise = (i.wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0 - 0.5;
        let alpha = (1.0 - through.powf(2.2)) * 255.0 + noise;
        [9, 9, 13, alpha.round().clamp(0.0, 255.0) as u8]
    });
    let extent = Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 };
    let format = TextureFormat::Rgba8UnormSrgb;
    Image::new(extent, TextureDimension::D2, dots.collect(), format, RenderAssetUsages::RENDER_WORLD)
}

fn shade(boot: Res<Boot>, screens: Query<(&Screen, &Slide)>, mut shades: Query<&mut Fade, With<Shade>>) {
    let seen = screens
        .iter()
        .filter(|(screen, _)| matches!(screen, Screen::Settings | Screen::Options))
        .map(|(_, slide)| slide.seen())
        .fold(0.0, f32::max);
    for mut fade in &mut shades {
        fade.set_if_neq(Fade(if boot.ready() { seen } else { 0.0 }));
    }
}

#[derive(Resource)]
struct Measured(Layout);

fn measure(
    window: Single<&Window>,
    scale: Res<UiScale>,
    friends: Res<Friends>,
    text: Res<theme::TextSize>,
    measured: Option<ResMut<Measured>>,
    mut commands: Commands,
) {
    let now = Layout { text: *text, ..Layout::new(window.size() / scale.0, unit(&window, &scale), friends.connected) };
    match measured {
        Some(mut measured) if measured.0 != now => measured.0 = now,
        Some(_) => {}
        None => commands.insert_resource(Measured(now)),
    }
}

/// The content of the panel.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Rows(Section),
    Field(Service, usize),
}

impl Page {
    /// Later ones come from below, and deeper ones from the right.
    fn way(self, next: Page) -> Vec2 {
        match (self, next) {
            (Page::Rows(old), Page::Rows(new)) => Vec2::new(0.0, if new.index() > old.index() { 46.0 } else { -46.0 }),
            (Page::Field(_, old), Page::Field(_, new)) if new < old => Vec2::new(-70.0, 0.0),
            (Page::Field(..), Page::Rows(_)) => Vec2::new(-70.0, 0.0),
            _ => Vec2::new(70.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Spots {
    Card(Section),
    Row(Item),
    Stop(Stop),
}

/// An element that can have the focus, in light and in dark.
struct Twin {
    at: Spots,
    light: Entity,
    dark: Entity,
    /// The position of a row, as others can appear above it.
    top: Option<Spring>,
    /// What it was built from.
    looks: Option<((String, bool), Control)>,
}

/// How much later a new page appears after the old one starts to leave, counted in parts.
pub const LATER: usize = 3;

/// A page that is leaving.
#[derive(Component)]
struct Turned {
    to: Vec2,
    gone: Spring,
}

fn turn(
    time: Res<Time>,
    still: Res<Still>,
    mut sheets: Query<(Entity, &mut Turned, &mut Pose, &mut Fade)>,
    mut commands: Commands,
) {
    let dt = passed(&time);
    for (sheet, mut turned, mut pose, mut fade) in &mut sheets {
        turned.gone.follow(1.0, Feel::from(42.0), dt);
        let gone = turned.gone.at;
        if gone > 0.99 {
            commands.entity(sheet).despawn();
            continue;
        }
        pose.at = if still.0 { Vec2::ZERO } else { turned.to * gone };
        fade.0 = 1.0 - gone;
    }
}

#[derive(Default)]
struct Memory {
    layout: Option<Layout>,
    parts: Option<cards::Parts>,
    page: Option<Page>,
    /// The direction that the page came from.
    way: Vec2,
    twins: Vec<Twin>,
    /// The parents of the page, for light and dark text.
    sheets: Option<[Entity; 2]>,
    /// Top and height of the panel.
    panel: [Spring; 2],
    plate: [Spring; 4],
}

fn update(
    mut app: ResMut<App>,
    layout: Res<Measured>,
    screens: Query<(Entity, &Screen)>,
    mut nodes: Query<&mut Node>,
    mut lines: Query<&mut Line>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let layout = layout.0;
    let memory = &mut *memory;
    let tapped = std::mem::take(&mut app.bypass_change_detection().settings.tap);
    let settings = &app.settings;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Settings) else { return };
    let panel = layout.panel(settings);
    let (in_panel, focus) = layout.focus(settings);
    // Another text size changes the rows, but nothing is built again.
    let fresh = memory.layout.is_none_or(|old| Layout { text: layout.text, ..old } != layout);
    if !fresh {
        memory.layout = Some(layout);
    }
    if fresh {
        kit.commands.entity(screen).despawn_related::<Children>();
        *memory = Memory { layout: Some(layout), ..default() };
        let looks = Section::ALL.map(|section| (layout.card(section), look(section)));
        let mut parts = cards::spawn(&mut kit.commands, screen, &looks, layout.panel);
        parts.begin(settings.section.index());
        memory.parts = Some(parts);
        memory.panel = [Spring::rest(panel.min.y), Spring::rest(panel.height())];
    }
    let Some(parts) = &mut memory.parts else { return };

    // The rows, or the key being typed.
    let page = match &settings.field {
        Some(field) => Page::Field(field.service, field.step),
        None => Page::Rows(settings.section),
    };
    if memory.page != Some(page) {
        let way = memory.page.map_or(Vec2::ZERO, |old| old.way(page));
        memory.way = way;
        memory.twins.clear();
        // The old page is gone before the new one is readable, so that texts never overlap.
        for sheet in memory.sheets.take().into_iter().flatten() {
            kit.commands.entity(sheet).insert(Turned { to: -way * 0.4, gone: Spring::rest(0.0) });
        }
        let node = || Node { overflow: Overflow::clip(), ..filling() };
        let sheets = [parts.panel, parts.dark_panel].map(|panel| {
            kit.commands.spawn((node(), Pose::default(), Fade(1.0), Pickable::IGNORE, ChildOf(panel))).id()
        });
        memory.sheets = Some(sheets);
        if let Some(field) = &settings.field {
            field::head(&mut kit.commands, sheets[0], &layout, field, way);
            field::problem(&mut kit.commands, sheets[0], way);
            for stop in [Stop::Text, Stop::Page, Stop::Paste, Stop::Done] {
                let [light, dark] = [(sheets[0], false), (sheets[1], true)]
                    .map(|(parent, dark)| field::stop(&mut kit.commands, parent, &layout, field, stop, dark, way));
                memory.twins.push(Twin { at: Spots::Stop(stop), light, dark, top: None, looks: None });
            }
        }
        memory.page = Some(page);
    }
    if let (None, Some(sheets)) = (&settings.field, memory.sheets) {
        // Most rows wait for their turn to appear, so they can be built one by one.
        let most = if fresh { usize::MAX } else { 1 };
        rows(&mut kit, sheets, &layout, &app, &mut memory.twins, memory.way, most);
    }

    parts.stretch(&kit, &mut nodes, &mut memory.panel, panel);

    // A held direction already leans towards the next row or card.
    let mut goal = focus;
    if app.lean.y != 0.0 && !app.menu && settings.field.is_none() && settings.item() != Item::Numbers {
        let step = if app.lean.y > 0.0 { 1 } else { -1 };
        let next = if settings.inside {
            let items = settings.items();
            let at = items.iter().position(|item| *item == settings.item()).unwrap_or(0) as i32 + step;
            usize::try_from(at).ok().and_then(|at| items.get(at)).map(|item| layout.row(settings, *item))
        } else {
            let at = settings.section.index() as i32 + step;
            usize::try_from(at).ok().and_then(|at| Section::ALL.get(at)).map(|section| layout.card(*section))
        };
        if let Some(next) = next {
            goal.min = goal.min.lerp(next.min, app.lean.y.abs());
            goal.max = goal.max.lerp(next.max, app.lean.y.abs());
        }
    }
    if in_panel {
        // The plate stays on its row while the panel moves.
        let corner = Vec2::new(panel.min.x, memory.panel[0].at);
        goal = moved(goal, corner);
    }
    // A pressed part shrinks in all its copies, together with the plate.
    let at = match &settings.field {
        _ if !settings.inside => Spots::Card(settings.section),
        Some(field) => Spots::Stop(field.stop),
        None => Spots::Row(settings.item()),
    };
    let mut give = 1.0;
    let cards = parts.cards.iter().zip(Section::ALL);
    let cards = cards.map(|(card, section)| (Spots::Card(section), card.light, card.dark));
    for (spot, light, dark) in cards.chain(memory.twins.iter().map(|twin| (twin.at, twin.light, twin.dark))) {
        let press = cards::press(&mut kit, [light, dark], tapped && spot == at);
        if spot == at {
            give = press;
        }
    }
    parts.follow(&mut kit, &mut nodes, &mut memory.plate, goal, layout.unit, give);
    parts.choose(&mut kit, &mut lines, settings.section.index());

    for twin in &mut memory.twins {
        let (Spots::Row(item), Some(top)) = (twin.at, &mut twin.top) else { continue };
        let place = layout.row(settings, item);
        top.follow(place.min.y, kit.still.feel(Feel::NORMAL), dt);
        for part in [twin.light, twin.dark] {
            if let Ok(mut node) = nodes.get_mut(part)
                && node.height != px(place.height())
            {
                node.height = px(place.height());
            }
            kit.put(part, Vec2::new(place::RIM, top.at), Vec2::ONE);
        }
    }
}

/// Updates the rows of a section. At most `most` new ones are built at once.
fn rows(
    kit: &mut Kit,
    sheets: [Entity; 2],
    layout: &Layout,
    app: &App,
    twins: &mut Vec<Twin>,
    way: Vec2,
    mut most: usize,
) {
    let settings = &app.settings;
    let items = settings.items();
    let first = twins.is_empty();
    twins.retain_mut(|twin| {
        let stays = matches!(twin.at, Spots::Row(item) if items.contains(&item));
        if !stays {
            for part in [twin.light, twin.dark] {
                kit.send_away(part, Vec2::ZERO);
            }
        }
        stays
    });
    for (order, &item) in items.iter().enumerate() {
        let looks = (settings.words(&app.config, item), row::shape(settings.control(&app.config, item)));
        let place = layout.row(settings, item);
        let at_twin = twins.iter().position(|twin| twin.at == Spots::Row(item));
        let index = at_twin.unwrap_or_else(|| {
            let from = if first { way } else { Vec2::ZERO };
            let node = || at(0.0, 0.0, place.width(), place.height());
            let start = Pose::at(place.min.x, place.min.y);
            let flow = |order| Flow::arrive(order, from);
            let order = if first { LATER * (way != Vec2::ZERO) as usize + order } else { 2 };
            let click = Click(Action::Set(Spot::Row(item)));
            let light =
                kit.commands.spawn((node(), start, flow(order), Press::default(), click, ChildOf(sheets[0]))).id();
            let dark = kit.commands.spawn((node(), start, flow(order), Pickable::IGNORE, ChildOf(sheets[1]))).id();
            twins.push(Twin { at: Spots::Row(item), light, dark, top: Some(Spring::rest(place.min.y)), looks: None });
            twins.len() - 1
        });
        let twin = &mut twins[index];
        if twin.looks.is_none() {
            if most == 0 {
                continue;
            }
            most -= 1;
        }
        if twin.looks.as_ref() != Some(&looks) {
            for (part, dark) in [(twin.light, false), (twin.dark, true)] {
                kit.commands
                    .entity(part)
                    .despawn_related::<Children>()
                    .with_children(|parent| row::fill(parent, layout, item, &looks.0, &looks.1, dark));
            }
            twin.looks = Some(looks);
        }
    }
}

fn look(section: Section) -> cards::Look {
    let (words, picture) = match section {
        Section::General => ("General", Icon::Power),
        Section::Comfort => ("Comfort", Icon::Moon),
        Section::Controller => ("Controller", Icon::Controller),
        Section::Screen => ("Screen", Icon::View),
        Section::Overlay => ("Overlay", Icon::Pulse),
        Section::Connections => ("Connections", Icon::Link),
        Section::Prices => ("Prices", Icon::Deals),
    };
    (words, picture, Action::Set(Spot::Section(section)))
}
