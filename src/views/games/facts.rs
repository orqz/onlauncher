//! The logo of the selected game and what is known about it, above the large row.
use super::{Kind, Layout};
use crate::{
    art::Art,
    backdrop::{INSET, Stage},
    friends::Friends,
    parts::{Fit, Flow, Paint, at, picture},
    state::App,
    theme,
    views::{
        Screen,
        home::{self, Stat},
    },
    worker::Worker,
};
use bevy::prelude::*;

const LOGO: Vec2 = Vec2::new(560.0, 104.0);
const LOGO_PIXELS: u32 = 1000;
const TRAVEL: f32 = 64.0;

struct Group {
    id: String,
    root: Entity,
    parts: Vec<Entity>,
    row: Entity,
    /// The numbers that are there already.
    known: Vec<String>,
}

#[derive(Default)]
pub struct Memory {
    group: Option<Group>,
    old: Vec<(Entity, f32)>,
}

pub fn update(
    time: Res<Time>,
    app: Res<App>,
    friends: Res<Friends>,
    stage: Res<Stage>,
    layout: Res<Layout>,
    worker: Res<Worker>,
    screens: Query<(Entity, &Screen)>,
    mut art: ResMut<Art>,
    mut flows: Query<&mut Flow>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    memory.old.retain_mut(|(root, left)| {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            commands.entity(*root).despawn();
        }
        *left > 0.0
    });
    let open = Screen::of(&app) == Screen::Search && layout.kind == Kind::Row;
    let game = app.game().filter(|_| open);
    let travel = if stage.travel == Vec2::ZERO { Vec2::Y } else { stage.travel } * TRAVEL;
    if let Some(group) = memory.group.take_if(|group| game.is_none_or(|game| game.id != group.id)) {
        for (order, part) in group.parts.iter().enumerate() {
            if let Ok(mut flow) = flows.get_mut(*part) {
                flow.leave(order, travel);
            }
        }
        memory.old.push((group.root, 1.0));
    }
    let Some(game) = game else { return };
    let facts = facts(&app, &friends, game);
    if let Some(group) = &mut memory.group {
        for stat in facts {
            if !group.known.contains(&stat.about) {
                group.known.push(stat.about.clone());
                group.parts.push(fact(&mut commands, group.row, stat, Flow::arrive(1, travel * -0.4)));
            }
        }
        return;
    }
    if app.settle < 0.07 {
        return;
    }
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
    let room = Vec2::new(LOGO.x.min(layout.room), LOGO.y);
    let height = LOGO.y + 28.0 + 40.0;
    // Hangs above the covers, wherever those are.
    let top = (layout.top - 58.0 - height).max(INSET + 140.0);
    let column =
        Node { flex_direction: FlexDirection::Column, row_gap: px(28), ..at(theme::EDGE, top, layout.room, height) };
    let root = commands.spawn((column, Pickable::IGNORE, ChildOf(screen))).id();
    let node = Node { height: px(LOGO.y), align_items: AlignItems::FlexEnd, flex_shrink: 0.0, ..default() };
    let title = commands.spawn((node, Flow::arrive(0, -travel), Pickable::IGNORE, ChildOf(root))).id();
    match app.logo(game).filter(|path| !art.failed(path)) {
        Some(path) => {
            art.get(&path, LOGO_PIXELS, &worker);
            commands.spawn((picture(Some(path), LOGO_PIXELS, Fit::Within(room), Node::default()), ChildOf(title)));
        }
        None => {
            let (words, size) =
                home::fit(&crate::words::name(&game.title), layout.room.min(1100.0), &[(66.0, 1), (48.0, 2)]);
            let words = (theme::text(words, size, 800, Color::NONE), Paint(theme::WHITE));
            commands.spawn((words, ChildOf(title)));
        }
    }
    let row = Node { height: px(40), column_gap: px(36), align_items: AlignItems::Center, ..default() };
    let row = commands.spawn((row, Pickable::IGNORE, ChildOf(root))).id();
    let mut group = Group { id: game.id.clone(), root, parts: vec![title], row, known: vec![] };
    for (order, stat) in facts.into_iter().enumerate() {
        group.known.push(stat.about.clone());
        group.parts.push(fact(&mut commands, row, stat, Flow::arrive(1 + order, -travel)));
    }
    memory.group = Some(group);
}

fn fact(commands: &mut Commands, row: Entity, stat: Stat, flow: Flow) -> Entity {
    let part = commands.spawn((Node::default(), flow, Pickable::IGNORE, ChildOf(row))).id();
    home::number(commands, part, stat);
    part
}

/// What the home screen says too, and who plays it right now.
fn facts(app: &App, friends: &Friends, game: &onlauncher_core::Game) -> Vec<Stat> {
    let mut facts = home::stats(app, game);
    let playing = friends.online().find(|friend| {
        friend.playing.as_ref().is_some_and(|playing| playing.title.eq_ignore_ascii_case(game.original_title()))
    });
    facts.extend(playing.map(|friend| Stat {
        number: None,
        word: crate::words::name(&friend.name.chars().take(16).collect::<String>()),
        about: "is playing".into(),
    }));
    facts
}
