//! The line that is being written, and the keyboard below it. Both lie over everything else.
use super::{Draw, differs, unit};
use crate::{
    backdrop::{Boot, INSET, Stage},
    input::Click,
    motion::{Feel, Spring, Still, snap},
    parts::{
        self, Covered, Fade, Flow, Icon, Paint, Pose, Press, at, filling, icon, label, pill, plate, prompt::prompt,
    },
    state::{Action, App},
    theme,
};
use bevy::prelude::*;
use onlauncher_core::{
    letters::{COLUMNS, Cap, Key, ROWS, Shift},
    pad::{Brand, Place},
};

const KEY: Vec2 = Vec2::new(104.0, 88.0);
const GAP: f32 = 12.0;
const PAD: f32 = 22.0;
const BOTTOM: f32 = INSET + 62.0;
/// Its top while it writes for another program, with room for the other forms of a letter.
const LIVE_TOP: f32 = 96.0;
const RADIUS: f32 = 26.0;
/// Colours are mixed as light, so these are fainter than they look.
const FILL: f32 = 0.0165;
const SOFT_FILL: f32 = 0.007;
/// A form of a letter in the list above its key.
const FORM: f32 = 76.0;

fn size() -> Vec2 {
    let grid = Vec2::new(COLUMNS as f32, ROWS as f32);
    grid * (KEY + GAP) - GAP + 2.0 * PAD
}

/// Where a key is in the panel.
fn place(cap: &Cap) -> Rect {
    let corner = Vec2::new(cap.column as f32, cap.row as f32) * (KEY + GAP) + PAD;
    Rect::from_corners(corner, corner + Vec2::new(cap.width as f32 * (KEY.x + GAP) - GAP, KEY.y))
}

#[derive(Component)]
pub struct Over;
/// The text on both sides of the cursor.
#[derive(Component)]
struct Half {
    after: bool,
}
#[derive(Component)]
struct Caret;
#[derive(Component)]
struct Row;
/// The letter or name on a key, by its place in `Typist::caps`.
#[derive(Component)]
struct Glyph(usize);
#[derive(Component)]
struct ShiftKey;

/// A letter on its way from its key to the text.
#[derive(Component)]
struct Flight {
    from: Vec2,
    way: Spring,
}

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Shown>()
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Over, filling(), Pickable::IGNORE, GlobalZIndex(40)));
        })
        .add_systems(Update, (build, text, keys, fly).chain().in_set(Draw).run_if(|boot: Res<Boot>| boot.ready()));
    #[cfg(target_os = "linux")]
    app.add_systems(Update, (build, keys).chain().after(Draw).before(parts::Animate).run_if(crate::over::is_typing));
}

/// Below the keyboard while it writes for another program.
#[cfg(target_os = "linux")]
pub fn live_bottom() -> f32 {
    LIVE_TOP + size().y
}

/// Takes all of it away at once.
#[cfg(target_os = "linux")]
pub fn clear(over: Entity, commands: &mut Commands) {
    commands.entity(over).despawn_related::<Children>();
    commands.insert_resource(Shown::default());
}

/// What there is of it now.
#[derive(Resource, Default)]
pub struct Shown {
    seen: Spring,
    /// Catches clicks that would go to the screen behind.
    catcher: Option<Entity>,
    /// The words above the text, and all of the text with them.
    head: Option<(String, Entity)>,
    hints: Option<Entity>,
    panel: Option<Panel>,
}

struct Panel {
    root: Entity,
    plate: Entity,
    /// What is printed on the controller, as the keys show some of its buttons.
    brand: Brand,
    /// Left, top and width of the plate.
    spot: Option<[Spring; 3]>,
    /// Letters that have left for the text.
    sent: u32,
    /// The other forms of a letter, and what they looked like.
    forms: Option<((Vec<char>, usize), Entity)>,
}

fn build(
    app: Res<App>,
    time: Res<Time>,
    over: Single<Entity, With<Over>>,
    mut stage: ResMut<Stage>,
    mut shown: ResMut<Shown>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
) {
    let shown = &mut *shown;
    let wanted = app.writing.is_some() as u8 as f32;
    shown.seen.follow(wanted, Feel::NORMAL, time.delta_secs().min(0.05));
    let covered = shown.seen.at.clamp(0.0, 1.0);
    let writing = app.writing.as_ref();
    if stage.covered != covered {
        stage.covered = covered;
    }
    if covered > 0.0 && writing.is_none_or(|writing| !writing.live) {
        stage.blur = stage.blur.max(covered);
        stage.veil = stage.veil.max(Vec2::splat(0.6 * covered));
    }

    let mut leave = |part: Entity, to: Vec2| {
        if let Ok(mut flow) = flows.get_mut(part) {
            flow.leave(0, to);
        }
    };
    let (above, below) = (Vec2::new(0.0, -60.0), Vec2::new(0.0, size().y + BOTTOM));
    let name = writing.map(|writing| &writing.name);
    if let Some((_, head)) = shown.head.take_if(|(old, _)| Some(&*old) != name) {
        leave(head, above);
    }
    if let Some(hints) = shown.hints.take_if(|_| writing.is_none_or(|writing| writing.keys)) {
        leave(hints, Vec2::ZERO);
    }
    if let Some(panel) =
        shown.panel.take_if(|panel| writing.is_none_or(|writing| !writing.keys) || panel.brand != app.brand)
    {
        leave(panel.root, below);
    }
    let Some(writing) = writing else {
        if let Some(catcher) = shown.catcher.take() {
            commands.entity(catcher).despawn();
        }
        return;
    };
    shown.catcher.get_or_insert_with(|| commands.spawn((filling(), ZIndex(-1), ChildOf(*over))).id());
    if shown.head.is_none() && !writing.live {
        shown.head = Some((writing.name.clone(), head(&mut commands, *over, &writing.name, above)));
    }
    if !writing.keys && !writing.live && shown.hints.is_none() {
        shown.hints = Some(hints(&mut commands, *over, &app));
    }
    if writing.keys && shown.panel.is_none() {
        let (root, plate) =
            keyboard(&mut commands, *over, &app, &writing.typist.caps(), if writing.live { -below } else { below });
        shown.panel = Some(Panel { root, plate, brand: app.brand, spot: None, sent: writing.sent, forms: None });
    }
}

fn head(commands: &mut Commands, over: Entity, name: &str, from: Vec2) -> Entity {
    let column = Node {
        position_type: PositionType::Absolute,
        top: px(INSET + 206.0),
        left: px(82),
        right: px(82),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(14),
        ..default()
    };
    let line = Node {
        width: percent(100),
        height: px(80),
        justify_content: JustifyContent::Center,
        overflow: Overflow::clip_x(),
        ..default()
    };
    let row = Node { align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
    let caret = Node { width: px(4), height: px(62), margin: px(4).horizontal(), flex_shrink: 0.0, ..default() };
    commands
        .spawn((column, Flow::arrive(0, from), Pickable::IGNORE, ChildOf(over)))
        .with_children(|column| {
            column.spawn(label(name, 23.0, 600, theme::SOFT));
            column.spawn((line, Pickable::IGNORE)).with_children(|line| {
                line.spawn((row, Pose::default(), Row, Pickable::IGNORE)).with_children(|row| {
                    row.spawn((label("", 62.0, 800, theme::WHITE), Half { after: false }));
                    row.spawn((pill(caret, theme::WHITE), Caret, Fade::default(), Pickable::IGNORE));
                    row.spawn((label("", 62.0, 800, theme::WHITE), Half { after: true }));
                });
            });
        })
        .id()
}

/// What Enter and Escape do, for those with a real keyboard.
fn hints(commands: &mut Commands, over: Entity, app: &App) -> Entity {
    let row = Node {
        position_type: PositionType::Absolute,
        top: px(INSET + 372.0),
        width: percent(100),
        justify_content: JustifyContent::Center,
        column_gap: px(44),
        ..default()
    };
    commands
        .spawn((row, Flow::arrive(3, Vec2::new(0.0, 30.0)), Pickable::IGNORE, ChildOf(over)))
        .with_children(|row| {
            for (button, words, action) in
                [(Place::Bottom, "Done", Action::Play), (Place::Right, "Cancel", Action::Back)]
            {
                let pair =
                    Node { column_gap: px(14), align_items: AlignItems::Center, padding: px(8).all(), ..default() };
                row.spawn((pair, Click(action), Press::default())).with_children(|pair| {
                    pair.spawn(prompt(app.prompt(button), 34.0, theme::SOFT));
                    pair.spawn(label(words, 24.0, 600, theme::SOFT));
                });
            }
        })
        .id()
}

/// The panel and the plate in it.
fn keyboard(commands: &mut Commands, over: Entity, app: &App, caps: &[Cap], from: Vec2) -> (Entity, Entity) {
    let size = size();
    // Other programs have their line of text at the bottom.
    let live = app.writing.as_ref().is_some_and(|writing| writing.live);
    let (top, bottom) = if live { (px(LIVE_TOP), auto()) } else { (auto(), px(BOTTOM)) };
    let node = Node {
        position_type: PositionType::Absolute,
        left: percent(50),
        margin: px(-size.x / 2.0).left(),
        top,
        bottom,
        width: px(size.x),
        height: px(size.y),
        border_radius: BorderRadius::all(px(44)),
        ..default()
    };
    let root = commands.spawn((parts::panel(node), Flow::arrive(0, from), ChildOf(over))).id();
    let layer = || (Node { overflow: Overflow::clip(), ..filling() }, Pickable::IGNORE, ChildOf(root));
    let cap_node = |cap: &Cap| {
        let place = place(cap);
        Node {
            border_radius: BorderRadius::all(px(RADIUS)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: px(14),
            ..at(place.min.x, place.min.y, place.width(), place.height())
        }
    };
    commands.spawn(layer()).with_children(|light| {
        for (index, cap) in caps.iter().enumerate() {
            let fill = if matches!(cap.key, Key::Letter(_)) { FILL } else { SOFT_FILL };
            let click = Click(Action::Letter(cap.row, cap.column));
            let mut key = light.spawn((
                cap_node(cap),
                BackgroundColor(Color::NONE),
                Paint(theme::WHITE.with_alpha(fill)),
                Press::default(),
                click,
            ));
            if cap.key == Key::Shift {
                key.insert(ShiftKey);
            }
            key.with_children(|key| inside(key, app, index, cap, theme::WHITE));
        }
    });
    let plate = commands.spawn((plate(at(0.0, 0.0, KEY.x, KEY.y), RADIUS), ChildOf(root))).id();
    commands.spawn((layer(), Covered(plate))).with_children(|dark| {
        for (index, cap) in caps.iter().enumerate() {
            dark.spawn((cap_node(cap), Pickable::IGNORE))
                .with_children(|key| inside(key, app, index, cap, theme::DARK));
        }
    });
    (root, plate)
}

fn inside(key: &mut ChildSpawnerCommands, app: &App, index: usize, cap: &Cap, ink: Color) {
    let faint = ink.with_alpha(0.75);
    let button = |place| prompt(app.sign(place), 34.0, faint);
    match cap.key {
        Key::Letter(_) => _ = key.spawn((label("", 32.0, 700, ink), Glyph(index))),
        Key::Page => _ = key.spawn((label("", 24.0, 600, ink), Glyph(index))),
        Key::Shift => _ = key.spawn(icon(Icon::Up, 30.0, ink)),
        Key::Delete => {
            key.spawn(icon(Icon::Erase, 30.0, ink));
            key.spawn(button(Place::Left));
        }
        Key::Space => {
            key.spawn(label("Space", 24.0, 600, ink));
            key.spawn(button(Place::Top));
        }
        Key::Done => {
            let live = app.writing.as_ref().is_some_and(|writing| writing.live);
            key.spawn(label(if live { "Enter" } else { "Done" }, 24.0, 600, ink));
            key.spawn(button(Place::SmallRight));
        }
    }
}

fn text(
    app: Res<App>,
    time: Res<Time>,
    still: Res<Still>,
    mut halves: Query<(&Half, &mut Text)>,
    mut rows: Query<(&ComputedNode, &ChildOf, &Children, &mut Pose), With<Row>>,
    mut carets: Query<&mut Fade, With<Caret>>,
    nodes: Query<&ComputedNode>,
    mut last: Local<(Option<(String, String)>, f32)>,
) {
    let Some(writing) = &app.writing else { return };
    let (before, after) = writing.typist.shown();
    let (shown, calm) = &mut *last;
    *calm += time.delta_secs();
    // Spaces at the end of a line take no room, but these do.
    let hard = |words: String| words.replace(' ', "\u{a0}");
    if differs(shown, (hard(before), hard(after))) {
        *calm = 0.0;
    }
    let Some((before, after)) = shown else { return };
    for (half, mut text) in &mut halves {
        let wanted = if half.after { &*after } else { &*before };
        if text.0 != *wanted {
            text.0.clone_from(wanted);
        }
    }
    // Breathes while nothing is typed.
    let seen = if still.0 { 1.0 } else { 0.5 + 0.5 * (*calm * 5.0).cos() };
    for mut fade in &mut carets {
        fade.set_if_neq(Fade(seen));
    }
    for (row, line, parts, mut pose) in &mut rows {
        let (Ok(line), Some(Ok(before))) = (nodes.get(line.parent()), parts.first().map(|part| nodes.get(*part)))
        else {
            continue;
        };
        let unit = row.inverse_scale_factor();
        let [wide, room, before] = [row, line, before].map(|node| node.size().x * unit);
        // In a line that is too long, the part around the cursor is seen.
        let spare = ((wide - room) / 2.0).max(0.0);
        let shift = (room / 2.0 - 60.0 - (before - wide / 2.0)).clamp(-spare, spare).round();
        if pose.at.x != shift {
            pose.at.x = shift;
        }
    }
}

fn keys(
    app: Res<App>,
    time: Res<Time>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    over: Single<Entity, With<Over>>,
    mut shown: ResMut<Shown>,
    mut glyphs: Query<(&Glyph, &mut Text)>,
    mut shifts: Query<&mut Paint, With<ShiftKey>>,
    mut plates: Query<(&mut Pose, &mut Node, &mut Press)>,
    mut commands: Commands,
) {
    let (Some(writing), Some(panel)) = (&app.writing, &mut shown.panel) else { return };
    let typist = &writing.typist;
    let caps = typist.caps();
    for (&Glyph(index), mut text) in &mut glyphs {
        let mut buffer = [0; 4];
        let words = match caps.get(index).map(|cap| cap.key) {
            Some(Key::Letter(letter)) => &*letter.encode_utf8(&mut buffer),
            Some(Key::Page) => typist.next_page(),
            _ => continue,
        };
        if text.0 != words {
            text.0 = words.into();
        }
    }
    let fill = match typist.shift {
        Shift::Off => SOFT_FILL,
        Shift::Once => 0.06,
        Shift::Locked => 0.3,
    };
    for mut paint in &mut shifts {
        paint.set_if_neq(Paint(theme::WHITE.with_alpha(fill)));
    }

    let focus = place(&typist.focus());
    let goals = [focus.min.x, focus.min.y, focus.width()];
    let spot = panel.spot.get_or_insert(goals.map(Spring::rest));
    let dt = time.delta_secs().min(0.05);
    // Never behind the thumb.
    spot.iter_mut().zip(goals).for_each(|(spring, goal)| spring.follow(goal, still.feel(Feel::from(46.0)), dt));
    let sent = std::mem::replace(&mut panel.sent, writing.sent) != writing.sent;
    if let Ok((mut pose, mut node, mut press)) = plates.get_mut(panel.plate) {
        let unit = unit(&window, &scale);
        let at = Vec2::new(snap(spot[0].at, unit), snap(spot[1].at, unit));
        if pose.at != at {
            pose.at = at;
        }
        if node.width != px(spot[2].at) {
            node.width = px(spot[2].at);
        }
        if sent {
            press.tap();
        }
    }
    let size = size();
    let window = window.size() / scale.0;
    let corner = Vec2::new((window.x - size.x) / 2.0, window.y - BOTTOM - size.y);
    if sent
        && !still.0
        && !writing.live
        && let Some(letter) = typist.before().filter(|letter| *letter != ' ')
    {
        let letter = if typist.secret { '•' } else { letter };
        let from = corner + focus.center();
        let node = centered(at(-KEY.x / 2.0, -KEY.y / 2.0, KEY.x, KEY.y));
        commands.spawn((
            node,
            Pose { at: from, ..default() },
            Fade(1.0),
            Flight { from, way: Spring::default() },
            Pickable::IGNORE,
            ChildOf(*over),
            children![label(crate::words::name(&letter.to_string()), 32.0, 700, theme::WHITE)],
        ));
    }

    let wanted = typist.choice.as_ref();
    if panel.forms.as_ref().map(|(forms, _)| forms) != wanted {
        let old = panel.forms.take();
        let fresh = old.is_none();
        if let Some((_, old)) = old {
            commands.entity(old).despawn();
        }
        if let Some((letters, chosen)) = wanted {
            let wide = letters.len() as f32 * FORM + 16.0;
            // Stays above the panel's own width.
            let left = (focus.center().x - 8.0 - FORM / 2.0).clamp(PAD, size.x - PAD - wide);
            let node = Node { border_radius: BorderRadius::all(px(34)), ..at(left, focus.min.y - 104.0, wide, 92.0) };
            let list = commands.spawn((parts::panel(node), ZIndex(3), ChildOf(panel.root))).id();
            if fresh {
                commands.entity(list).insert(Flow::arrive(0, Vec2::new(0.0, 24.0)));
            }
            commands.entity(list).with_children(|list| {
                for (index, letter) in letters.iter().enumerate() {
                    let here = index == *chosen;
                    let node = Node {
                        border_radius: BorderRadius::all(px(26)),
                        ..centered(at(8.0 + index as f32 * FORM, 8.0, FORM, 76.0))
                    };
                    let (paper, ink) = if here { (theme::WHITE, theme::DARK) } else { (Color::NONE, theme::WHITE) };
                    list.spawn((node, BackgroundColor(Color::NONE), Paint(paper), Pickable::IGNORE)).with_child(label(
                        crate::words::name(&letter.to_string()),
                        32.0,
                        700,
                        ink,
                    ));
                }
            });
            panel.forms = Some(((letters.clone(), *chosen), list));
        }
    }
}

fn centered(node: Node) -> Node {
    Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..node }
}

fn fly(
    time: Res<Time>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    carets: Query<&UiGlobalTransform, With<Caret>>,
    mut flights: Query<(Entity, &mut Flight, &mut Pose, &mut Fade)>,
    mut commands: Commands,
) {
    let to = carets.iter().next().map(|place| place.translation / unit(&window, &scale));
    for (entity, mut flight, mut pose, mut fade) in &mut flights {
        flight.way.follow(1.0, Feel::QUICK, time.delta_secs().min(0.05));
        let (way, Some(to)) = (flight.way.at, to) else {
            commands.entity(entity).despawn();
            continue;
        };
        if way > 0.985 {
            commands.entity(entity).despawn();
            continue;
        }
        // It grows into the size of the text.
        pose.set_if_neq(Pose { at: flight.from.lerp(to, way), scale: Vec2::splat(1.0 + 0.9 * way), ..*pose });
        fade.set_if_neq(Fade(1.0 - way * way));
    }
}
