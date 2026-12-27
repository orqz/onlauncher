//! What friends get to see on Discord, next to the rows that change it.
use super::place::Layout;
use crate::{
    motion::{Feel, Spring, Still},
    parts::{Fit, Flow, at, dark_pill, label, panel, picture, pill},
    settings::{Item, Section, Sight, short},
    state::App,
    theme,
};
use bevy::prelude::*;
use onlauncher_core::friends::Shown;
use std::path::PathBuf;

/// The card is not wider than it is on a profile.
const WIDEST: f32 = 560.0;
const PAD: f32 = 30.0;
const HEAD: f32 = 42.0;
const BUTTON: f32 = 60.0;

/// Everything that decides how the card looks.
#[derive(Clone, PartialEq)]
struct Looks {
    shown: Option<Shown>,
    art: Option<PathBuf>,
    caption: String,
}

struct Parts {
    layout: Layout,
    root: Entity,
    card: Option<(Entity, Looks)>,
    /// Top of the card, which stands in the middle whatever is on it.
    top: Spring,
}

#[derive(Default)]
pub struct Memory(Option<Parts>);

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    layout: Option<Res<super::Measured>>,
    screens: Query<(Entity, &super::Screen)>,
    mut flows: Query<&mut Flow>,
    mut nodes: Query<&mut Node>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let Some(layout) = layout.map(|layout| layout.0) else { return };
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == super::Screen::Settings) else { return };
    let settings = &app.settings;
    let here = settings.section == Section::Connections && settings.field.is_none();
    let sight = settings.sight.as_ref().filter(|_| here);
    let wanted = layout.preview.filter(|_| sight.is_some());
    if memory.0.as_ref().is_some_and(|parts| wanted.is_none() || parts.layout != layout)
        && let Some(parts) = memory.0.take()
    {
        match flows.get_mut(parts.root) {
            Ok(mut flow) if parts.layout == layout => flow.leave(0, Vec2::new(60.0, 0.0)),
            _ => commands.entity(parts.root).try_despawn(),
        }
    }
    let (Some((left, room)), Some(sight)) = (wanted, sight) else { return };
    let Some(looks) = looks(&app, sight) else { return };
    let width = room.min(WIDEST);
    let goal = (layout.screen.y - height(&looks, width)) / 2.0;
    let parts = memory.0.get_or_insert_with(|| {
        let place = at(left, goal, width, layout.screen.y);
        let root =
            commands.spawn((place, Flow::arrive(3, Vec2::new(90.0, 0.0)), Pickable::IGNORE, ChildOf(screen))).id();
        Parts { layout, root, card: None, top: Spring::rest(goal) }
    });
    parts.top.follow(goal, still.feel(Feel::NORMAL), time.delta_secs().min(0.05));
    if let Ok(mut node) = nodes.get_mut(parts.root)
        && node.top != px(parts.top.at)
    {
        node.top = px(parts.top.at);
    }
    if parts.card.as_ref().is_some_and(|(_, old)| *old == looks) {
        return;
    }
    let first = parts.card.is_none();
    if let Some((old, _)) = parts.card.take()
        && let Ok(mut flow) = flows.get_mut(old)
    {
        flow.leave(0, Vec2::ZERO);
    }
    // The first one comes in with the root.
    let flow = if first { Flow::here() } else { Flow::arrive(1, Vec2::ZERO) };
    let card = commands.spawn((at(0.0, 0.0, width, layout.screen.y), flow, Pickable::IGNORE, ChildOf(parts.root))).id();
    commands.entity(card).with_children(|card| fill(card, &looks, width));
    parts.card = Some((card, looks));
}

/// None until it is known what the game's store says about it.
fn looks(app: &App, sight: &Sight) -> Option<Looks> {
    // What a row is about is what its preview shows.
    let browsing = app.settings.inside && app.settings.item() == Item::Browsing;
    if browsing || sight.game.is_none() {
        let shown = (sight.on && app.config.discord.browsing).then(Shown::browsing);
        return Some(Looks { shown, art: None, caption: "While no game runs".into() });
    }
    let (id, title) = sight.game.as_ref()?;
    let shown = if sight.on { app.settings.seen(id)?.clone() } else { None };
    // The same picture as on the web, but already here.
    let game = app.games.iter().find(|game| game.id == *id);
    let art =
        game.filter(|_| shown.as_ref().is_some_and(|shown| shown.picture.is_some())).and_then(|game| app.cover(game));
    Some(Looks { shown, art, caption: format!("While you play {}", crate::words::name(&short(title, 28))) })
}

fn art_size(width: f32) -> f32 {
    if width > 500.0 { 168.0 } else { 124.0 }
}

fn card_height(looks: &Looks, width: f32) -> f32 {
    let Some(shown) = &looks.shown else { return 150.0 };
    let middle = if looks.art.is_some() { art_size(width) } else { 112.0 };
    PAD * 2.0 + HEAD + middle + if shown.button.is_some() { BUTTON + 24.0 } else { 0.0 }
}

/// The card and the words below it.
fn height(looks: &Looks, width: f32) -> f32 {
    card_height(looks, width) + 70.0
}

fn fill(parent: &mut ChildSpawnerCommands, looks: &Looks, width: f32) {
    let height = card_height(looks, width);
    let node =
        Node { border_radius: BorderRadius::all(px(40)), overflow: Overflow::clip(), ..at(0.0, 0.0, width, height) };
    parent.spawn((panel(node), Pickable::IGNORE)).with_children(|card| match &looks.shown {
        Some(shown) => profile(card, shown, looks.art.clone(), width),
        None => {
            let column = column(at(PAD, 0.0, width - PAD * 2.0, height));
            card.spawn((column, Pickable::IGNORE)).with_children(|column| {
                column.spawn(label("Nothing", 28.0, 700, theme::WHITE));
                column.spawn(label("Friends don't see that you play", 20.0, 500, theme::MUTED));
            });
        }
    });
    let below = Node {
        height: px(52),
        padding: px(24).horizontal(),
        align_items: AlignItems::Center,
        ..at(0.0, height + 18.0, 0.0, 0.0)
    };
    parent.spawn((dark_pill(Node { width: auto(), height: px(52), ..below }), Pickable::IGNORE)).with_child(label(
        looks.caption.as_str(),
        20.0,
        500,
        theme::MUTED,
    ));
}

fn column(node: Node) -> Node {
    Node { flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, row_gap: px(5), ..node }
}

/// Built like the card on a Discord profile, in our own look.
fn profile(card: &mut ChildSpawnerCommands, shown: &Shown, art: Option<PathBuf>, width: f32) {
    card.spawn((at(PAD, PAD - 4.0, width - PAD * 2.0, 28.0), Pickable::IGNORE)).with_child(label(
        "Playing",
        20.0,
        600,
        theme::MUTED,
    ));
    let size = if art.is_some() { art_size(width) } else { 112.0 };
    let mut left = PAD;
    if art.is_some() {
        let node = Node { border_radius: BorderRadius::all(px(20)), ..at(PAD, PAD + HEAD, size, size) };
        card.spawn(picture(art, 360, Fit::Cover(1.0), node));
        left += size + 24.0;
    }
    let room = width - left - PAD;
    // Wide letters take about 17 units at this size, and there is place for two lines.
    let title = short(&shown.title, (room / 17.0 * 1.8) as usize);
    card.spawn((column(at(left, PAD + HEAD, room, size)), Pickable::IGNORE)).with_children(|column| {
        column.spawn(super::row::lines_of(&crate::words::name(&title), 28.0, 700, theme::WHITE));
        if let Some(line) = &shown.line {
            column.spawn(label(line.as_str(), 21.0, 500, theme::MUTED));
        }
        // Any time does to show that there is one.
        if shown.timed {
            column.spawn(label("12:34", 21.0, 600, theme::ONLINE));
        }
    });
    if let Some((words, _)) = &shown.button {
        let node = Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..at(PAD, PAD + HEAD + size + 24.0, width - PAD * 2.0, BUTTON)
        };
        card.spawn((pill(node, super::row::HALF), Pickable::IGNORE)).with_child(label(*words, 22.0, 600, theme::WHITE));
    }
}
