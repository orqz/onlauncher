//! The grid of covers: search results, filtered games, and the wishlist. Also the message when there are none.
use super::{LEFT, Layout, Screen, panel, way_icon};
use crate::{
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, snap},
    parts::{
        Covered, Cut, Fade, Fit, Flow, Paint, Picture, Pose, Press, at, filling, fit, label, main_button,
        outlined_button, picture, plate,
    },
    state::{
        Action, App,
        market::{Kind, Label, Part, Press as Button, WayOut, price_words},
    },
    theme::{self, text},
    views::{differs, kit::Kit},
};
use bevy::{prelude::*, text::LineHeight};
use onlauncher_core::Deal;
use std::path::PathBuf;

/// Height for the price below a cover.
const WORDS: f32 = 104.0;
/// Width of the plate around the selected one.
const RIM: f32 = 12.0;
const SIZE: Vec2 = Vec2::new(320.0, 480.0);
const GAP: f32 = 46.0;
/// Top of the line above the covers, and top of the covers.
const HEAD: f32 = INSET + 152.0;
const TOP: f32 = INSET + 236.0;
/// Next to the filters the covers start at the same height as those.
const BESIDE: f32 = panel::TOP + 12.0;
const SMALL_GAP: f32 = 24.0;
/// The share of a cover's height that a wide picture takes.
const WIDE: f32 = 0.52;
/// The largest width of a cover in memory.
const PIXELS: u32 = 600;
const BATCH: usize = 2;
/// Height of the line below the last covers.
const FOOT: f32 = 110.0;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Plan {
    left: f32,
    top: f32,
    size: Vec2,
    gap: f32,
    columns: usize,
    panel: bool,
}

impl Plan {
    fn new(screen: Vec2, panel: bool) -> Self {
        // As far from the right edge as from the left, which also leaves room for the friends.
        let end = screen.x - LEFT;
        if panel {
            let left = LEFT + panel::WIDTH + 36.0;
            let columns = if screen.x >= 2200.0 { 5 } else { 3 };
            let wide = ((end - left + SMALL_GAP) / columns as f32 - SMALL_GAP).min(276.0);
            return Self { left, top: BESIDE, size: Vec2::new(wide, wide * 1.5), gap: SMALL_GAP, columns, panel };
        }
        let columns = (((end - LEFT + GAP) / (SIZE.x + GAP)) as usize).max(1);
        Self { left: LEFT, top: TOP, size: SIZE, gap: GAP, columns, panel }
    }

    fn pitch(&self) -> Vec2 {
        self.size + Vec2::new(self.gap, WORDS + self.gap.min(30.0))
    }

    /// Relative to the first cover.
    fn place(&self, index: usize) -> Vec2 {
        Vec2::new((index % self.columns) as f32, (index / self.columns) as f32) * self.pitch()
    }
}

struct Card {
    index: usize,
    deal: String,
    label: Label,
    light: Entity,
    top: Entity,
    /// Its cover, and the wide picture for a game without one.
    pictures: [Entity; 2],
    seen: Spring,
    wait: f32,
}

struct Parts {
    root: Entity,
    light: Entity,
    plate: Entity,
    top: Entity,
}

/// The line above the covers, and its content.
struct Head {
    root: Entity,
    title: String,
    about: String,
}

#[derive(Default)]
pub struct Memory {
    plan: Option<Plan>,
    size: Vec2,
    parts: Option<Parts>,
    cards: Vec<Card>,
    x: Spring,
    y: Spring,
    scroll: Spring,
    here: Spring,
    head: Option<Head>,
    /// Below the last covers: the text, and the label of its button.
    foot: Option<((String, &'static str), Entity)>,
    said: Option<((String, String, Option<WayOut>), bool)>,
    message: Option<Entity>,
    waited: f32,
}

fn key(deal: &Deal) -> String {
    format!("{} {} {}", deal.title, deal.store, deal.price)
}

/// The cover, or else the wide picture once it is known that there is no cover.
fn cover(app: &App, deal: &Deal) -> [Option<PathBuf>; 2] {
    let known = app.deal_art(deal);
    match known.and_then(|known| known.cover.clone()) {
        Some(tall) => [Some(tall), None],
        None => [None, deal.image.clone().filter(|_| known.is_some() || deal.steam_appid.is_none())],
    }
}

pub fn update(
    layout: Res<Layout>,
    screens: Query<(Entity, &Screen)>,
    mut app: ResMut<App>,
    mut pictures: Query<&mut Picture>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let app = app.bypass_change_detection();
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    let plan = Plan::new(layout.screen, app.market.panel.is_some());
    app.market.columns = plan.columns;
    let app = &*app;

    let count = if app.market.covers() { app.sale().len() } else { 0 };
    message(app, plan, count, screen, memory, &mut kit);
    head(app, plan, count, screen, layout.screen.x, memory, &mut kit.commands);

    if (memory.plan != Some(plan) || memory.size != layout.screen || count == 0)
        && let Some(parts) = memory.parts.take()
    {
        memory.cards.clear();
        memory.foot = None;
        kit.commands.entity(parts.root).despawn();
    }
    if count == 0 {
        return;
    }
    let target = plan.place(app.deal);
    let fresh = memory.parts.is_none();
    if fresh {
        (memory.plan, memory.size) = (Some(plan), layout.screen);
        // Clipped above the covers, where the plate still has room, and at the window.
        let clip = Vec2::new(INSET, plan.top - 2.0 * RIM);
        let node = at(clip.x, clip.y, layout.screen.x - 2.0 * INSET, layout.screen.y - clip.y - INSET);
        let root =
            kit.commands.spawn((Node { overflow: Overflow::clip(), ..node }, Pickable::IGNORE, ChildOf(screen))).id();
        let start = Vec2::new(plan.left, plan.top) - clip;
        let layer = || at(start.x, start.y, 1.0, 1.0);
        let light = kit.commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
        let node = at(start.x - RIM, start.y - RIM, plan.size.x + 2.0 * RIM, plan.size.y + RIM + WORDS);
        let plate = kit.commands.spawn((plate(node, 36.0), Fade(0.0), ChildOf(root))).id();
        let top = kit.commands.spawn((layer(), Pickable::IGNORE, ChildOf(root))).id();
        memory.parts = Some(Parts { root, light, plate, top });
        (memory.x, memory.y) = (Spring::rest(target.x), Spring::rest(target.y));
        memory.here = Spring::rest(0.0);
    }
    let Some(parts) = &memory.parts else { return };

    // The line in focus is the first one, until the end.
    let room = layout.screen.y - plan.top - INSET - 24.0;
    let lines = count.div_ceil(plan.columns) as f32;
    let foot = app.market.end();
    let below = if foot.is_some() { FOOT } else { 0.0 };
    let end = (lines * plan.pitch().y - (plan.pitch().y - plan.size.y - WORDS) + below - room).max(0.0);
    let scroll = target.y.min(end);
    if fresh {
        memory.scroll = Spring::rest(scroll);
    }
    let feel = kit.still.feel(Feel::QUICK);
    memory.x.follow(target.x, feel, dt);
    memory.y.follow(target.y, feel, dt);
    memory.scroll.follow(scroll, kit.still.feel(Feel::from(17.0)), dt);
    let up = snap(memory.scroll.at, layout.unit);

    let first = (up / plan.pitch().y).floor().max(0.0) as usize * plan.columns;
    let last = (((up + room) / plan.pitch().y).ceil().max(0.0) as usize + 1) * plan.columns;
    let near = first..last.min(count);
    memory.cards.retain(|card| {
        let stays = near.contains(&card.index)
            && key(&app.sale()[card.index]) == card.deal
            && app.deal_label(card.index) == card.label;
        if !stays {
            kit.commands.entity(card.light).despawn();
            kit.commands.entity(card.top).despawn();
        }
        stays
    });
    let missing: Vec<usize> =
        near.filter(|index| !memory.cards.iter().any(|card| card.index == *index)).take(BATCH).collect();
    for index in missing {
        let mut card = card(&mut kit.commands, parts, &plan, &app.sale()[index], app.deal_label(index), index);
        card.wait = (index % plan.columns) as f32 * 0.025;
        memory.cards.push(card);
    }

    // Only while it is visible.
    let foot = foot.filter(|_| lines * plan.pitch().y - up < room + FOOT);
    if memory.foot.as_ref().map(|(said, _)| said) != foot.as_ref() {
        if let Some((_, old)) = memory.foot.take() {
            kit.commands.entity(old).despawn();
        }
        memory.foot = foot.map(|said| {
            let line = self::foot(&mut kit.commands, parts.top, &said, layout.screen.x - plan.left - LEFT);
            (said, line)
        });
    }
    if let Some((_, line)) = &memory.foot {
        kit.put(*line, Vec2::new(0.0, lines * plan.pitch().y - up), Vec2::ONE);
    }

    let mut give = 1.0;
    for card in &mut memory.cards {
        card.wait -= dt;
        if card.wait <= 0.0 {
            card.seen.follow(1.0, Feel::NORMAL, dt);
        }
        let selected = card.index == app.deal;
        if selected && app.deal_tap {
            kit.tap(card.top);
        }
        let press = kit.press(card.top);
        if selected {
            give = press;
        }
        let rise = if kit.still.0 { 0.0 } else { 40.0 * (1.0 - card.seen.at) };
        let place = plan.place(card.index) + Vec2::new(0.0, rise - up);
        kit.put(card.light, place, Vec2::splat(press));
        kit.put(card.top, place, Vec2::ONE);
        kit.fade(card.light, card.seen.at);
        kit.fade(card.top, card.seen.at);
        for (picture, path) in card.pictures.into_iter().zip(cover(app, &app.sale()[card.index])) {
            if let Ok(mut shown) = pictures.get_mut(picture)
                && shown.path() != path.as_ref()
            {
                shown.set(path);
            }
        }
    }
    let here = app.market.part == Part::Games && !app.menu;
    memory.here.follow(here as u8 as f32, Feel::QUICK, dt);
    let place = Vec2::new(snap(memory.x.at, layout.unit), snap(memory.y.at, layout.unit) - up);
    // The plate darkens what it covers, so it has to be gone and not only transparent.
    kit.put(parts.plate, place, Vec2::splat(give * memory.here.at.max(0.0)));
    kit.fade(parts.plate, memory.here.at);
}

/// The text below the last game, with a button if there is something to press.
fn foot(commands: &mut Commands, parent: Entity, (words, way): &(String, &'static str), width: f32) -> Entity {
    let node = Node { column_gap: px(28), align_items: AlignItems::Center, ..at(6.0, 0.0, width, 64.0) };
    let line = commands.spawn((node, Pickable::IGNORE, ChildOf(parent))).id();
    commands.entity(line).with_children(|line| {
        line.spawn(label(words.as_str(), 25.0, 600, theme::SOFT));
        if !way.is_empty() {
            let node = Node {
                height: px(56),
                padding: px(28).horizontal(),
                border_radius: BorderRadius::MAX,
                flex_shrink: 0.0,
                ..default()
            };
            line.spawn((outlined_button(way, node), Click(Action::Market(Button::More))));
        }
    });
    line
}

fn card(commands: &mut Commands, parts: &Parts, plan: &Plan, deal: &Deal, label: Label, index: usize) -> Card {
    let whole = || at(0.0, 0.0, plan.size.x, plan.size.y + WORDS);
    let light = commands
        .spawn((whole(), Pose::default(), Fade(0.0), Pickable::IGNORE, ChildOf(parts.light)))
        .with_children(|card| words(card, plan, deal, &label, false))
        .id();
    let top =
        commands.spawn((whole(), Press::default(), Fade(0.0), Click(Action::Pick(index)), ChildOf(parts.top))).id();
    let round = || BorderRadius::all(px(28));
    let node = Node {
        border_radius: round(),
        padding: px(26).all(),
        align_items: AlignItems::FlexEnd,
        ..at(0.0, 0.0, plan.size.x, plan.size.y)
    };
    let tint = theme::tint(&deal.title).mix(&theme::DARK, 0.45);
    let (name, size) = fit(&crate::words::name(&deal.title), plan.size.x - 52.0, &[(34.0, 3), (26.0, 4)]);
    let title = (text(name, size, 700, Color::NONE), LineHeight::RelativeToFont(1.1), Paint(theme::WHITE));
    let frame = commands
        .spawn((node, BackgroundColor(Color::NONE), Paint(tint), Pickable::IGNORE, ChildOf(top)))
        .with_child(title)
        .id();
    let node = Node { border_radius: round(), left: px(0), top: px(0), ..filling() };
    let tall =
        commands.spawn((picture(None, PIXELS, Fit::Cover(plan.size.x / plan.size.y), node), ChildOf(frame))).id();
    // A wide picture is shown above the name. Over the whole cover only a blurred part of it would be visible.
    let high = plan.size.y * WIDE;
    let node = Node { border_radius: BorderRadius::top(px(28)), ..at(0.0, 0.0, plan.size.x, high) };
    let wide = commands.spawn((picture(None, PIXELS, Fit::Cover(plan.size.x / high), node), ChildOf(frame))).id();
    commands
        .spawn((Node { overflow: Overflow::clip(), ..filling() }, Covered(parts.plate), Pickable::IGNORE, ChildOf(top)))
        .with_children(|card| words(card, plan, deal, &label, true));
    Card { index, deal: key(deal), label, light, top, pictures: [tall, wide], seen: Spring::rest(0.0), wait: 0.0 }
}

/// The price and the discount, once for the art and once for the plate.
fn words(card: &mut ChildSpawnerCommands, plan: &Plan, deal: &Deal, about: &Label, dark: bool) {
    let ink = if dark { theme::DARK } else { theme::WHITE };
    let price = price_words(deal, about);
    let (note, good) = match &about.note {
        note if !note.is_empty() => (note.clone(), about.good),
        // A price from another country must be marked as such.
        _ if deal.us_only && about.price.is_none() => match deal.about {
            Some(_) => (format!("{} in the US", deal.now()), false),
            None => ("US price".into(), false),
        },
        _ if deal.savings_percent > 0 && about.price.is_none() => (format!("−{}%", deal.savings_percent), true),
        _ => (String::new(), false),
    };
    let color = if dark {
        theme::DARK
    } else if good {
        theme::GREEN
    } else {
        theme::SOFT
    };
    let line = |top: f32, height: f32| Node {
        overflow: Overflow::clip_x(),
        ..at(6.0, plan.size.y + top, plan.size.x - 12.0, height)
    };
    card.spawn((line(12.0, 40.0), Pickable::IGNORE))
        .with_child((label(price.as_str(), 28.0, 700, ink), Cut::new(price)));
    card.spawn((line(52.0, 30.0), Pickable::IGNORE))
        .with_child((label(note.as_str(), 21.0, 600, color), Cut::new(note)));
}

/// The title of the list, and the number of games.
fn head(app: &App, plan: Plan, count: usize, screen: Entity, width: f32, memory: &mut Memory, commands: &mut Commands) {
    let (title, about) = match app.sale().get(app.deal).filter(|_| count > 0 && !plan.panel) {
        None => (String::new(), String::new()),
        Some(deal) => {
            let about = match (&app.market.search, app.totals().filter(|_| app.market.wishes_open())) {
                (Some(search), _) => {
                    let filtered = if app.market.filter.count() > 0 { " that fit your filters" } else { "" };
                    format!("{} for “{}”{filtered}", crate::words::games(count), crate::words::name(&search.term))
                }
                (None, Some(sum)) => {
                    let which = if sum.without == 0 {
                        "all of them".into()
                    } else {
                        format!("the {} with a price", count - sum.without.min(count))
                    };
                    let lowest = if sum.now == sum.lowest {
                        String::new()
                    } else {
                        format!(", {} at the lowest onlauncher has seen", sum.lowest)
                    };
                    format!("{} for {which}{lowest}", sum.now)
                }
                (None, None) if app.market.kind() == Kind::Store => {
                    app.market.total().map_or_else(String::new, |total| format!("{total} games"))
                }
                (None, None) => String::new(),
            };
            (deal.title.clone(), about)
        }
    };
    if memory.head.as_ref().is_some_and(|head| head.title == title && head.about == about) {
        return;
    }
    if let Some(old) = memory.head.take() {
        commands.entity(old.root).despawn();
    }
    if title.is_empty() {
        return;
    }
    let wide = width - 2.0 * LEFT;
    let node = Node {
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        ..at(LEFT, HEAD, wide, 56.0)
    };
    let (words, size) = fit(&crate::words::name(&title), wide * 0.5, &[(40.0, 1), (32.0, 1), (26.0, 1)]);
    let root = commands.spawn((node, Pickable::IGNORE, ChildOf(screen))).id();
    commands.entity(root).with_children(|line| {
        line.spawn(label(words, size, 800, theme::WHITE));
        line.spawn(label(about.as_str(), 23.0, 600, theme::WHITE.with_alpha(0.85)));
    });
    memory.head = Some(Head { root, title, about });
}

/// The message in place of covers.
fn message(app: &App, plan: Plan, count: usize, screen: Entity, memory: &mut Memory, kit: &mut Kit) {
    let waits = app.market.covers() && app.market_waits();
    memory.waited = if waits { memory.waited + kit.dt() } else { 0.0 };
    let now = match () {
        _ if !app.market.covers() || count > 0 => Default::default(),
        _ if waits && memory.waited < 0.3 => Default::default(),
        _ if waits => (
            if app.market.search.is_some() { "Looking in all stores" } else { "Looking in the store" }.to_owned(),
            String::new(),
            None,
        ),
        _ => {
            let (title, reason) = app.market_words();
            // The panel next to it has a button for that already.
            (title.to_owned(), reason, if plan.panel { None } else { app.market_way_out() })
        }
    };
    // Next to the panel it has another position.
    if !differs(&mut memory.said, (now.clone(), plan.panel && !now.0.is_empty())) {
        return;
    }
    if let Some(old) = memory.message.take() {
        kit.leave(old, 0, Vec2::new(0.0, -30.0));
    }
    let (title, reason, way) = now;
    if title.is_empty() {
        return;
    }
    let node = Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        row_gap: px(20),
        height: Val::Auto,
        ..at(plan.left, if plan.panel { 420.0 } else { 380.0 }, 900.0, 0.0)
    };
    let root =
        kit.commands.spawn((node, Flow::arrive(1, Vec2::new(0.0, 40.0)), Pickable::IGNORE, ChildOf(screen))).id();
    kit.commands.entity(root).with_children(|column| {
        column.spawn(label(title, 50.0, 800, theme::WHITE));
        if !reason.is_empty() {
            let node = Node { max_width: px(if plan.panel { 700.0 } else { 900.0 }), ..default() };
            column.spawn((text(reason, 27.0, 500, Color::NONE), Paint(theme::SOFT), node));
        }
        if let Some(way) = way {
            column.spawn((main_button(way.word(), way_icon(way)), Click(Action::Accept)));
        }
    });
    memory.message = Some(root);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_fit_between_the_edges() {
        for width in [1500.0, 1728.0, 1920.0, 2580.0] {
            for panel in [false, true] {
                let plan = Plan::new(Vec2::new(width, 1080.0), panel);
                let last = plan.left + plan.place(plan.columns - 1).x + plan.size.x;
                assert!(last <= width - LEFT + 0.1 && plan.size.x > 100.0, "{plan:?} ends at {last}");
            }
        }
        let plan = Plan::new(Vec2::new(2580.0, 1080.0), false);
        assert_eq!((plan.columns, plan.place(6).x), (6, 0.0));
    }
}
