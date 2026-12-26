//! Lays out the page. Nothing moves here; `mod.rs` brings it to life.
use super::{Item, Layer, Part, Picture, Reel, words};
use crate::{
    input::Click,
    state::{Action, App, Button, Strip},
    theme::{self, text},
    views::{BOTTOM, TOP},
};
use bevy::{
    ecs::hierarchy::ChildSpawnerCommands,
    prelude::*,
    text::{LineHeight, Strikethrough},
};
use onlauncher_core::{meta::BeatTimes, *};
use std::time::{SystemTime, UNIX_EPOCH};

/// How much of the lower half shows before scrolling: just its heading.
pub const PEEK: f32 = BOTTOM + 52.0;
pub const LOGO: Vec2 = Vec2::new(620.0, 170.0);
/// Everything stays inside this width, which fits the narrowest screen.
const WIDTH: f32 = 1280.0;
const SHOT_GAP: f32 = 24.0;

/// When each group of facts became known, in seconds since the page opened.
#[derive(Clone, Copy, Default)]
pub struct Arrivals {
    pub details: f32,
    pub offers: f32,
    pub needs: f32,
    pub beat: f32,
}

type Parent<'a, 'w> = ChildSpawnerCommands<'w>;

pub fn page(body: &mut Parent, app: &App, game: &Game, arrivals: Arrivals) {
    body.spawn(Node {
        position_type: PositionType::Absolute,
        left: px(theme::EDGE),
        top: px(TOP),
        width: px(WIDTH),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        ..default()
    })
    .with_children(|main| {
        title(main, game);
        facts(main, app, game, arrivals);
        buttons(main, app, game, arrivals);
        let needs = app.needs.get(&game.id).map_or(&[][..], |n| n);
        if let Some(details) = app.detail(game).filter(|d| !d.description.is_empty()) {
            let room = if needs.is_empty() { 330 } else { 160 };
            main.spawn((
                text(words::shorten(&details.description, room), 26.0, 420, theme::PAPER),
                LineHeight::RelativeToFont(1.42),
                Node { max_width: px(880), margin: px(36).top(), ..default() },
                Part::new(Layer::Main, arrivals.details, 4),
            ));
        }
        let scores = app.detail(game).map(scores).unwrap_or_default();
        let hours = app.beat(game).and_then(|b| b.times.as_ref()).map(hours).unwrap_or_default();
        // Scores and what is needed share a row until there are too many figures.
        let crowded = scores.len() + hours.len() > 2;
        main.spawn(Node { column_gap: px(64), margin: px(38).top(), ..default() }).with_children(|row| {
            for entry in scores {
                figure(row, entry, Part::new(Layer::Main, arrivals.details, 5));
            }
            for entry in hours {
                figure(row, entry, Part::new(Layer::Main, arrivals.beat, 5));
            }
            if !crowded {
                needed(row, needs, true, arrivals.needs);
            }
        });
        if crowded {
            main.spawn(Node { margin: px(24).top(), ..default() })
                .with_children(|row| needed(row, needs, false, arrivals.needs));
        }
    });

    body.spawn(Node {
        position_type: PositionType::Absolute,
        left: px(theme::EDGE),
        right: px(theme::EDGE),
        top: percent(100),
        margin: px(-PEEK).top(),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        ..default()
    })
    .with_children(|more| {
        let shots = app.detail(game).map_or(&[][..], |d| &d.screenshots);
        let offers = app.offers(game);
        if !shots.is_empty() {
            heading(more, "Screenshots", Layer::Peek, Strip::Screenshots, arrivals.details);
            screenshots(more, shots, shot_size(app, game), arrivals.details);
        }
        if !offers.is_empty() {
            let layer = if shots.is_empty() { Layer::Peek } else { Layer::More };
            heading(more, "Prices", layer, Strip::Offers, arrivals.offers);
            prices(more, offers, arrivals.offers);
        }
    });
}

fn title(main: &mut Parent, game: &Game) {
    main.spawn(Node {
        width: percent(100),
        height: px(LOGO.y),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::FlexEnd,
        align_items: AlignItems::FlexStart,
        ..default()
    })
    .with_children(|space| {
        let (size, name) = match game.title.chars().count() {
            0..=24 => (96.0, game.title.clone()),
            25..=46 => (72.0, game.title.clone()),
            _ => (58.0, words::shorten(&game.title, 100)),
        };
        // A logo can turn out to be missing or broken, so its game's name waits behind it.
        let layer = if game.logo.is_some() { Layer::TitleBehindLogo } else { Layer::Main };
        space.spawn((
            text(name, size, 750, theme::PAPER),
            LineHeight::RelativeToFont(1.08),
            Node { max_width: percent(100), ..default() },
            Part::new(layer, 0.0, 0),
        ));
        if let Some(logo) = &game.logo {
            space.spawn((
                ImageNode::default(),
                Node { position_type: PositionType::Absolute, left: px(0), bottom: px(0), ..default() },
                Part::new(Layer::Main, 0.0, 0),
                Picture::Logo(logo.clone()),
                Pickable::IGNORE,
            ));
        }
    });
}

fn facts(main: &mut Parent, app: &App, game: &Game, arrivals: Arrivals) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mine = [
        Some(words::place(game)),
        game.playtime.filter(|m| *m > 0).map(words::playtime),
        game.last_played.filter(|t| *t > 0).map(|t| words::last_played(t, now)),
    ];
    line(main, mine.into_iter().flatten(), theme::PAPER, 26, Part::new(Layer::Main, 0.0, 1));

    let known = match app.details.get(&game.id) {
        Some(Some(Ok(details))) => vec![
            words::shorten(&details.developer, 40),
            words::year(&details.release_date).to_owned(),
            details.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "),
            details.controller.clone().unwrap_or_default(),
        ],
        // The title is already right above, and can be too long to repeat.
        Some(Some(Err(error))) => {
            vec![words::shorten(&error.replace(&format!("\"{}\"", game.title), "this game"), 100)]
        }
        _ => vec!["Getting details…".into()],
    };
    let known = known.into_iter().filter(|fact| !fact.is_empty());
    line(main, known, theme::MUTED, 8, Part::new(Layer::Main, arrivals.details, 2));
}

/// Facts side by side. The height is fixed, so late facts don't push anything around.
fn line(main: &mut Parent, facts: impl Iterator<Item = String>, color: Color, above: i32, part: Part) {
    main.spawn(Node { height: px(34), column_gap: px(36), margin: px(above).top(), flex_shrink: 0.0, ..default() })
        .with_children(|line| {
            for fact in facts {
                line.spawn((text(fact, 25.0, 480, color), TextLayout::no_wrap(), part.clone()));
            }
        });
}

fn buttons(main: &mut Parent, app: &App, game: &Game, arrivals: Arrivals) {
    let missing = app.needs.get(&game.id).is_some_and(|needs| needs.iter().any(|n| n.ready == Some(false)));
    main.spawn(Node { column_gap: px(64), margin: px(34).top(), ..default() }).with_children(|row| {
        for (index, button) in app.buttons().into_iter().enumerate() {
            let (name, note, since) = match button {
                Button::Play if missing => ("Play".into(), "Not ready yet".into(), 0.0),
                Button::Play => ("Play".into(), "Ready".into(), 0.0),
                Button::Shelf => ("Shelf".into(), shelf(app.shelf(game)).into(), 0.0),
                Button::Trailer => ("Trailer".into(), "On Steam".into(), arrivals.details),
                Button::Offer => {
                    let Some(offer) = app.best_offer(game) else { continue };
                    (words::price(offer.price), offer.store.clone(), arrivals.offers)
                }
                Button::Beat => {
                    let source = app.beat(game).and_then(|b| b.times.as_ref()).map(|t| t.source.clone());
                    ("How long".into(), source.unwrap_or_else(|| "HowLongToBeat".into()), arrivals.beat)
                }
            };
            row.spawn((
                Click(Action::Pick(index)),
                Item(Strip::Buttons, index),
                Node { flex_direction: FlexDirection::Column, padding: px(6).bottom(), ..default() },
            ))
            .with_children(|item| {
                let part = Part::new(Layer::Main, since, 3).of(Strip::Buttons, index);
                item.spawn((text(name, 44.0, 700, theme::PAPER), TextLayout::no_wrap(), part.clone()));
                item.spawn((text(note, 21.0, 450, theme::PAPER), TextLayout::no_wrap(), part));
            });
        }
    });
}

fn shelf(shelf: Shelf) -> &'static str {
    match shelf {
        Shelf::None => "Not set",
        Shelf::Backlog => "Backlog",
        Shelf::Playing => "Playing",
        Shelf::Finished => "Finished",
    }
}

/// A big number and what it means, such as 87 and "Metacritic".
struct Figure {
    value: String,
    about: String,
    color: Color,
}

fn hours(times: &BeatTimes) -> Vec<Figure> {
    [(times.main, "Main story"), (times.extras, "Main + extras"), (times.complete, "Everything")]
        .into_iter()
        .filter_map(|(hours, about)| {
            Some(Figure { value: words::hours(hours?), about: about.into(), color: theme::PAPER })
        })
        .collect()
}

fn scores(details: &Details) -> Vec<Figure> {
    let metacritic = details.metacritic.map(|score| Figure {
        value: score.to_string(),
        about: "Metacritic".into(),
        color: theme::score_color(score),
    });
    let steam = details.steam_positive.map(|percent| Figure {
        value: format!("{percent}%"),
        about: match details.steam_reviews {
            Some(reviews) => format!("of {} on Steam", words::count(reviews.into(), "review")),
            None => "on Steam".into(),
        },
        color: theme::score_color(percent),
    });
    metacritic.into_iter().chain(steam).collect()
}

fn figure(row: &mut Parent, figure: Figure, part: Part) {
    row.spawn(Node { flex_direction: FlexDirection::Column, flex_shrink: 0.0, ..default() }).with_children(|column| {
        column.spawn((
            text(figure.value, 68.0, 700, figure.color),
            LineHeight::RelativeToFont(1.1),
            TextLayout::no_wrap(),
            part.clone(),
        ));
        column.spawn((text(figure.about, 21.0, 450, theme::MUTED), TextLayout::no_wrap(), part));
    });
}

fn needed(row: &mut Parent, needs: &[Requirement], titled: bool, since: f32) {
    if needs.is_empty() {
        return;
    }
    let part = Part::new(Layer::Main, since, 5);
    row.spawn(Node { flex_direction: FlexDirection::Column, max_width: px(820), row_gap: px(16), ..default() })
        .with_children(|list| {
            if titled {
                list.spawn((text("What you need", 28.0, 650, theme::PAPER), part.clone()));
            }
            for need in needs {
                let (state, color) = match need.ready {
                    Some(true) => ("Ready", theme::GOOD),
                    Some(false) => ("Missing", theme::BAD),
                    None => ("Not found", theme::LAMP),
                };
                list.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(2), ..default() }).with_children(
                    |entry| {
                        entry.spawn(Node { column_gap: px(18), ..default() }).with_children(|top| {
                            top.spawn((text(need.name.clone(), 25.0, 600, theme::PAPER), part.clone()));
                            top.spawn((text(state, 25.0, 600, color), part.clone()));
                        });
                        if need.ready != Some(true) {
                            entry.spawn((text(need.hint.clone(), 22.0, 420, theme::MUTED), part.clone()));
                        }
                    },
                );
            }
        });
}

fn heading(more: &mut Parent, name: &str, layer: Layer, strip: Strip, since: f32) {
    // Clicking the heading that peeks in at the bottom goes there.
    let scroll = (layer == Layer::Peek).then_some(Click(Action::Down));
    let mut heading = more.spawn(Node { margin: px(18).bottom(), ..default() });
    if let Some(scroll) = scroll {
        heading.insert(scroll);
    }
    heading.with_child((text(name, 30.0, 650, theme::PAPER), Part::new(layer, since, 6).under(strip)));
}

/// Pictures get the room that prices leave.
fn shot_size(app: &App, game: &Game) -> Vec2 {
    let height = if app.offers(game).is_empty() { 640.0 } else { 500.0 };
    Vec2::new((height * 16.0_f32 / 9.0).round(), height)
}

fn screenshots(more: &mut Parent, shots: &[std::path::PathBuf], size: Vec2, since: f32) {
    let length = shots.len() as f32 * (size.x + SHOT_GAP) - SHOT_GAP;
    more.spawn((
        Reel { step: size.x + SHOT_GAP, length },
        UiTransform::default(),
        Node { column_gap: px(SHOT_GAP), margin: px(44).bottom(), ..default() },
    ))
    .with_children(|reel| {
        for (index, path) in shots.iter().enumerate() {
            reel.spawn((
                Click(Action::PickOn(Strip::Screenshots, index)),
                Item(Strip::Screenshots, index),
                ImageNode { image_mode: NodeImageMode::Stretch, ..default() },
                Node { width: px(size.x), height: px(size.y), flex_shrink: 0.0, ..default() },
                Part::new(Layer::More, since, 0).of(Strip::Screenshots, index),
                Picture::Shot(path.clone()),
            ));
        }
    });
}

fn prices(more: &mut Parent, offers: &[Deal], since: f32) {
    more.spawn(Node { column_gap: px(64), ..default() }).with_children(|row| {
        for (index, offer) in offers.iter().enumerate() {
            row.spawn((
                Click(Action::PickOn(Strip::Offers, index)),
                Item(Strip::Offers, index),
                Node { flex_direction: FlexDirection::Column, padding: px(6).bottom(), ..default() },
            ))
            .with_children(|item| {
                let part = Part::new(Layer::More, since, 0).of(Strip::Offers, index);
                item.spawn((text(words::price(offer.price), 44.0, 700, theme::PAPER), part.clone()));
                item.spawn((text(offer.store.clone(), 23.0, 550, theme::PAPER), TextLayout::no_wrap(), part.clone()));
                item.spawn(Node { column_gap: px(12), ..default() }).with_children(|saving| {
                    if offer.savings_percent == 0 {
                        saving.spawn((text("Full price", 21.0, 450, theme::MUTED), part));
                        return;
                    }
                    saving.spawn((
                        text(words::price(offer.normal_price), 21.0, 450, theme::MUTED),
                        Strikethrough,
                        part.clone(),
                    ));
                    saving.spawn((
                        text(format!("{}% off", offer.savings_percent), 21.0, 600, theme::GOOD),
                        TextLayout::no_wrap(),
                        part,
                    ));
                });
            });
        }
    });
}

/// Every screenshot lies on top of the others, so moving through them can fade across.
pub fn viewer(viewer: &mut Parent, shots: &[std::path::PathBuf]) {
    for (index, path) in shots.iter().enumerate() {
        viewer.spawn((
            ImageNode { image_mode: NodeImageMode::Stretch, ..default() },
            Node { position_type: PositionType::Absolute, ..default() },
            Part::new(Layer::Viewer, 0.0, 0).of(Strip::Screenshots, index),
            Picture::Full(path.clone()),
            Pickable::IGNORE,
        ));
    }
}
