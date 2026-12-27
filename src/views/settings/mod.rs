//! The settings: three cards, a panel with the rows of the chosen one, and a preview of the overlay.
//!
//! From back to front: the cards and the panel with light words, the white plate, and dark copies of the words that
//! show only on the plate. There is one plate, which goes from the cards to the rows and to the keys being typed.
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
    motion::{Feel, Spring, Still, stretch},
    parts::{Covered, Fade, Flow, Icon, Line, Paint, Pose, Press, at, filling, icon, label, panel, plate},
    settings::{Control, Item, Section, Service, Spot, Stop},
    state::{Action, App},
    theme,
    worker::Worker,
};
use bevy::{
    asset::RenderAssetUsages,
    picking::{
        events::{PointerDrag, PointerPress},
        pointer::PointerButton,
    },
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use place::{CARD, Layout, PAD};
use row::{Slide as Slider, centered};

const CARD_FILL: Color = Color::srgba(0.063, 0.063, 0.078, 0.90);
/// Fainter than around the panel, as the cards lie on the darkest part of the screen.
const EDGE: Color = Color::srgba(1.0, 1.0, 1.0, 0.01);

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(PostStartup, setup)
        .add_systems(
            Update,
            (
                shade,
                (measure, update, turn, row::animate, field::update, preview::update, friends_see::update)
                    .chain()
                    .run_if(ready),
            )
                .in_set(Draw)
                .after(super::switch),
        )
        .add_observer(|event: On<PointerPress>, sliders: Sliders, app: ResMut<App>, worker: Res<Worker>| {
            slide(event.entity, event.button, event.pointer.position.x, sliders, app, worker);
        })
        .add_observer(|event: On<PointerDrag>, sliders: Sliders, app: ResMut<App>, worker: Res<Worker>| {
            slide(event.entity, event.button, event.pointer.position.x, sliders, app, worker);
        });
}

type Sliders<'w, 's> = (
    Query<'w, 's, (&'static Slider, &'static ComputedNode, &'static UiGlobalTransform)>,
    Single<'w, 's, &'static Window>,
);

fn slide(
    entity: Entity,
    button: PointerButton,
    pointer: f32,
    (sliders, window): Sliders,
    mut app: ResMut<App>,
    worker: Res<Worker>,
) {
    let Ok((slider, node, place)) = sliders.get(entity) else { return };
    if button != PointerButton::Primary {
        return;
    }
    let part = row::along(node, place, pointer * window.scale_factor());
    app.gamepad = false;
    app.menu = false;
    app.act(Action::Set(Spot::Slide(slider.0, (part * 100.0).round() as u32)), &worker);
}

/// Darkens the art behind the cards and at the bottom, while this screen is here.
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

/// The same shade as on the home screen. The interface mixes light and not numbers, which needs a stronger one for
/// the same look.
fn shadow() -> Image {
    let size = UVec2::new(1024, 256);
    let ramp = |from: f32, to: f32, x: f32| ((x - from) / (to - from)).clamp(0.0, 1.0);
    let dots = (0..size.x * size.y).flat_map(|i| {
        let (x, y) = ((i % size.x) as f32 / size.x as f32, (i / size.x) as f32 / size.y as f32);
        let left = (0.722 - 0.373 * ramp(0.0, 0.24, x)) * (1.0 - ramp(0.24, 0.46, x));
        let below = 0.659 * ramp(0.64, 1.0, y);
        let through = (1.0 - left) * (1.0 - below);
        // A little noise, or the steps between shades would show.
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

/// Also while the screen is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Settings && slide.seen() > 0.0);
    boot.ready() && (leaving || Screen::of(&app) == Screen::Settings)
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

/// What the panel shows.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Rows(Section),
    Field(Service, usize),
}

impl Page {
    /// Later ones come in from below, and deeper ones from the right.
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

/// Something that can have the focus, in light and in dark.
struct Twin {
    at: Spots,
    light: Entity,
    dark: Entity,
    /// Where a row is, as others can come in above it.
    top: Option<Spring>,
    /// What it was built from.
    looks: Option<((String, bool), Control)>,
}

struct Parts {
    panel: Entity,
    dark_panel: Entity,
    plate: Entity,
    cards: Vec<Twin>,
    /// The card, its icon tile, its icon and its edge, whose colours change with the chosen section.
    fills: [[Entity; 4]; Section::ALL.len()],
}

/// How much later a new page comes in than the old one starts to leave, counted in parts that arrive.
pub const LATER: usize = 3;

/// A page that is on its way out.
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
    let dt = time.delta_secs().min(0.05);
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
    parts: Option<Parts>,
    page: Option<Page>,
    /// Where the page came from, compared to its place.
    way: Vec2,
    twins: Vec<Twin>,
    /// What the page is on, for light and dark words.
    sheets: Option<[Entity; 2]>,
    /// Top and height of the panel.
    panel: [Spring; 2],
    plate: [Spring; 4],
    current: [Spring; Section::ALL.len()],
}

fn update(
    time: Res<Time>,
    mut app: ResMut<App>,
    still: Res<Still>,
    layout: Res<Measured>,
    screens: Query<(Entity, &Screen)>,
    mut nodes: Query<&mut Node>,
    mut poses: Query<&mut Pose>,
    mut paints: Query<&mut Paint>,
    mut lines: Query<&mut Line>,
    mut presses: Query<&mut Press>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let layout = layout.0;
    let memory = &mut *memory;
    let tapped = std::mem::take(&mut app.bypass_change_detection().settings.tap);
    let settings = &app.settings;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Settings) else { return };
    let panel = layout.panel(settings);
    let (in_panel, focus) = layout.focus(settings);
    // Other letters change the rows, but build nothing new.
    let fresh = memory.layout.is_none_or(|old| Layout { text: layout.text, ..old } != layout);
    if !fresh {
        memory.layout = Some(layout);
    }
    if fresh {
        commands.entity(screen).despawn_related::<Children>();
        *memory = Memory { layout: Some(layout), ..default() };
        memory.parts = Some(spawn(&mut commands, screen, &layout));
        memory.panel = [Spring::rest(panel.min.y), Spring::rest(panel.height())];
        for (index, spring) in memory.current.iter_mut().enumerate() {
            *spring = Spring::rest((settings.section.index() == index) as u8 as f32);
        }
    }
    let Some(parts) = &memory.parts else { return };

    // The rows, or the key being typed.
    let page = match &settings.field {
        Some(field) => Page::Field(field.service, field.step),
        None => Page::Rows(settings.section),
    };
    if memory.page != Some(page) {
        let way = memory.page.map_or(Vec2::ZERO, |old| old.way(page));
        memory.way = way;
        memory.twins.clear();
        // The old page is gone before the new one can be read, so that words never lie on words.
        for sheet in memory.sheets.take().into_iter().flatten() {
            commands.entity(sheet).insert(Turned { to: -way * 0.4, gone: Spring::rest(0.0) });
        }
        let node = || Node { overflow: Overflow::clip(), ..filling() };
        let sheets = [parts.panel, parts.dark_panel]
            .map(|panel| commands.spawn((node(), Pose::default(), Fade(1.0), Pickable::IGNORE, ChildOf(panel))).id());
        memory.sheets = Some(sheets);
        if let Some(field) = &settings.field {
            field::head(&mut commands, sheets[0], &layout, field, way);
            field::problem(&mut commands, sheets[0], way);
            for stop in [Stop::Text, Stop::Page, Stop::Paste, Stop::Done] {
                let [light, dark] = [(sheets[0], false), (sheets[1], true)]
                    .map(|(parent, dark)| field::stop(&mut commands, parent, &layout, field, stop, dark, way));
                memory.twins.push(Twin { at: Spots::Stop(stop), light, dark, top: None, looks: None });
            }
        }
        memory.page = Some(page);
    }
    if let (None, Some(sheets)) = (&settings.field, memory.sheets) {
        // Most rows wait for their turn to come in, so there is time to build them one by one.
        let most = if fresh { usize::MAX } else { 1 };
        rows(&mut commands, &mut flows, sheets, &layout, &app, &mut memory.twins, memory.way, most);
    }

    // The panel is as high as what is in it.
    for (spring, goal) in memory.panel.iter_mut().zip([panel.min.y, panel.height()]) {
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

    // The way a held direction already is towards the next row or card.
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
        goal = Rect { min: goal.min + corner, max: goal.max + corner };
    }
    let goals = [goal.min.x, goal.min.y, goal.width(), goal.height()];
    if fresh {
        memory.plate = goals.map(Spring::rest);
    }
    for (spring, goal) in memory.plate.iter_mut().zip(goals) {
        spring.follow(goal, still.feel(Feel::QUICK), dt);
    }

    // What is pressed gives way in all its copies, together with the plate.
    let at = match &settings.field {
        _ if !settings.inside => Spots::Card(settings.section),
        Some(field) => Spots::Stop(field.stop),
        None => Spots::Row(settings.item()),
    };
    let mut give = 1.0;
    for twin in parts.cards.iter().chain(&memory.twins) {
        if tapped
            && twin.at == at
            && let Ok(mut press) = presses.get_mut(twin.light)
        {
            press.tap();
        }
        let press = poses.get(twin.light).map_or(1.0, |pose| pose.press);
        if twin.at == at {
            give = press;
        }
        if let Ok(mut pose) = poses.get_mut(twin.dark)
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
        // Rows are wide, so a stretch of the same share would be too much for them.
        let soft = stretch(memory.plate[1].speed()) * give;
        let rest = memory.plate.iter().all(|spring| spring.speed() == 0.0);
        let at = Vec2::new(x, y);
        let at = if rest { (at * layout.unit).round() / layout.unit } else { at };
        pose.set_if_neq(Pose { at, scale: soft, ..default() });
    }

    // Every row goes to its place.
    for twin in &mut memory.twins {
        let (Spots::Row(item), Some(top)) = (twin.at, &mut twin.top) else { continue };
        let place = layout.row(settings, item);
        top.follow(place.min.y, still.feel(Feel::NORMAL), dt);
        for part in [twin.light, twin.dark] {
            if let Ok(mut node) = nodes.get_mut(part)
                && node.height != px(place.height())
            {
                node.height = px(place.height());
            }
            let at = Vec2::new(place::RIM, top.at);
            match poses.get_mut(part) {
                Ok(mut pose) if pose.at != at => pose.at = at,
                Ok(_) => {}
                Err(_) => _ = commands.entity(part).insert(Pose { at, ..default() }),
            }
        }
    }

    for (index, [fill, tile, sign, edge]) in parts.fills.into_iter().enumerate() {
        let spring = &mut memory.current[index];
        spring.follow((settings.section.index() == index) as u8 as f32, Feel::QUICK, dt);
        let here = spring.at.clamp(0.0, 1.0);
        let mut set = |part: Entity, color: Color| {
            if let Ok(mut paint) = paints.get_mut(part) {
                paint.set_if_neq(Paint(color));
            }
        };
        set(fill, CARD_FILL.mix(&Color::srgba(0.27, 0.27, 0.34, 0.72), here));
        set(tile, theme::WHITE.with_alpha(0.02 + 0.98 * here));
        set(sign, theme::WHITE.mix(&theme::DARK, here));
        if let Ok(mut line) = lines.get_mut(edge) {
            line.set_if_neq(Line(EDGE.mix(&theme::WHITE, here)));
        }
    }
}

/// Brings the rows of a section in line with what they say now. At most so many new ones are filled at once.
fn rows(
    commands: &mut Commands,
    flows: &mut Query<&mut Flow>,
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
                match flows.get_mut(part) {
                    Ok(mut flow) => flow.leave(0, Vec2::ZERO),
                    Err(_) => commands.entity(part).despawn(),
                }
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
            let light = commands.spawn((node(), start, flow(order), Press::default(), click, ChildOf(sheets[0]))).id();
            let dark = commands.spawn((node(), start, flow(order), Pickable::IGNORE, ChildOf(sheets[1]))).id();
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
                commands
                    .entity(part)
                    .despawn_related::<Children>()
                    .with_children(|parent| row::fill(parent, layout, item, &looks.0, &looks.1, dark));
            }
            twin.looks = Some(looks);
        }
    }
}

fn spawn(commands: &mut Commands, screen: Entity, layout: &Layout) -> Parts {
    let mut fills = [[Entity::PLACEHOLDER; 4]; Section::ALL.len()];
    let mut lights = [Entity::PLACEHOLDER; Section::ALL.len()];
    for section in Section::ALL {
        let place = layout.card(section);
        let node =
            Node { border_radius: BorderRadius::all(px(26)), ..at(place.min.x, place.min.y, place.width(), CARD) };
        let light = commands
            .spawn((
                node,
                BackgroundColor(Color::NONE),
                Paint(CARD_FILL),
                Press::default(),
                Click(Action::Set(Spot::Section(section))),
                ChildOf(screen),
            ))
            .id();
        let [tile, sign] = card(commands, light, layout, section, false);
        let edge = Node { border: px(2).all(), border_radius: BorderRadius::all(px(26)), ..filling() };
        let edge = (edge, BorderColor::all(Color::NONE), Line(EDGE), Pickable::IGNORE, ChildOf(light));
        let edge = commands.spawn(edge).id();
        (fills[section.index()], lights[section.index()]) = ([light, tile, sign, edge], light);
    }
    let node = || Node { overflow: Overflow::clip(), ..at(layout.panel.x, 0.0, layout.panel.y, 0.0) };
    let round = Node { border_radius: BorderRadius::all(px(40)), ..node() };
    let light_panel = commands.spawn((panel(round), ChildOf(screen))).id();
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, 0.0), 32.0), ChildOf(screen))).id();
    let dark = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(screen))).id();
    let cards = Section::ALL.map(|section| {
        let place = layout.card(section);
        let copy = commands
            .spawn((
                at(place.min.x, place.min.y, place.width(), CARD),
                Pose::default(),
                Pickable::IGNORE,
                ChildOf(dark),
            ))
            .id();
        card(commands, copy, layout, section, true);
        Twin { at: Spots::Card(section), light: lights[section.index()], dark: copy, top: None, looks: None }
    });
    let dark_panel = commands.spawn((node(), Pickable::IGNORE, ChildOf(dark))).id();
    Parts { panel: light_panel, dark_panel, plate, cards: cards.into(), fills }
}

/// Returns the tile and the icon on it.
fn card(commands: &mut Commands, parent: Entity, layout: &Layout, section: Section, dark: bool) -> [Entity; 2] {
    let (words, picture) = match section {
        Section::General => ("General", Icon::Power),
        Section::Comfort => ("Comfort", Icon::Moon),
        Section::Controller => ("Controller", Icon::Controller),
        Section::Screen => ("Screen", Icon::View),
        Section::Overlay => ("Overlay", Icon::Pulse),
        Section::Connections => ("Connections", Icon::Link),
        Section::Prices => ("Prices", Icon::Deals),
    };
    let ink = if dark { theme::DARK } else { theme::WHITE };
    let tile = Node { border_radius: BorderRadius::all(px(16)), ..centered(at(12.0, 12.0, 76.0, 92.0)) };
    let tile = commands
        .spawn((
            tile,
            BackgroundColor(Color::NONE),
            Paint(ink.with_alpha(if dark { 0.2 } else { 0.02 })),
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id();
    let sign = commands.spawn((icon(picture, 36.0, ink), ChildOf(tile))).id();
    let room = layout.card - 108.0 - PAD / 2.0;
    let column = Node { justify_content: JustifyContent::FlexStart, ..centered(at(108.0, 0.0, room, CARD)) };
    commands
        .spawn((column, Pickable::IGNORE, ChildOf(parent)))
        .with_child((label(words, 25.0, if dark { 700 } else { 600 }, ink), theme::Within(room)));
    [tile, sign]
}
