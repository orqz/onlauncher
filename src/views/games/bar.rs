//! The filters with their counts, and the buttons that open the search and the other filters.
use super::{Layout, TOP};
use crate::{
    grid::{Filter, Part},
    motion::{Feel, Spring},
    parts::{Icon, Inside, Line, at, centered, label, pill},
    state::{Action, App, Tab},
    theme,
    views::{
        Screen,
        bar::{self, Bar, GAP, HEIGHT, PROFILE, Word},
        differs, home,
        kit::Kit,
    },
};
use bevy::prelude::*;

#[derive(Default)]
pub struct Memory {
    shown: Option<(Vec<Word>, usize)>,
    bar: Bar,
    /// The search, and the other filters.
    buttons: Option<[Entity; 2]>,
    lit: [Spring; 2],
    focus: Spring,
    edge: Spring,
}

pub fn update(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    sizes: Query<&ComputedNode>,
    inside: Query<(), With<Inside>>,
    mut nodes: Query<&mut Node>,
    mut lines: Query<&mut Line>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    // The covers fly back to the home screen without it.
    if app.grid.search.is_some() || app.games.is_empty() || app.tab == Tab::Library {
        memory.bar.leave(&mut kit);
        *memory = default();
        return;
    }
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Search) else { return };
    let words = words(&app);
    if differs(&mut memory.shown, (words.clone(), app.grid.count())) {
        let row = Node { column_gap: px(GAP), ..at(theme::EDGE, TOP, 0.0, HEIGHT) };
        let root = memory.bar.row(&mut kit, screen, row);
        kit.commands.entity(root).insert(ZIndex(1));
        memory.bar.build(&mut kit.commands, root, &words);
        memory.buttons = Some(buttons(&mut kit.commands, root, app.grid.count()));
    }
    let Some(buttons) = memory.buttons else { return };

    let dt = kit.dt();
    let focused = |part| (!app.menu && app.grid.part == part) as u8 as f32;
    memory.focus.follow(focused(Part::Filters), Feel::QUICK, dt);
    memory.edge.follow(app.grid.sift.is_some() as u8 as f32, Feel::QUICK, dt);
    let edge = memory.edge.at.clamp(0.0, 1.0);
    if let Ok(mut line) = lines.get_mut(buttons[1]) {
        line.set_if_neq(Line(theme::PILL_EDGE.mix(&theme::WHITE, edge)));
    }
    let rests = [theme::MUTED, theme::MUTED.mix(&theme::WHITE, edge)];
    for (index, part) in [Part::Search, Part::Sifter].into_iter().enumerate() {
        memory.lit[index].follow(focused(part), Feel::QUICK, dt);
        bar::light(&mut kit, &inside, buttons[index], memory.lit[index].at, rests[index]);
    }

    let chosen = words.iter().position(|word| word.click.is_none() || word.name == app.grid.filter.name());
    let Some(chosen) = chosen else { return };
    // The labels are longer in some languages.
    let taken: f32 = buttons.iter().map(|button| bar::measured(&sizes, *button, layout.unit) + GAP).sum();
    let most = layout.screen.x - theme::EDGE - home::EDGE - PROFILE - taken - GAP;
    memory.bar.draw(&mut kit, &sizes, &mut nodes, layout.unit, chosen, most, 1.0 + 0.05 * memory.focus.at);
}

/// The filters, or in their place the name of an open collection or the number of selected games.
fn words(app: &App) -> Vec<Word> {
    // The name of an open collection has no action.
    let only = |name, count| vec![Word { name, count: Some(count), apart: false, click: None }];
    if let Some(marks) = &app.grid.marks {
        return only("Chosen".into(), marks.games.len());
    }
    if let Some(open) = app.grid.open.and_then(|id| app.config.library.collection(id)) {
        return only(crate::words::name(&open.name), app.grid.shown.len());
    }
    let filters = &app.grid.filters;
    let word = |(index, (filter, count)): (usize, &(Filter, usize))| Word {
        name: filter.name().to_owned(),
        count: Some(*count),
        apart: index > 0 && filters[index - 1].0.kind() != filter.kind(),
        click: (filters.len() > 1).then_some(Action::Filter(index)),
    };
    filters.iter().enumerate().map(word).collect()
}

fn buttons(commands: &mut Commands, root: Entity, count: usize) -> [Entity; 2] {
    let padding = |right| UiRect { left: px(26), right: px(right), ..default() };
    let search = bar::button(commands, root, Icon::Search, "Search", padding(32), Action::Search);
    let right = if count > 0 { 24 } else { 32 };
    let sifter = bar::button(commands, root, Icon::Sift, "Filter", padding(right), Action::View);
    if count > 0 {
        let node = Node { width: px(36), height: px(36), ..centered(default()) };
        // A dark edge, so that it stays visible as a circle while the button is white.
        let edge = BoxShadow::new(theme::DARK.with_alpha(0.3), px(0), px(0), px(1.5), px(0));
        let number = (pill(node, theme::WHITE), edge, Pickable::IGNORE, ChildOf(sifter));
        commands.spawn(number).with_child(label(count.to_string(), 21.0, 700, theme::DARK));
    }
    [search, sifter]
}
