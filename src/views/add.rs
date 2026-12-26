//! Adding games, ROM folders and emulators: a file browser, and the questions some files need.
use super::{
    BOTTOM, Draw, Screen, TOP, changed,
    parts::{Cut, Spring},
};
use crate::{
    input::Click,
    state::{Action, App, Entry, Question, Row, home},
    theme::{self, text},
};
use bevy::{platform::collections::HashMap, prelude::*};
use onlauncher_core::emulators;
use std::path::Path;

const ROW: f32 = 64.0;
/// Space left of the names, where the marker sits.
const INDENT: f32 = 26.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(Update, (draw, animate).chain().in_set(Draw));
}

/// What the left side says and how long the list is.
#[derive(Clone, PartialEq, Default)]
struct Page {
    /// Tells lists apart, so a new one can slide in.
    key: String,
    depth: usize,
    heading: String,
    sentence: String,
    /// The folder or file this is about, and what it is in.
    subject: String,
    within: String,
    count: usize,
    /// Shown below the rows when there is nothing to pick.
    nothing: &'static str,
}

fn page(app: &App) -> Page {
    let about = |path: &Path| (label(path), path.parent().map(trail).unwrap_or_default());
    let depth = app.trail.len();
    if let Some(question) = &app.question {
        let (path, step, heading, sentence) = match question {
            Question::GameOrEmulator(path) => {
                (path, 1, "Is this a game or an emulator?", "Emulators are set up for one console at a time.")
            }
            Question::EmulatorConsole(path) => {
                (path, 2, "Which console is it for?", "Games for that console will open with this emulator.")
            }
            Question::RomConsole(path) => {
                (path, 1, "Which console is this for?", "More than one console uses files like this.")
            }
        };
        let (subject, within) = about(path);
        return Page {
            key: format!("{step} {}", path.display()),
            depth: depth + step,
            heading: heading.into(),
            sentence: sentence.into(),
            subject,
            within,
            count: app.answers(),
            nothing: "",
        };
    }
    let (subject, within) = app.folder.as_deref().map(about).unwrap_or_default();
    let empty = app.folder.is_some() && app.rows.len() <= 1;
    Page {
        key: format!("0 {:?}", app.folder),
        depth,
        heading: "Add games".into(),
        sentence: "Pick a game, an emulator, or a folder with your ROMs.".into(),
        subject,
        within,
        count: app.rows.len(),
        nothing: match empty {
            true if app.locked => "This folder can't be opened.",
            true => "There is nothing to add in here.",
            false => "",
        },
    }
}

/// A name for people, not the path.
fn label(path: &Path) -> String {
    if path == home() {
        return "Home".into();
    }
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None if path == Path::new("/") => "This computer".into(),
        None => path.display().to_string(),
    }
}

/// The last few folders of a path, such as "Home › Games › Old".
fn trail(path: &Path) -> String {
    const MOST: usize = 4;
    let home = home();
    let mut names = vec![];
    for folder in path.ancestors() {
        if names.len() == MOST {
            names.push("…".into());
            break;
        }
        names.push(label(folder));
        if folder == home {
            break;
        }
    }
    names.reverse();
    names.join(" › ")
}

#[derive(Clone, PartialEq)]
struct Item {
    label: String,
    note: String,
    done: bool,
}

fn item(app: &App, index: usize) -> Option<Item> {
    let item = |label: String, note: &str| Item { label, note: note.into(), done: false };
    let done = |label: String, note: &str| Item { label, note: note.into(), done: true };
    match &app.question {
        Some(Question::GameOrEmulator(_)) if index == 0 => return Some(item("Game".into(), "Goes in your library")),
        Some(Question::GameOrEmulator(_)) => return Some(item("Emulator".into(), "Plays games from a console")),
        Some(question) => {
            let (id, name) = emulators::consoles().nth(index)?;
            let ready = matches!(question, Question::EmulatorConsole(_)) && app.config.emulators.contains_key(id);
            return Some(if ready { done(name.into(), "Has an emulator") } else { item(name.into(), "") });
        }
        None => {}
    }
    Some(match app.rows.get(index)? {
        Row::AddFolder if app.folder.as_ref().is_some_and(|f| app.config.rom_dirs.contains(f)) => {
            done("Add this folder".into(), "Added")
        }
        Row::AddFolder => item("Add this folder".into(), "All ROMs in it"),
        Row::Up => item("Up one folder".into(), ""),
        Row::Entry(Entry { path, folder }) => {
            let config = &app.config;
            let added = config.rom_dirs.contains(path)
                || config.local_games.contains(path)
                || config.emulators.values().any(|p| p == path);
            let kind = path.extension().unwrap_or_default().to_string_lossy();
            match (added, folder) {
                (true, _) => done(label(path), "Added"),
                (false, true) => item(label(path), "Folder"),
                // Version numbers and the like are not file types.
                (false, false) if kind.len() > 8 || kind.contains(' ') => item(label(path), "File"),
                (false, false) if kind.is_empty() => item(label(path), "File"),
                (false, false) => item(label(path), &kind.to_uppercase()),
            }
        }
    })
}

#[derive(Component)]
struct Line {
    index: usize,
    item: Item,
    inner: Entity,
    name: Entity,
    note: Entity,
    lit: f32,
    age: f32,
    /// Direction it slides in from.
    from: f32,
    drawn: [f32; 3],
}

#[derive(Component)]
struct Content {
    scroll: Spring,
    count: usize,
    view: f32,
}

#[derive(Component)]
struct Marker(Spring);

#[derive(Default)]
struct Shown {
    page: Page,
    /// Width and height the screen was laid out for.
    size: Vec2,
    column: Option<Entity>,
    list: Option<Entity>,
    content: Option<Entity>,
    lines: HashMap<usize, Entity>,
    slow: bool,
    revision: u64,
}

fn cursor(app: &App) -> usize {
    if app.question.is_some() { app.answer } else { app.row }
}

// Bevy hands a system everything it needs as arguments.
#[allow(clippy::too_many_arguments)]
fn draw(
    app: Res<App>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(Entity, &Screen)>,
    contents: Query<&Content>,
    mut lines: Query<&mut Line>,
    mut commands: Commands,
    mut shown: Local<Shown>,
) {
    let Some((root, _)) = screens.iter().find(|(_, s)| **s == Screen::Add) else { return };
    if Screen::of(&app) != Screen::Add {
        if shown.column.is_some() {
            commands.entity(root).despawn_related::<Children>();
            *shown = Shown::default();
        }
        return;
    }
    let size = Vec2::new(window.width(), window.height()) / scale.0;
    if shown.column.is_none() || shown.size != size {
        let left = (size.x * 0.28).clamp(480.0, 640.0);
        let start = theme::EDGE + left + 80.0;
        let area = |left: f32, width: f32| Node {
            position_type: PositionType::Absolute,
            left: px(left),
            top: px(TOP),
            width: px(width),
            height: px(size.y - TOP - BOTTOM),
            ..default()
        };
        commands.entity(root).despawn_related::<Children>();
        let column = Node { flex_direction: FlexDirection::Column, ..area(theme::EDGE, left) };
        let list = Node { overflow: Overflow::clip(), ..area(start, (size.x - start - theme::EDGE).min(1100.0)) };
        *shown = Shown {
            size,
            column: Some(commands.spawn((column, Pickable::IGNORE, ChildOf(root))).id()),
            list: Some(commands.spawn((list, Pickable::IGNORE, ChildOf(root))).id()),
            ..default()
        };
    }

    // Most folders open at once; only a slow one needs a word.
    let slow = app.opening.as_ref().is_some_and(|o| o.since.elapsed().as_millis() > 400);
    if changed(&app, &mut shown.revision) || slow != shown.slow {
        shown.slow = slow;
        let mut page = page(&app);
        if slow {
            page.sentence = "Opening the folder".into();
        }
        let old = std::mem::replace(&mut shown.page, page);
        let page = &shown.page;
        if let Some(column) = shown.column
            && old != *page
        {
            header(&mut commands, column, page, old.heading != page.heading);
        }
        if old.key != page.key {
            let from = if page.depth >= old.depth { 40.0 } else { -40.0 };
            if let Some(content) = shown.content.take() {
                commands.entity(content).despawn();
            }
            shown.lines.clear();
            if let Some(list) = shown.list {
                let content = start_list(&mut commands, list, &shown.page, cursor(&app), size.y - TOP - BOTTOM);
                shown.content = Some(content);
                let first = scroll_to(cursor(&app), shown.page.count, size.y - TOP - BOTTOM);
                fill(&app, &mut commands, &mut shown, first, Some(from));
            }
            return;
        }
        for line in shown.lines.values() {
            if let Ok(mut line) = lines.get_mut(*line)
                && let Some(item) = item(&app, line.index)
                && item != line.item
            {
                for (id, value) in [(line.name, &item.label), (line.note, &item.note)] {
                    commands.entity(id).insert(Text::new(value.clone()));
                }
                commands.entity(line.name).insert(Cut::new(&item.label));
                line.item = item;
                line.drawn = [-1.0; 3];
            }
        }
    }
    if let Some(content) = shown.content.and_then(|c| contents.get(c).ok()) {
        fill(&app, &mut commands, &mut shown, content.scroll.at, None);
    }
}

fn header(commands: &mut Commands, column: Entity, page: &Page, fresh: bool) {
    commands.entity(column).despawn_related::<Children>().with_children(|column| {
        let lines = [
            (&page.heading, 60.0, 700, theme::PAPER, 0.0),
            (&page.sentence, 28.0, 450, theme::MUTED, 14.0),
            (&page.subject, 32.0, 600, theme::PAPER, 48.0),
            (&page.within, 24.0, 450, theme::MUTED, 6.0),
        ];
        for (order, (value, size, weight, color, space)) in lines.into_iter().enumerate() {
            if value.is_empty() {
                continue;
            }
            let node = Node { width: percent(100), margin: px(space).top(), overflow: Overflow::clip(), ..default() };
            column.spawn((node, Pickable::IGNORE)).with_children(|holder| {
                let mut line = holder.spawn(text(value, size, weight, color));
                if order == 2 {
                    line.insert(Cut::new(value));
                }
                if fresh {
                    line.insert((UiTransform::default(), theme::Reveal::new(order, Vec2::new(0.0, 14.0))));
                }
            });
        }
    });
}

/// Keeps the selection near the middle, except at both ends of the list.
fn scroll_to(cursor: usize, count: usize, view: f32) -> f32 {
    let middle = (cursor as f32 + 0.5) * ROW - view / 2.0;
    middle.min(count as f32 * ROW - view).max(0.0)
}

fn start_list(commands: &mut Commands, list: Entity, page: &Page, cursor: usize, view: f32) -> Entity {
    let place = |top: f32, height: f32| Node {
        position_type: PositionType::Absolute,
        top: px(top),
        width: percent(100),
        height: px(height),
        ..default()
    };
    let content = commands
        .spawn((
            Content { scroll: Spring::rest(scroll_to(cursor, page.count, view)), count: page.count, view },
            place(0.0, page.count as f32 * ROW),
            UiTransform::default(),
            Pickable::IGNORE,
            ChildOf(list),
        ))
        .id();
    commands.spawn((
        Marker(Spring::rest(cursor as f32 * ROW)),
        Node { width: px(4), ..place((ROW - 34.0) / 2.0, 34.0) },
        BackgroundColor(theme::LAMP),
        UiTransform::default(),
        Pickable::IGNORE,
        ChildOf(content),
    ));
    if !page.nothing.is_empty() {
        let node = Node { padding: px(INDENT).left(), ..place(page.count as f32 * ROW + 20.0, ROW) };
        commands.spawn((node, Pickable::IGNORE, ChildOf(content))).with_child((
            text(page.nothing, 28.0, 450, theme::MUTED),
            UiTransform::default(),
            theme::Reveal::new(2, Vec2::new(0.0, 14.0)),
        ));
    }
    content
}

/// Spawns the rows in view and drops the rest.
fn fill(app: &App, commands: &mut Commands, shown: &mut Shown, scroll: f32, from: Option<f32>) {
    let Some(content) = shown.content else { return };
    let first = (scroll / ROW).floor().max(0.0) as usize;
    let rows = first..(first + ((shown.size.y - TOP - BOTTOM) / ROW).ceil() as usize + 1).min(shown.page.count);
    shown.lines.retain(|index, line| {
        let keep = rows.contains(index);
        if !keep {
            commands.entity(*line).despawn();
        }
        keep
    });
    for index in rows {
        if shown.lines.contains_key(&index) {
            continue;
        }
        let Some(item) = item(app, index) else { continue };
        let age = if from.is_some() { (index - first) as f32 * -0.012 } else { 1.0 };
        shown.lines.insert(index, line(commands, content, index, item, age, from.unwrap_or(0.0)));
    }
}

fn line(commands: &mut Commands, content: Entity, index: usize, item: Item, age: f32, from: f32) -> Entity {
    let clear = Color::NONE;
    let name = commands.spawn((text(&item.label, 30.0, 500, clear), Cut::new(&item.label))).id();
    let holder = Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), overflow: Overflow::clip(), ..default() };
    let holder = commands.spawn((holder, Pickable::IGNORE)).add_child(name).id();
    let note = commands.spawn(text(&item.note, 22.0, 450, clear)).id();
    commands.entity(note).insert(TextLayout::no_wrap());
    let inner = Node {
        width: percent(100),
        height: percent(100),
        padding: UiRect { left: px(INDENT), right: px(14), ..default() },
        column_gap: px(30),
        align_items: AlignItems::Center,
        ..default()
    };
    let inner = commands.spawn((inner, UiTransform::default(), Pickable::IGNORE)).add_children(&[holder, note]).id();
    commands
        .spawn((
            Line { index, item, inner, name, note, lit: 0.0, age, from, drawn: [-1.0; 3] },
            Click(Action::Pick(index)),
            Node {
                position_type: PositionType::Absolute,
                top: px(index as f32 * ROW),
                width: percent(100),
                height: px(ROW),
                ..default()
            },
            ChildOf(content),
        ))
        .add_child(inner)
        .id()
}

fn animate(
    app: Res<App>,
    time: Res<Time>,
    content: Option<Single<(Entity, &mut Content)>>,
    mut marker: Query<(Entity, &mut Marker)>,
    mut lines: Query<&mut Line>,
    mut transforms: Query<&mut UiTransform>,
    mut colors: Query<&mut TextColor>,
) {
    let Some(content) = content else { return };
    let (entity, mut content) = content.into_inner();
    let dt = time.delta_secs().min(0.05);
    let cursor = cursor(&app).min(content.count.saturating_sub(1));
    let (count, view) = (content.count, content.view);
    content.scroll.follow(scroll_to(cursor, count, view), 15.0, dt);
    let scroll = content.scroll.at;
    if let Ok(mut transform) = transforms.get_mut(entity) {
        transform.set_if_neq(UiTransform::from_translation(Val2::px(0.0, -scroll)));
    }
    for (entity, mut marker) in &mut marker {
        marker.0.follow(cursor as f32 * ROW, 26.0, dt);
        if let Ok(mut transform) = transforms.get_mut(entity) {
            transform.set_if_neq(UiTransform::from_translation(Val2::px(0.0, marker.0.at)));
        }
    }

    // Rows fade towards an edge only when more of the list lies beyond it.
    let above = (scroll / ROW).clamp(0.0, 1.0);
    let below = ((count as f32 * ROW - view - scroll) / ROW).clamp(0.0, 1.0);
    let fade = |distance: f32| (distance / (ROW * 1.5)).clamp(0.0, 1.0);
    for mut line in &mut lines {
        line.age += dt;
        line.lit = theme::approach(line.lit, (line.index == cursor) as u8 as f32, 18.0, dt);
        let middle = (line.index as f32 + 0.5) * ROW - scroll;
        let entered = 1.0 - (1.0 - (line.age / 0.32).clamp(0.0, 1.0)).powi(4);
        let edge = (1.0 - above * (1.0 - fade(middle))) * (1.0 - below * (1.0 - fade(view - middle)));
        let now = [line.lit, entered, edge];
        if line.drawn == now {
            continue;
        }
        line.drawn = now;
        if let Ok(mut transform) = transforms.get_mut(line.inner) {
            transform.translation = Val2::px(10.0 * line.lit + line.from * (1.0 - entered), 0.0);
        }
        let note = if line.item.done { theme::GOOD } else { theme::MUTED };
        for (id, color) in [(line.name, theme::MUTED.mix(&theme::PAPER, line.lit)), (line.note, note)] {
            if let Ok(mut text) = colors.get_mut(id) {
                text.0 = color.with_alpha(entered * edge);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_read_like_places() {
        assert_eq!(trail(&home().join("Games/Old")), "Home › Games › Old");
        assert_eq!(label(&home()), "Home");
        #[cfg(unix)]
        {
            assert_eq!(trail(Path::new("/mnt/disk")), "This computer › mnt › disk");
            assert_eq!(trail(Path::new("/a/b/c/d/e/f")), "… › c › d › e › f");
        }
    }

    #[test]
    fn the_list_stops_at_both_ends() {
        assert_eq!(scroll_to(0, 100, 840.0), 0.0);
        assert_eq!(scroll_to(99, 100, 840.0), 100.0 * ROW - 840.0);
        assert_eq!(scroll_to(3, 5, 840.0), 0.0);
    }

    #[test]
    fn draws_only_the_rows_in_view() {
        use crate::{
            state::Tab,
            views::parts::tests::{run, stage},
        };
        let mut state = App { tab: Tab::Add, folder: Some("/cakes".into()), ..default() };
        state.rows =
            (0..500).map(|i| Row::Entry(Entry { path: format!("/cakes/{i}.iso").into(), folder: false })).collect();
        let mut app = stage(state, Screen::Add);
        plugin(&mut app);
        let lines = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            let mut lines: Vec<_> =
                world.query::<&Line>().iter(world).map(|l| (l.index, l.item.label.clone(), l.drawn)).collect();
            lines.sort_by_key(|l| l.0);
            lines
        };
        run(&mut app, 1.0);
        let top = lines(&mut app);
        assert!(top.len() < 20 && top[0] == (0, "0.iso".into(), [1.0; 3]));

        let mut state = app.world_mut().resource_mut::<App>();
        state.row = 499;
        state.touch();
        run(&mut app, 2.0);
        let end = lines(&mut app);
        assert!(end.len() < 20 && end.last() == Some(&(499, "499.iso".into(), [1.0; 3])));

        // A question replaces the list, and the folder comes back as it was.
        let mut state = app.world_mut().resource_mut::<App>();
        state.question = Some(Question::GameOrEmulator("/cakes/499.iso".into()));
        state.touch();
        run(&mut app, 1.0);
        let names: Vec<_> = lines(&mut app).into_iter().map(|l| l.1).collect();
        assert_eq!(names, ["Game", "Emulator"]);
        let mut state = app.world_mut().resource_mut::<App>();
        state.question = None;
        state.touch();
        run(&mut app, 1.0);
        assert_eq!(lines(&mut app).last(), end.last());
    }
}
