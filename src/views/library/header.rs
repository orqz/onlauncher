//! The selected game above the row, or a few words when there is nothing to show.
use super::{HEADER_BOTTOM, returned, step, words};
use crate::{
    art::Art,
    backdrop::Boot,
    input::Click,
    state::{Action, App, Tab},
    theme::{self, Reveal, approach, text},
    views::changed,
    worker::Worker,
};
use bevy::prelude::*;
use onlauncher_core::{Details, Game};
use std::time::{SystemTime, UNIX_EPOCH};

const TITLE_WIDTH: f32 = 1060.0;
const LOGO_PIXELS: u32 = 1000;

#[derive(Component)]
pub struct Title;
#[derive(Component)]
pub struct Logo;
#[derive(Component)]
pub struct Facts;
#[derive(Component)]
pub struct Ratings;

/// Fades and slides the title or logo of a newly selected game.
#[derive(Component)]
pub struct Entrance {
    /// 0 when just selected, 1 when settled.
    shown: f32,
    side: f32,
    waiting: bool,
}

#[derive(Default)]
pub struct Memory {
    key: String,
    selected: usize,
    facts: Vec<String>,
    rated: bool,
    revision: u64,
    last_frame: f32,
    logo: Option<Handle<Image>>,
    logo_failed: bool,
}

pub fn spawn(root: &mut ChildSpawnerCommands) {
    let entrance = || Entrance { shown: 0.0, side: 0.0, waiting: false };
    let line = |height: f32, gap: f32| Node {
        height: px(height),
        column_gap: px(gap),
        align_items: AlignItems::Center,
        ..default()
    };
    root.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(theme::EDGE),
            bottom: px(HEADER_BOTTOM),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|column| {
        column.spawn((
            Logo,
            entrance(),
            ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() },
            Node { display: Display::None, margin: px(24).bottom(), ..default() },
            UiTransform::default(),
            Pickable::IGNORE,
        ));
        column.spawn((
            Title,
            entrance(),
            text("", 84.0, 700, theme::PAPER),
            TextLayout { linebreak: LineBreak::WordOrCharacter, ..default() },
            bevy::text::LineHeight::RelativeToFont(1.08),
            Node { max_width: px(TITLE_WIDTH), margin: px(16).bottom(), ..default() },
            UiTransform::default(),
        ));
        column.spawn((Facts, line(36.0, 34.0), Pickable::IGNORE));
        column.spawn((Ratings, line(38.0, 34.0), Pickable::IGNORE));
    });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update(
    time: Res<Time>,
    app: Res<App>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    mut art: ResMut<Art>,
    title: Single<(&mut Text, &mut TextFont, &mut Node, &mut Entrance), (With<Title>, Without<Logo>)>,
    logo: Single<(&mut ImageNode, &mut Node, &mut Entrance), (With<Logo>, Without<Title>)>,
    facts: Single<Entity, With<Facts>>,
    ratings: Single<Entity, With<Ratings>>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let back = returned(&time, &mut memory.last_frame);
    let logo_path = app.game().and_then(|g| g.logo.clone());
    let picture = logo_path.as_ref().and_then(|path| art.get(path, LOGO_PIXELS, &worker));
    let failed = logo_path.as_ref().is_none_or(|path| art.failed(path));
    let ready = picture != memory.logo || failed != memory.logo_failed;
    if !changed(&app, &mut memory.revision) && !ready && !back {
        return;
    }
    memory.logo.clone_from(&picture);
    memory.logo_failed = failed;

    // Neighbours are loaded early, so their logos are there at once.
    for step in [-2, -1, 1, 2] {
        let near = app.selected.checked_add_signed(step).and_then(|i| app.shown.get(i));
        if let Some(path) = near.and_then(|&i| app.games[i].logo.as_ref()) {
            art.get(path, LOGO_PIXELS, &worker);
        }
    }

    let (mut name, mut font, mut title_node, mut title_in) = title.into_inner();
    let (mut image, mut logo_node, mut logo_in) = logo.into_inner();
    let message = message(&app);
    let key = app.game().map_or_else(|| format!("{} {}", message.0, app.gamepad), |g| g.id.clone());
    let fresh = key != memory.key || back;
    if fresh {
        let side = (app.selected as f32 - memory.selected as f32).clamp(-1.0, 1.0);
        for entrance in [&mut title_in, &mut logo_in] {
            **entrance = Entrance { shown: 0.0, side, waiting: false };
        }
        memory.key = key;
        memory.selected = app.selected;
        memory.facts.clear();
        memory.rated = false;
        commands.entity(*facts).despawn_related::<Children>();
        commands.entity(*ratings).despawn_related::<Children>();

        const SIZES: [(f32, usize); 5] = [(92.0, 1), (76.0, 1), (64.0, 2), (54.0, 2), (46.0, 3)];
        let full = app.game().map_or(message.0.as_str(), |g| &g.title);
        let (short, size) = words::fit(full, TITLE_WIDTH, &SIZES);
        name.0 = short;
        font.font_size = FontSize::Px(size);
    }

    let logo_size = picture.as_ref().and_then(|p| images.get(p)).map(|i| logo_size(i.size_f32()));
    logo_in.waiting = logo_size.is_none();
    title_in.waiting = !failed;
    if let (Some(size), Some(picture)) = (logo_size, picture) {
        image.image = picture;
        logo_node.width = px(size.x);
        logo_node.height = px(size.y);
    }
    logo_node.display = if logo_size.is_some() { Display::Flex } else { Display::None };
    title_node.display = if failed { Display::Flex } else { Display::None };

    let Some(game) = app.game() else {
        if fresh {
            explain(&app, message.1, *facts, *ratings, &mut commands);
        }
        return;
    };
    let details = app.detail(game);
    write_facts(&app, game, details, *facts, memory, &mut commands);
    if let Some(details) = details
        && !memory.rated
    {
        memory.rated = true;
        commands.entity(*ratings).with_children(|line| rate(line, details));
    }
}

/// Wide and tall logos get about the same area, so none looks shy or shouts.
fn logo_size(picture: Vec2) -> Vec2 {
    let ratio = picture.x / picture.y.max(1.0);
    let width = (76_000.0 * ratio).sqrt().min(620.0).min(210.0 * ratio);
    Vec2::new(width, width / ratio)
}

fn write_facts(
    app: &App,
    game: &Game,
    details: Option<&Details>,
    line: Entity,
    memory: &mut Memory,
    commands: &mut Commands,
) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
    let mut facts = words::facts(game, app.shelf(game), now);
    facts.extend(details.map(words::details).unwrap_or_default());
    if facts == memory.facts {
        return;
    }
    // Only what is new moves; the words already there stay still.
    let same = facts.iter().zip(&memory.facts).take_while(|(new, old)| new == old).count();
    let known = memory.facts.len();
    commands.entity(line).with_children(|line| {
        for (order, fact) in facts[same..].iter().enumerate() {
            let words = text(fact, 25.0, 500, theme::PAPER);
            let mut words = line.spawn((words, TextLayout::no_wrap(), UiTransform::default()));
            if same + order >= known {
                words.insert(Reveal::new(order, Vec2::new(14.0, 0.0)));
            }
        }
    });
    if same < known {
        commands.queue(move |world: &mut World| {
            let old: Vec<_> = world
                .get::<Children>(line)
                .map(|c| c.iter().skip(same).take(known - same).collect())
                .unwrap_or_default();
            old.into_iter().for_each(|entity| {
                world.despawn(entity);
            });
        });
    }
    memory.facts = facts;
}

fn rate(line: &mut ChildSpawnerCommands, details: &Details) {
    let scores = [
        details.metacritic.map(|score| (score, score.to_string(), "Metacritic")),
        details.steam_positive.map(|score| (score, format!("{score}%"), "positive on Steam")),
    ];
    for (order, (score, value, name)) in scores.into_iter().flatten().enumerate() {
        line.spawn((Node { column_gap: px(10), ..default() }, Pickable::IGNORE)).with_children(|pair| {
            for (words, weight, color) in [(value.as_str(), 700, theme::score_color(score)), (name, 500, theme::PAPER)]
            {
                pair.spawn((
                    text(words, 25.0, weight, color),
                    TextLayout::no_wrap(),
                    UiTransform::default(),
                    Reveal::new(order * 2, Vec2::new(14.0, 0.0)),
                ));
            }
        });
    }
}

fn message(app: &App) -> (String, &'static str) {
    if app.games.is_empty() && app.loading {
        ("Looking for your games".into(), "")
    } else if app.games.is_empty() {
        ("No games yet".into(), "Pick a folder with games, a single game or an emulator.")
    } else {
        let name = app.filters().get(app.filter).cloned().unwrap_or_default();
        (format!("{name} is empty"), "Press X on any game to move it between Backlog, Playing and Finished.")
    }
}

fn explain(app: &App, advice: &str, first: Entity, second: Entity, commands: &mut Commands) {
    let up = Vec2::new(0.0, 14.0);
    commands.entity(first).with_child((
        text(advice, 25.0, 500, theme::PAPER),
        UiTransform::default(),
        Reveal::new(2, up),
    ));
    if !app.games.is_empty() || app.loading {
        return;
    }
    let button = if app.gamepad { "LB" } else { "Q" };
    commands.entity(second).with_children(|line| {
        line.spawn((Click(Action::Open(Tab::Add)), Node { column_gap: px(10), ..default() })).with_children(|pair| {
            for (words, weight) in [(button, 700), ("Add games", 500)] {
                pair.spawn((text(words, 25.0, weight, theme::LAMP), UiTransform::default(), Reveal::new(5, up)));
            }
        });
    });
}

#[allow(clippy::type_complexity)]
pub fn fade(
    time: Res<Time>,
    boot: Res<Boot>,
    mut parts: Query<(&mut Entrance, &mut UiTransform, Option<&mut TextColor>, Option<&mut ImageNode>)>,
) {
    let dt = step(&time, &boot);
    for (mut entrance, mut transform, color, image) in &mut parts {
        if entrance.waiting || entrance.shown >= 1.0 {
            continue;
        }
        entrance.shown = approach(entrance.shown, 1.0, 13.0, dt);
        transform.translation = Val2::px(entrance.side * 34.0 * (1.0 - entrance.shown), 0.0);
        // Starts part way, so the name can still be read while flying through the row.
        let alpha = 0.35 + 0.65 * entrance.shown;
        if let Some(mut color) = color {
            color.0 = theme::PAPER.with_alpha(alpha);
        }
        if let Some(mut image) = image {
            image.color = Color::WHITE.with_alpha(alpha);
        }
    }
}
