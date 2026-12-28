//! The names of the rows of deals, and the buttons for the search and the filters.
use super::{Layout, Screen};
use crate::{
    backdrop::INSET,
    motion::{Feel, Spring},
    parts::{Icon, Inside, Line, at, label},
    state::{
        Action, App,
        market::{self, Kind, Part},
    },
    theme,
    views::{
        bar::{self, Bar, GAP, HEIGHT, INNER, PROFILE, Word},
        differs, home,
        kit::Kit,
    },
    words::name,
};
use bevy::prelude::*;

const TOP: f32 = INSET + 40.0;
/// Names fade out over this width at an end of the pill where there are more.
const FADE: f32 = 90.0;
/// Below this width the two buttons are only icons.
const WIDE: f32 = 2200.0;

#[derive(Clone, PartialEq)]
struct Shown {
    words: Vec<market::Word>,
    search: Option<String>,
    filters: usize,
    open: bool,
    wishes: bool,
    wide: bool,
}

#[derive(Clone, Copy)]
struct Parts {
    root: Entity,
    /// Cover the ends where there are more names.
    ends: [Entity; 2],
    buttons: [Entity; 2],
}

#[derive(Default)]
pub struct Memory {
    shown: Option<Shown>,
    bar: Bar,
    parts: Option<Parts>,
    focus: Spring,
    /// Hidden while a search is shown, which belongs to none of the names.
    open: Spring,
    lit: [Spring; 2],
}

pub fn update(
    app: Res<App>,
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    sizes: Query<&ComputedNode>,
    inside: Query<(), With<Inside>>,
    mut nodes: Query<&mut Node>,
    mut gradients: Query<&mut BackgroundGradient>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Deals) else { return };
    let market = &app.market;
    if market.words.is_empty() {
        return;
    }
    let shown = Shown {
        words: market.words.clone(),
        search: market.search.as_ref().map(|search| search.term.clone()),
        // There are only a few free games, so they need no filters.
        filters: if market.search.is_none() && market.kind() == Kind::Free { 0 } else { market.filter.count() },
        open: market.panel.is_some(),
        wishes: market.wishes_open(),
        wide: layout.screen.x >= WIDE,
    };
    if differs(&mut memory.shown, shown.clone()) {
        let row = Node { column_gap: px(GAP), ..at(theme::EDGE, TOP, 0.0, HEIGHT) };
        let root = memory.bar.row(&mut kit, screen, row);
        kit.commands.entity(root).insert(ZIndex(1));
        let word = |(index, word): (usize, &market::Word)| Word {
            name: word.name.clone(),
            count: (word.count > 0).then_some(word.count),
            apart: false,
            click: Some(Action::Market(market::Press::Word(index))),
        };
        let words: Vec<_> = shown.words.iter().enumerate().map(word).collect();
        let clip = memory.bar.build(&mut kit.commands, root, &words);
        let ends = ends(&mut kit.commands, clip);
        memory.parts = Some(Parts { root, ends, buttons: buttons(&mut kit.commands, root, &shown) });
    }
    let Some(Parts { root, ends, buttons }) = memory.parts else { return };

    for (index, part) in [Part::Search, Part::Filter].into_iter().enumerate() {
        let here = !app.menu && market.part == part;
        memory.lit[index].follow(here as u8 as f32, Feel::QUICK, dt);
        bar::light(&mut kit, &inside, buttons[index], memory.lit[index].at, theme::MUTED);
    }
    let here = !app.menu && market.part == Part::Bar;
    memory.open.follow((here || market.search.is_none()) as u8 as f32, kit.still.feel(Feel::QUICK), dt);
    memory.focus.follow(here as u8 as f32, Feel::QUICK, dt);

    let taken: f32 = buttons.iter().map(|button| bar::measured(&sizes, *button, layout.unit) + GAP).sum();
    let most = (layout.screen.x - theme::EDGE - home::EDGE - PROFILE - 2.0 * GAP - taken).max(212.0);
    let size = (0.95 + 0.05 * memory.focus.at) * memory.open.at;
    let beyond = memory.bar.draw(&mut kit, &sizes, &mut nodes, layout.unit, market.row, most, size);
    let seen = kit.fades.get(root).map_or(1.0, |fade| fade.0);
    for (side, beyond) in beyond.into_iter().flatten().enumerate() {
        let Ok(mut gradient) = gradients.get_mut(ends[side]) else { continue };
        let dark = |part: f32| ColorStop::auto(theme::PILL.with_alpha(part * seen * (beyond / FADE).clamp(0.0, 1.0)));
        let stops = vec![dark(0.0), dark(0.75), dark(1.0)];
        let wanted = if side == 0 { LinearGradient::to_left(stops) } else { LinearGradient::to_right(stops) }.into();
        if *gradient != wanted {
            *gradient = wanted;
        }
    }
}

fn ends(commands: &mut Commands, clip: Entity) -> [Entity; 2] {
    let round = px(INNER / 2.0);
    [(px(0), auto(), BorderRadius::left(round)), (auto(), px(0), BorderRadius::right(round))].map(
        |(left, right, border_radius)| {
            let node = Node { left, right, border_radius, ..at(0.0, 0.0, FADE, INNER) };
            commands.spawn((node, BackgroundGradient::default(), Pickable::IGNORE, ChildOf(clip))).id()
        },
    )
}

fn buttons(commands: &mut Commands, root: Entity, shown: &Shown) -> [Entity; 2] {
    let mut button = |picture, words: &str, count: usize, press, outlined| {
        let round = words.is_empty() && count == 0;
        let padding = if round { UiRect::ZERO } else { UiRect { left: px(26), right: px(32), ..default() } };
        let button = bar::button(commands, root, picture, words, padding, Action::Market(press));
        if count > 0 {
            commands.entity(button).with_child((label(count.to_string(), 23.0, 700, theme::MUTED), Inside));
        }
        if outlined {
            commands.entity(button).insert(Line(theme::WHITE));
        }
        button
    };
    let search = match &shown.search {
        Some(term) if term.chars().count() > 18 => {
            let short: String = term.chars().take(18).collect();
            name(&format!("{}…", short.trim_end()))
        }
        Some(term) => name(term),
        None if shown.wide => "Search".into(),
        None => String::new(),
    };
    let search = button(Icon::Search, &search, 0, market::Press::Search, shown.search.is_some());
    let filter = if shown.wishes {
        button(Icon::Download, "From Steam", 0, market::Press::Filter, false)
    } else {
        let words = if shown.wide { "Filter" } else { "" };
        let used = shown.open || shown.filters > 0;
        button(Icon::Settings, words, shown.filters, market::Press::Filter, used)
    };
    [search, filter]
}
