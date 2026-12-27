//! The selected deal: what is saved where, its logo, the price, and the button to its store page.
//! Also what is said when there are no deals.
use super::{BOTTOM, LEFT, Layout, Look, Screen, saving};
use crate::words::say;
use crate::{
    art::Art,
    backdrop::INSET,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{
        Count, Fade, Fit, Flow, Icon, Paint, Pose, Press, at, filling, label, light_up, main_button, picture,
        second_button, tag,
    },
    state::{
        Action, App,
        market::{self, Part, gift_button},
    },
    theme::{self, text},
    views::home::words::fit,
    worker::Worker,
};
use bevy::{
    prelude::*,
    text::{LineHeight, Strikethrough},
};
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
/// How far parts travel when the deal changes.
const TRAVEL: f32 = 64.0;
const COVER: Vec2 = Vec2::new(340.0, 510.0);
const CAPSULE: Vec2 = Vec2::new(520.0, 298.0);

/// Parts that come and go together.
struct Group {
    /// What it shows. A new group takes its place when this changes.
    about: String,
    root: Entity,
    parts: Vec<Entity>,
}

#[derive(Default)]
struct Place {
    group: Option<Group>,
    old: Vec<(Entity, f32)>,
}

impl Place {
    /// Sends the group away unless it is about this. True when there is room for a new one.
    /// Parts leave one after the other, starting with the turn `first`.
    fn clear(&mut self, about: &str, travel: Vec2, first: usize, flows: &mut Query<&mut Flow>) -> bool {
        if self.group.as_ref().is_some_and(|group| group.about != about)
            && let Some(group) = self.group.take()
        {
            for (order, part) in group.parts.iter().enumerate() {
                if let Ok(mut flow) = flows.get_mut(*part) {
                    flow.leave(first + order, travel);
                }
            }
            self.old.push((group.root, 1.0));
        }
        self.group.is_none() && !about.is_empty()
    }

    fn tidy(&mut self, dt: f32, commands: &mut Commands) {
        self.old.retain_mut(|(root, left)| {
            *left -= dt;
            if *left <= 0.0 {
                commands.entity(*root).despawn();
            }
            *left > 0.0
        });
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
    /// Names of the scores that are shown.
    known: Vec<&'static str>,
    button: Place,
    small: Place,
    meter: Option<Meter>,
    ring: Spring,
    /// How lit the second button is.
    lit: Spring,
    waited: f32,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<Layout>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    app: Res<App>,
    mut art: ResMut<Art>,
    mut flows: Query<&mut Flow>,
    mut fades: Query<&mut Fade>,
    mut buttons: Query<(&mut Pose, &mut Outline)>,
    mut presses: Query<&mut Press>,
    (mut paints, children): (Query<&mut Paint>, Query<&Children>),
    mut texts: Query<&mut Text>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Deals) else { return };
    for place in [&mut memory.name, &mut memory.facts, &mut memory.button, &mut memory.small] {
        place.tidy(dt, &mut commands);
    }
    let travel = Vec2::new(layout.travel * TRAVEL, 0.0);
    // Covers say everything themselves.
    let away = app.market.covers();
    let deal = app.sale().get(app.deal).filter(|_| !away);
    let about = app.deal_label(app.deal);
    let key = deal.map(|deal| format!("{} {} {}", app.market.row, app.deal, deal.title)).unwrap_or_default();
    memory.waited = if !away && app.market_waits() { memory.waited + dt } else { 0.0 };

    // Logos of the deals next to this one, so that they are there in time.
    if app.settle > 0.2 {
        for near in [app.deal + 1, app.deal.wrapping_sub(1), app.deal + 2] {
            if let Some(logo) = app.sale().get(near).and_then(|deal| app.deal_art(deal)?.logo.clone()) {
                art.get(&logo, LOGO_PIXELS, &worker);
            }
        }
    }

    // While the row runs, words would only flicker, but the price counts along.
    let rested = app.settle > 0.07;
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
    // A title that is there already stays until its logo is ready.
    if !(shown && matches!(name, Name::Waiting)) {
        let words = match &name {
            Name::Waiting => String::new(),
            Name::Title => format!("{key} title"),
            Name::Logo(path, _) => format!("{key} {}", path.display()),
            Name::Message(title, _) => (*title).into(),
        };
        // The logo takes the place of the title without going anywhere.
        let way = if shown { Vec2::ZERO } else { travel };
        if memory.name.clear(&words, way, 0, &mut flows) && rested {
            memory.name.group =
                Some(head(&mut commands, screen, words, name, deal, about.tag.clone(), way, layout.screen.x));
        }
    }

    // These stay clear of the price, so they always come and go on its far side.
    let aside = travel.abs();
    if memory.facts.clear(&key, aside, 0, &mut flows)
        && rested
        && let Some(deal) = deal
    {
        // Leaves the price room to become shorter.
        let shrinks = memory.meter.as_ref().is_some_and(|meter| meter.at.at >= 10.0 && deal.price < 10.0);
        memory.known.clear();
        memory.facts.group = Some(facts(&mut commands, screen, key.clone(), deal, aside, if shrinks { 7 } else { 2 }));
    }
    // Scores that were looked up in the meantime come in on their own.
    if let (Some(group), Some(deal)) = (&mut memory.facts.group, deal) {
        for (order, (score, unit, about)) in scores(deal).into_iter().enumerate() {
            if group.about == key && !memory.known.contains(&about) {
                let gap = if memory.known.is_empty() { 56.0 } else { 36.0 };
                memory.known.push(about);
                let flow = Flow::arrive(3 + order, aside);
                let part = number(&mut commands, score, unit, about, gap, flow);
                commands.entity(group.root).add_child(part);
                group.parts.push(part);
            }
        }
    }

    let gift = app.gift(app.deal).filter(|_| deal.is_some());
    let words = match (gift, deal) {
        (Some(gift), _) => gift_button(gift),
        (None, Some(_)) => "See prices".into(),
        (None, None) if away || app.market_waits() => String::new(),
        (None, None) => app.market_way_out().into(),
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
    // The old button stays until the new one covers it, so it never turns see-through.
    if memory.button.clear(&both, Vec2::ZERO, if words.is_empty() { 0 } else { 9 }, &mut flows) {
        let ring = Outline { width: px(3), offset: px(5), color: Color::NONE };
        let node =
            Node { width: Val::Auto, column_gap: px(16), align_items: AlignItems::Center, ..above(BUTTON, 86.0) };
        let root = commands.spawn((node, Pickable::IGNORE, ChildOf(screen))).id();
        let icon = match words.as_str() {
            "Try again" => Icon::Again,
            "Clear filters" => Icon::Close,
            _ if gift.is_some() => Icon::Download,
            _ => Icon::Deals,
        };
        let part = (main_button(&words, icon), ring, Click(Action::Accept), Flow::arrive(0, Vec2::ZERO), ChildOf(root));
        let part = commands.spawn(part).id();
        let mut parts = vec![part];
        if !second.0.is_empty() {
            let more = (second_button(second.0, second.1), Click(Action::Market(market::Press::Second)));
            parts.push(commands.spawn((more, Flow::arrive(0, Vec2::ZERO), ChildOf(root))).id());
        }
        memory.button.group = Some(Group { about: both, root, parts });
    }
    let chosen = app.deal_button && !app.menu;
    let games = app.market.part == Part::Games && !app.menu;
    memory.ring.follow((chosen && !app.market.second || alone && games) as u8 as f32, Feel::POP, dt);
    memory.lit.follow((chosen && app.market.second) as u8 as f32, Feel::QUICK, dt);
    if let Some(&more) = memory.button.group.as_ref().and_then(|group| group.parts.get(1)) {
        light_up(more, memory.lit.at.clamp(0.0, 1.0), &mut paints, &children);
        if app.deal_tap
            && app.market.second
            && let Ok(mut press) = presses.get_mut(more)
        {
            press.tap();
        }
    }
    if let Some(&button) = memory.button.group.as_ref().and_then(|group| group.parts.first()) {
        // It is white already, so a ring and some size show that it is in focus.
        let light = memory.ring.at;
        let seen = fades.get(button).map_or(0.0, |fade| fade.0);
        if let Ok((mut pose, mut outline)) = buttons.get_mut(button) {
            let wanted = Pose { scale: Vec2::splat(1.0 + 0.04 * light), ..*pose };
            pose.set_if_neq(wanted);
            let color = theme::WHITE.with_alpha((light * seen).clamp(0.0, 1.0));
            if outline.color != color {
                outline.color = color;
            }
        }
        if app.deal_tap
            && !app.market.second
            && let Ok(mut press) = presses.get_mut(button)
        {
            press.tap();
        }
    }

    meter(memory, deal, *still, dt, screen, &mut texts, &mut fades, &mut commands);

    // A picture that is too small to fill the window floats on its blurred copy.
    let look = deal.map(|deal| Look::of(deal, app.deal_art(deal), app.settle));
    let small = match look {
        Some(Look::Small { picture, cover, sure: true }) if app.settle > 0.14 => Some((picture, cover)),
        _ => None,
    };
    let about = small.as_ref().map(|(path, _)| format!("{key} {}", path.display())).unwrap_or_default();
    if memory.small.clear(&about, travel, 0, &mut flows)
        && let Some((path, cover)) = small
    {
        let size = if cover { COVER } else { CAPSULE };
        // Between the profile and the row, and well to the right of the words.
        let room = Vec2::new(INSET + 134.0, layout.screen.y - BOTTOM - 268.0 - 30.0);
        let height = size.y.min(room.y - room.x);
        let size = size * (height / size.y);
        let left =
            (layout.screen.x * 0.72 - size.x / 2.0).max(LEFT + 720.0).min(layout.screen.x - INSET - 46.0 - size.x);
        let top = room.x + (room.y - room.x - size.y) / 2.0;
        let root = commands.spawn((at(left, top, size.x, size.y), Pickable::IGNORE, ChildOf(screen))).id();
        let node = Node { border_radius: BorderRadius::all(px(28)), ..filling() };
        let shown = picture(Some(path), if cover { 600 } else { 616 }, Fit::Cover(size.x / size.y), node);
        let flow = Flow::arrive(3, if travel == Vec2::ZERO { Vec2::new(0.0, 40.0) } else { -travel });
        let part = commands.spawn((shown, flow, ChildOf(root))).id();
        memory.small.group = Some(Group { about, root, parts: vec![part] });
    }
}

/// What stands where the logo goes.
enum Name {
    Waiting,
    Title,
    /// With its size in layout units.
    Logo(PathBuf, Vec2),
    /// In place of a deal: a few words, and the reason.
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

/// A row that sits so far above the bottom of the screen.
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
    let big = |words: &str| {
        let (words, size) = fit(words, room, &[(BIG, 2), (50.0, 3)]);
        (text(words, size, 800, Color::NONE), LineHeight::RelativeToFont(1.04), Paint(theme::WHITE))
    };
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

/// Lifts smaller words next to the price, so that all of them stand on one line.
fn lift(size: f32) -> UiRect {
    px((BIG - size) * 0.25).bottom()
}

fn price_row() -> Node {
    Node { align_items: AlignItems::FlexEnd, ..above(PRICE, 74.0) }
}

/// What stands to the right of the price.
fn facts(commands: &mut Commands, screen: Entity, about: String, deal: &Deal, travel: Vec2, first: usize) -> Group {
    let root = commands.spawn((price_row(), Pickable::IGNORE, ChildOf(screen))).id();
    // Keeps the room that the counting price needs in the end.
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
        // The unseen final number keeps the space, so its neighbour stays put while it counts.
        row.spawn((Node { margin: lift(32.0), ..default() }, Pickable::IGNORE)).with_children(|space| {
            space.spawn(label(format!("{to}{unit}"), 32.0, 700, Color::NONE));
            space.spawn((label("", 32.0, 700, ink), Count::new(to, unit), place));
        });
        row.spawn((label(about, 23.0, 500, ink), Node { margin: lift(23.0), ..default() }));
    });
    row
}

/// The amount to show while a price counts. Prices without cents count without them.
fn counted(at: f32, to: f32) -> f32 {
    if to.fract() == 0.0 { at.round() } else { (at * 100.0).round() / 100.0 }.max(0.0)
}

fn meter(
    memory: &mut Memory,
    deal: Option<&Deal>,
    still: Still,
    dt: f32,
    screen: Entity,
    texts: &mut Query<&mut Text>,
    fades: &mut Query<&mut Fade>,
    commands: &mut Commands,
) {
    let meter = memory.meter.get_or_insert_with(|| {
        let root = commands.spawn((price_row(), Pickable::IGNORE, ChildOf(screen))).id();
        let entity = commands.spawn((label("", BIG, 800, theme::WHITE), Fade(0.0), ChildOf(root))).id();
        Meter { entity, at: Spring::default(), currency: String::new(), here: default() }
    });
    meter.here.follow(deal.is_some() as u8 as f32, if deal.is_some() { Feel::NORMAL } else { Feel::GONE }, dt);
    if let Ok(mut fade) = fades.get_mut(meter.entity) {
        fade.set_if_neq(Fade(meter.here.at));
    }
    let Some(deal) = deal else { return };
    if meter.currency != deal.currency {
        // Amounts of different kinds have nothing between them.
        meter.currency.clone_from(&deal.currency);
        meter.at = Spring::rest(deal.price * 0.4);
    }
    meter.at.follow(deal.price, still.feel(Feel::from(12.0)), dt);
    if let Ok(mut text) = texts.get_mut(meter.entity) {
        let now = counted(meter.at.at, deal.price);
        // "Free" only at the very end.
        let now = if deal.price >= 0.005 { now.max(0.01) } else { now };
        text.set_if_neq(Text(say(&money(now, &deal.currency))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_count_in_the_units_they_have() {
        assert_eq!(counted(12.3456, 14.99), 12.35);
        assert_eq!(counted(1234.6, 1400.0), 1235.0);
        assert_eq!(counted(-0.4, 0.0), 0.0);
    }

    #[test]
    fn only_known_scores_are_shown() {
        let mut deal = Deal::default();
        assert!(scores(&deal).is_empty());
        deal.steam_positive = Some(92);
        assert_eq!(scores(&deal), [(92, "%", "on Steam")]);
        deal.metacritic = Some(93);
        assert_eq!(scores(&deal)[0], (93, "", "Metacritic"));
    }
}
