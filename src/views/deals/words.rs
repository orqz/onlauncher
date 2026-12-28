//! The selected deal: the store and discount, its logo, the price, and the button to its store page. Also the message
//! when there are no deals.
use super::{BOTTOM, LEFT, Layout, Look, Screen, counted, saving};
use crate::{
    art::Art,
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring},
    parts::{
        Count, Fade, Fit, Flow, Icon, Paint, at, filling, heading, label, main_button, picture, second_button, tag,
    },
    state::{
        Action, App,
        market::{self, Part, WayOut, gift_button},
    },
    theme::{self, text},
    views::kit::{Kit, Leaving},
    worker::Worker,
};
use bevy::{prelude::*, text::Strikethrough};
use onlauncher_core::{Deal, meta::money};
use std::path::PathBuf;

/// Heights above the bottom of the screen.
const BUTTON: f32 = BOTTOM + 332.0;
const PRICE: f32 = BUTTON + 86.0 + 28.0;
const NAME: f32 = PRICE + 74.0 + 28.0;
/// Largest size of a logo.
const LOGO: Vec2 = Vec2::new(560.0, 190.0);
const LOGO_PIXELS: u32 = 1000;
const BIG: f32 = 62.0;
/// How far parts move when the deal changes.
const TRAVEL: f32 = 64.0;
const COVER: Vec2 = Vec2::new(340.0, 510.0);
const CAPSULE: Vec2 = Vec2::new(520.0, 298.0);

/// Parts that appear and leave together.
struct Group {
    /// Its content. A new group replaces it when this changes.
    about: String,
    root: Entity,
    parts: Vec<Entity>,
}

#[derive(Default)]
struct Place {
    group: Option<Group>,
}

impl Place {
    /// Removes the group unless its content is `about`. True when there is room for a new one. Parts leave one after
    /// the other, starting with the turn `first`.
    fn clear(&mut self, about: &str, travel: Vec2, first: usize, kit: &mut Kit) -> bool {
        if self.group.as_ref().is_some_and(|group| group.about != about)
            && let Some(group) = self.group.take()
        {
            for (order, part) in group.parts.iter().enumerate() {
                kit.leave(*part, first + order, travel);
            }
            kit.commands.entity(group.root).insert(Leaving(1.0));
        }
        self.group.is_none() && !about.is_empty()
    }
}

/// The price that counts from one deal to the next.
struct Meter {
    entity: Entity,
    at: Spring,
    currency: String,
    here: Spring,
}

#[derive(Default)]
pub struct Memory {
    name: Place,
    facts: Place,
    /// Names of the visible scores.
    known: Vec<&'static str>,
    button: Place,
    small: Place,
    meter: Option<Meter>,
    ring: Spring,
    /// The highlight of the second button.
    lit: Spring,
    waited: f32,
}

pub fn update(
    layout: Res<Layout>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    app: Res<App>,
    mut art: ResMut<Art>,
    mut texts: Query<&mut Text>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    let travel = Vec2::new(layout.travel * TRAVEL, 0.0);
    // With covers, all of this is on the covers.
    let away = app.market.covers();
    let deal = app.sale().get(app.deal).filter(|_| !away);
    let about = app.deal_label(app.deal);
    let key = deal.map(|deal| format!("{} {} {}", app.market.row, app.deal, deal.title)).unwrap_or_default();
    memory.waited = if !away && app.market_waits() { memory.waited + dt } else { 0.0 };

    // Loads the logos of the deals next to this one in advance.
    if app.settle > 0.2 {
        for near in [app.deal + 1, app.deal.wrapping_sub(1), app.deal + 2] {
            if let Some(logo) = app.sale().get(near).and_then(|deal| app.deal_art(deal)?.logo.clone()) {
                art.get(&logo, LOGO_PIXELS, &worker);
            }
        }
    }

    // While the row is scrolled fast, text would only flicker, but the price keeps counting.
    let rested = app.settled();
    let name = match (deal, away || app.market_waits()) {
        (Some(deal), _) => Name::of(deal, &app, &mut art, &images, &worker),
        (None, true) if memory.waited > 0.4 => Name::Message("Looking for deals", String::new()),
        (None, true) => Name::Waiting,
        (None, false) => {
            let (title, reason) = app.market_words();
            Name::Message(title, reason)
        }
    };
    let shown = memory.name.group.as_ref().is_some_and(|group| group.about.starts_with(&key) && !key.is_empty());
    // A visible title stays until its logo is ready.
    if !(shown && matches!(name, Name::Waiting)) {
        let words = match &name {
            Name::Waiting => String::new(),
            Name::Title => format!("{key} title"),
            Name::Logo(path, _) => format!("{key} {}", path.display()),
            Name::Message(title, _) => (*title).into(),
        };
        // The logo replaces the title in place.
        let way = if shown { Vec2::ZERO } else { travel };
        if memory.name.clear(&words, way, 0, &mut kit) && rested {
            memory.name.group =
                Some(head(&mut kit.commands, screen, words, name, deal, about.tag.clone(), way, layout.screen.x));
        }
    }

    // These must not overlap the price, so they always come and go on its far side.
    let aside = travel.abs();
    if memory.facts.clear(&key, aside, 0, &mut kit)
        && rested
        && let Some(deal) = deal
    {
        // Waits for the price to become shorter.
        let shrinks = memory.meter.as_ref().is_some_and(|meter| meter.at.at >= 10.0 && deal.price < 10.0);
        memory.known.clear();
        memory.facts.group =
            Some(facts(&mut kit.commands, screen, key.clone(), deal, aside, if shrinks { 7 } else { 2 }));
    }
    // Scores that arrive later appear separately.
    if let (Some(group), Some(deal)) = (&mut memory.facts.group, deal) {
        for (order, (score, unit, about)) in scores(deal).into_iter().enumerate() {
            if group.about == key && !memory.known.contains(&about) {
                let gap = if memory.known.is_empty() { 56.0 } else { 36.0 };
                memory.known.push(about);
                let flow = Flow::arrive(3 + order, aside);
                let part = number(&mut kit.commands, score, unit, about, gap, flow);
                kit.commands.entity(group.root).add_child(part);
                group.parts.push(part);
            }
        }
    }

    let gift = app.gift(app.deal).filter(|_| deal.is_some());
    let way = if away || app.market_waits() { None } else { app.market_way_out() };
    let words = match (gift, deal) {
        (Some(gift), _) => gift_button(gift),
        (None, Some(_)) => "See prices".into(),
        (None, None) => way.map_or("", WayOut::word).into(),
    };
    let alone = deal.is_none() && !words.is_empty();
    let second = match deal {
        Some(_) if gift.is_some() => ("I have it", if about.done { Icon::Check } else { Icon::Add }),
        Some(deal) if app.wish(&deal.title, deal.steam_appid).is_some() => ("On your wishlist", Icon::Check),
        Some(_) => ("Wishlist", Icon::Add),
        None => ("", Icon::Add),
    };
    let both =
        if words.is_empty() { String::new() } else { format!("{words} {}{}", second.0, second.1 == Icon::Check) };
    // The old button stays until the new one covers it, so it never becomes transparent.
    if memory.button.clear(&both, Vec2::ZERO, if words.is_empty() { 0 } else { 9 }, &mut kit) {
        let node =
            Node { width: Val::Auto, column_gap: px(16), align_items: AlignItems::Center, ..above(BUTTON, 86.0) };
        let root = kit.commands.spawn((node, Pickable::IGNORE, ChildOf(screen))).id();
        let icon = match deal {
            Some(_) if gift.is_some() => Icon::Download,
            Some(_) => Icon::Deals,
            None => way.map_or(Icon::Close, super::way_icon),
        };
        let part = (main_button(&words, icon), Click(Action::Accept), Flow::arrive(0, Vec2::ZERO), ChildOf(root));
        let part = kit.commands.spawn(part).id();
        let mut parts = vec![part];
        if !second.0.is_empty() {
            let more = (second_button(second.0, second.1), Click(Action::Market(market::Press::Second)));
            parts.push(kit.commands.spawn((more, Flow::arrive(0, Vec2::ZERO), ChildOf(root))).id());
        }
        memory.button.group = Some(Group { about: both, root, parts });
    }
    let chosen = app.deal_button && !app.menu;
    let games = app.market.part == Part::Games && !app.menu;
    memory.ring.follow((chosen && !app.market.second || alone && games) as u8 as f32, Feel::POP, dt);
    memory.lit.follow((chosen && app.market.second) as u8 as f32, Feel::QUICK, dt);
    if let Some(&more) = memory.button.group.as_ref().and_then(|group| group.parts.get(1)) {
        kit.light_up(more, memory.lit.at.clamp(0.0, 1.0));
        if app.deal_tap && app.market.second {
            kit.tap(more);
        }
    }
    if let Some(&button) = memory.button.group.as_ref().and_then(|group| group.parts.first()) {
        // It is white already, so a ring and its size show the focus.
        let light = memory.ring.at;
        let seen = kit.fades.get(button).map_or(0.0, |fade| fade.0);
        kit.ring(button, light, seen);
        if app.deal_tap && !app.market.second {
            kit.tap(button);
        }
    }

    meter(memory, deal, screen, &mut texts, &mut kit);

    // A picture that is too small to fill the window is shown on its blurred copy.
    let look = deal.map(|deal| Look::of(deal, app.deal_art(deal), app.settle));
    let small = match look {
        Some(Look::Small { picture, cover, sure: true }) if app.settle > 0.14 => Some((picture, cover)),
        _ => None,
    };
    let about = small.as_ref().map(|(path, _)| format!("{key} {}", path.display())).unwrap_or_default();
    if memory.small.clear(&about, travel, 0, &mut kit)
        && let Some((path, cover)) = small
    {
        let size = if cover { COVER } else { CAPSULE };
        // Between the profile and the row, and well to the right of the text.
        let room = Vec2::new(INSET + 134.0, layout.screen.y - BOTTOM - 268.0 - 30.0);
        let height = size.y.min(room.y - room.x);
        let size = size * (height / size.y);
        let left =
            (layout.screen.x * 0.72 - size.x / 2.0).max(LEFT + 720.0).min(layout.screen.x - INSET - 46.0 - size.x);
        let top = room.x + (room.y - room.x - size.y) / 2.0;
        let root = kit.commands.spawn((at(left, top, size.x, size.y), Pickable::IGNORE, ChildOf(screen))).id();
        let node = Node { border_radius: BorderRadius::all(px(28)), ..filling() };
        let shown = picture(Some(path), if cover { 600 } else { 616 }, Fit::Cover(size.x / size.y), node);
        let flow = Flow::arrive(3, if travel == Vec2::ZERO { Vec2::new(0.0, 40.0) } else { -travel });
        let part = kit.commands.spawn((shown, flow, ChildOf(root))).id();
        memory.small.group = Some(Group { about, root, parts: vec![part] });
    }
}

/// The content in place of the logo.
enum Name {
    Waiting,
    Title,
    /// With its size in layout units.
    Logo(PathBuf, Vec2),
    /// In place of a deal: a heading, and the reason.
    Message(&'static str, String),
}

impl Name {
    fn of(deal: &Deal, app: &App, art: &mut Art, images: &Assets<Image>, worker: &Worker) -> Self {
        let known = app.deal_art(deal);
        let late = app.settle > super::PATIENCE;
        let Some(logo) = known.and_then(|known| known.logo.clone()).filter(|logo| !art.failed(logo)) else {
            let hopeless = deal.steam_appid.is_none() || known.is_some();
            return if hopeless || late { Name::Title } else { Name::Waiting };
        };
        let size = art.get(&logo, LOGO_PIXELS, worker).and_then(|image| Some(images.get(&image)?.size_f32()));
        match size.filter(|size| size.min_element() > 0.0) {
            Some(size) => Name::Logo(logo, size * (LOGO / size).min_element()),
            None => Name::Waiting,
        }
    }
}

/// A row at this distance above the bottom of the screen.
fn above(bottom: f32, height: f32) -> Node {
    Node { position_type: PositionType::Absolute, left: px(LEFT), bottom: px(bottom), height: px(height), ..default() }
}

fn head(
    commands: &mut Commands,
    screen: Entity,
    about: String,
    name: Name,
    deal: Option<&Deal>,
    tagged: Option<String>,
    travel: Vec2,
    width: f32,
) -> Group {
    let node = Node {
        height: Val::Auto,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        row_gap: px(30),
        ..above(if deal.is_some() { NAME } else { PRICE + 6.0 }, 0.0)
    };
    let root = commands.spawn((node, Pickable::IGNORE, ChildOf(screen))).id();
    let mut parts = vec![];
    if let Some(deal) = deal {
        let words = match (tagged, saving(deal)) {
            (Some(words), _) => words,
            (None, Some(saving)) => format!("{saving} on {}", deal.store),
            (None, None) => format!("On {}", deal.store),
        };
        let part = (tag(words, 21.0, theme::WHITE, theme::OUTLINE), Flow::arrive(0, -travel), ChildOf(root));
        parts.push(commands.spawn(part).id());
    }
    let room = (width - 2.0 * LEFT).clamp(400.0, 900.0);
    let big = |words: &str| heading(words, room, &[(BIG, 2), (50.0, 3)], 1.04);
    let part = commands
        .spawn((Node { max_width: px(room), ..default() }, Flow::arrive(1, -travel), Pickable::IGNORE, ChildOf(root)))
        .id();
    parts.push(part);
    match name {
        Name::Logo(path, size) => {
            let node = Node { width: px(size.x), height: px(size.y), ..default() };
            commands.spawn((picture(Some(path), LOGO_PIXELS, Fit::Within(size), node), ChildOf(part)));
        }
        Name::Message(title, reason) => {
            commands.entity(part).with_child(big(title));
            if !reason.is_empty() {
                let line = (
                    text(reason, 27.0, 500, Color::NONE),
                    Paint(theme::SOFT),
                    Node { max_width: px(room), ..default() },
                );
                parts.push(commands.spawn((line, Flow::arrive(2, -travel), ChildOf(root))).id());
            }
        }
        Name::Title | Name::Waiting => {
            commands.entity(part).with_child(big(&deal.map_or(String::new(), |deal| crate::words::name(&deal.title))));
        }
    }
    Group { about, root, parts }
}

/// Raises smaller text next to the price, so that all of it is on one baseline.
fn lift(size: f32) -> UiRect {
    px((BIG - size) * 0.25).bottom()
}

fn price_row() -> Node {
    Node { align_items: AlignItems::FlexEnd, ..above(PRICE, 74.0) }
}

/// The text to the right of the price.
fn facts(commands: &mut Commands, screen: Entity, about: String, deal: &Deal, travel: Vec2, first: usize) -> Group {
    let root = commands.spawn((price_row(), Pickable::IGNORE, ChildOf(screen))).id();
    // Reserves the space for the final price.
    commands.spawn((label(money(deal.price, &deal.currency), BIG, 800, Color::NONE), ChildOf(root)));
    let before = (deal.savings_percent > 0).then(|| money(deal.normal_price, &deal.currency));
    let extra = [
        before.map(|before| (before, 30.0, 600, theme::WHITE.with_alpha(0.68), true)),
        deal.us_only.then(|| ("US price".to_owned(), 23.0, 600, theme::SOFT, false)),
    ];
    let mut parts = vec![];
    for (words, size, weight, color, struck) in extra.into_iter().flatten() {
        let node = Node { margin: UiRect { left: px(20), ..lift(size) }, flex_shrink: 0.0, ..default() };
        let part =
            commands.spawn((node, Flow::arrive(first + parts.len(), travel), Pickable::IGNORE, ChildOf(root))).id();
        let mut words = commands.spawn((label(words, size, weight, color), ChildOf(part)));
        if struck {
            words.insert(Strikethrough);
        }
        parts.push(part);
    }
    Group { about, root, parts }
}

fn scores(deal: &Deal) -> Vec<(u32, &'static str, &'static str)> {
    let critics = deal.metacritic.map(|score| (score, "", "Metacritic"));
    let players = deal.steam_positive.map(|share| (share, "%", "on Steam"));
    critics.into_iter().chain(players).collect()
}

fn number(commands: &mut Commands, to: u32, unit: &'static str, about: &str, gap: f32, flow: Flow) -> Entity {
    let node = Node {
        margin: px(gap).left(),
        column_gap: px(9),
        align_items: AlignItems::FlexEnd,
        flex_shrink: 0.0,
        ..default()
    };
    let ink = theme::WHITE.with_alpha(0.8);
    let place = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), ..default() };
    let row = commands.spawn((node, flow, Pickable::IGNORE)).id();
    commands.entity(row).with_children(|row| {
        // The invisible final number reserves the space, so its neighbour does not move while it counts.
        row.spawn((Node { margin: lift(32.0), ..default() }, Pickable::IGNORE)).with_children(|space| {
            space.spawn(label(format!("{to}{unit}"), 32.0, 700, Color::NONE));
            space.spawn((label("", 32.0, 700, ink), Count::new(to, unit), place));
        });
        row.spawn((label(about, 23.0, 500, ink), Node { margin: lift(23.0), ..default() }));
    });
    row
}

fn meter(memory: &mut Memory, deal: Option<&Deal>, screen: Entity, texts: &mut Query<&mut Text>, kit: &mut Kit) {
    let dt = kit.dt();
    let meter = memory.meter.get_or_insert_with(|| {
        let root = kit.commands.spawn((price_row(), Pickable::IGNORE, ChildOf(screen))).id();
        let entity = kit.commands.spawn((label("", BIG, 800, theme::WHITE), Fade(0.0), ChildOf(root))).id();
        Meter { entity, at: Spring::default(), currency: String::new(), here: default() }
    });
    meter.here.follow(deal.is_some() as u8 as f32, if deal.is_some() { Feel::NORMAL } else { Feel::GONE }, dt);
    kit.fade(meter.entity, meter.here.at);
    let Some(deal) = deal else { return };
    if meter.currency != deal.currency {
        // Counting between two currencies makes no sense.
        meter.currency.clone_from(&deal.currency);
        meter.at = Spring::rest(deal.price * 0.4);
    }
    meter.at.follow(deal.price, kit.still.feel(Feel::from(12.0)), dt);
    if let Ok(mut text) = texts.get_mut(meter.entity) {
        text.set_if_neq(Text(counted(meter.at.at, deal.price, &deal.currency)));
    }
}
