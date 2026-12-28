//! The logo and the facts of the selected game, above the large row.
use super::{Kind, Layout};
use crate::{
    art::Art,
    backdrop::{INSET, Stage},
    friends::Friends,
    parts::{Fit, Flow, at, heading, picture},
    state::App,
    theme,
    views::{
        Screen,
        home::{self, Facts, Stat},
        kit::{Kit, Leaving},
    },
    worker::Worker,
};
use bevy::prelude::*;
use std::path::PathBuf;

const LOGO: Vec2 = Vec2::new(560.0, 104.0);
const LOGO_PIXELS: u32 = 1000;
const TRAVEL: f32 = 64.0;

struct Group {
    id: String,
    root: Entity,
    parts: Vec<Entity>,
    /// Contains the logo or the title.
    name: Entity,
    /// The logo, or else the title.
    named: Result<PathBuf, String>,
    facts: Facts,
}

#[derive(Default)]
pub struct Memory {
    group: Option<Group>,
}

pub fn update(
    app: Res<App>,
    friends: Res<Friends>,
    stage: Res<Stage>,
    layout: Res<Layout>,
    worker: Res<Worker>,
    screens: Query<(Entity, &Screen)>,
    mut art: ResMut<Art>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let open = Screen::of(&app) == Screen::Search && layout.kind == Kind::Row;
    let game = app.game().filter(|_| open);
    let travel = if stage.travel == Vec2::ZERO { Vec2::Y } else { stage.travel } * TRAVEL;
    if let Some(group) = memory.group.take_if(|group| game.is_none_or(|game| game.id != group.id)) {
        for (order, part) in group.parts.iter().enumerate() {
            kit.leave(*part, order, travel);
        }
        kit.commands.entity(group.root).insert(Leaving(1.0));
    }
    let Some(game) = game else { return };
    let facts = facts(&app, &friends, game);
    if let Some(group) = &mut memory.group {
        let new = group.facts.show(&mut kit.commands, facts, |_| Flow::arrive(1, travel * -0.4));
        group.parts.extend(new);
        // A new logo waits until it is loaded.
        let named = named(&app, game, &art);
        if group.named != named && named.as_ref().map_or(true, |path| art.get(path, LOGO_PIXELS, &worker).is_some()) {
            kit.commands.entity(group.name).despawn_related::<Children>();
            name(&mut kit.commands, group.name, &named, layout.room);
            group.named = named;
        }
        return;
    }
    if !app.settled() {
        return;
    }
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
    let height = LOGO.y + 28.0 + 40.0;
    // Above the covers, whatever their position is.
    let top = (layout.top - 58.0 - height).max(INSET + 140.0);
    let column =
        Node { flex_direction: FlexDirection::Column, row_gap: px(28), ..at(theme::EDGE, top, layout.room, height) };
    let root = kit.commands.spawn((column, Pickable::IGNORE, ChildOf(screen))).id();
    let node = Node { height: px(LOGO.y), align_items: AlignItems::FlexEnd, flex_shrink: 0.0, ..default() };
    let title = kit.commands.spawn((node, Flow::arrive(0, -travel), Pickable::IGNORE, ChildOf(root))).id();
    let named = named(&app, game, &art);
    name(&mut kit.commands, title, &named, layout.room);
    let row = Node { height: px(40), column_gap: px(36), align_items: AlignItems::Center, ..default() };
    let row = kit.commands.spawn((row, Pickable::IGNORE, ChildOf(root))).id();
    let mut group = Group { id: game.id.clone(), root, parts: vec![title], name: title, named, facts: Facts::new(row) };
    group.parts.extend(group.facts.show(&mut kit.commands, facts, |order| Flow::arrive(1 + order, -travel)));
    memory.group = Some(group);
}

fn named(app: &App, game: &onlauncher_core::Game, art: &Art) -> Result<PathBuf, String> {
    app.logo(game).filter(|path| !art.failed(path)).ok_or_else(|| game.title.clone())
}

fn name(commands: &mut Commands, around: Entity, named: &Result<PathBuf, String>, room: f32) {
    match named {
        Ok(path) => {
            let room = Vec2::new(LOGO.x.min(room), LOGO.y);
            commands
                .spawn((picture(Some(path.clone()), LOGO_PIXELS, Fit::Within(room), Node::default()), ChildOf(around)));
        }
        Err(title) => {
            let title = heading(&crate::words::name(title), room.min(1100.0), &[(66.0, 1), (48.0, 2)], 1.2);
            commands.spawn((title, ChildOf(around)));
        }
    }
}

/// The same as on the home screen, and the friends who play it right now.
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
