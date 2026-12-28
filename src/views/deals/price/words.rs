//! The left side: the logo, the price, the advice, the buttons, and the description of the game.
use super::{BELOW, BUTTONS, HEAD, LEFT, LOWEST, Layout, PRICE, Root, Screen, TAG, VERDICT, saving};
use crate::{
    art::Art,
    input::Click,
    motion::{Feel, Spring},
    parts::{
        Fit, Flow, Icon, Paint, Press, Word, at, centered, fit, heading, icon, label, main_button, picture, pill,
        second_button, tag,
    },
    state::{
        Action, App,
        prices::{Buy, Sheet},
    },
    theme::{self, text},
    views::{deals::counted, kit::Kit},
    words::{count, name, say},
    worker::Worker,
};
use bevy::{
    prelude::*,
    text::{LineHeight, Strikethrough},
};
use onlauncher_core::meta::{
    deals::{self, Mark, Money},
    money,
};

const LOGO: Vec2 = Vec2::new(300.0, 76.0);
const BIG: f32 = 150.0;
const RISE: Vec2 = Vec2::new(0.0, 40.0);

/// A part that is replaced when its content changes.
#[derive(Default)]
struct Piece {
    key: String,
    node: Option<Entity>,
}

impl Piece {
    /// Whether the content changed and has to be drawn. The old part leaves by itself.
    fn turn(&mut self, key: String, kit: &mut Kit) -> bool {
        if self.key == key {
            return false;
        }
        if let Some(old) = self.node.take() {
            kit.leave(old, 0, Vec2::ZERO);
        }
        self.key = key;
        !self.key.is_empty()
    }
}

#[derive(Default)]
pub struct Memory {
    root: Root,
    logo: Piece,
    tag: Piece,
    price: Piece,
    verdict: Piece,
    lowest: Piece,
    about: Piece,
    row: Piece,
    buttons: Vec<(Buy, Entity, Spring)>,
    /// The price that counts, and its currency.
    meter: Option<(Entity, Spring, f32, String)>,
}

pub fn update(
    layout: Res<Layout>,
    app: Res<App>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    mut art: ResMut<Art>,
    (mut texts, mut words): (Query<&mut Text>, Query<&mut Word>),
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Price) else { return };
    let Some((root, new)) = memory.root.keep(&app, &layout, screen, &mut kit.commands) else { return };
    if new {
        *memory = Memory { root: std::mem::take(&mut memory.root), ..default() };
    }
    let Some(sheet) = &app.shop.sheet else { return };
    let room = layout.room();
    let place = |top: f32, height: f32| at(LEFT, top, room, height);

    // The logo, or the title until it is loaded.
    let logo = sheet.logo.clone().or_else(|| app.deal_art(&sheet.deal)?.logo.clone()).filter(|logo| !art.failed(logo));
    let size = logo.as_ref().and_then(|logo| images.get(&art.get(logo, 600, &worker)?).map(|image| image.size_f32()));
    let logo = logo.zip(size.filter(|size| size.min_element() > 0.0));
    let waits = logo.is_none() && sheet.appid.is_some() && sheet.since < 0.6;
    let key = match &logo {
        Some((path, _)) => path.display().to_string(),
        None if waits => String::new(),
        None => format!("title {}", sheet.title),
    };
    if memory.logo.turn(key, &mut kit) {
        let node = Node { align_items: AlignItems::Center, ..place(HEAD, LOGO.y) };
        let part = kit.commands.spawn((node, Flow::arrive(0, Vec2::ZERO), Pickable::IGNORE, ChildOf(root))).id();
        match logo {
            Some((path, size)) => {
                let size = size * (LOGO / size).min_element();
                let node = Node { width: px(size.x), height: px(size.y), ..default() };
                kit.commands.spawn((picture(Some(path), 600, Fit::Within(size), node), ChildOf(part)));
            }
            None => {
                let sizes = [(40.0, 1), (32.0, 1), (26.0, 2)];
                kit.commands.spawn((heading(&name(&sheet.title), room.min(760.0), &sizes, 1.1), ChildOf(part)));
            }
        }
        memory.logo.node = Some(part);
    }

    let best = sheet.best();
    let known = sheet.known();
    // The best reason to look at it, and the price on key sites next to it.
    let reason = reason(sheet);
    let sites = known.and_then(|prices| prices.key_sites.as_ref()?.words());
    if memory.tag.turn(format!("{reason:?}{sites:?}"), &mut kit) {
        let node = Node { align_items: AlignItems::Center, column_gap: px(22), ..place(TAG, 40.0) };
        let part = kit.commands.spawn((node, Flow::arrive(1, RISE), Pickable::IGNORE, ChildOf(root))).id();
        if let Some(reason) = reason {
            kit.commands.spawn((tag(reason, 21.0, theme::WHITE, theme::OUTLINE), ChildOf(part)));
        }
        if let Some(sites) = sites {
            kit.commands.spawn((label(sites, 21.0, 600, theme::SOFT), ChildOf(part)));
        }
        memory.tag.node = Some(part);
    }

    price(memory, sheet, root, place(PRICE, 180.0), &mut texts, &mut kit);

    // The advice and its reason. Empty when too little is known.
    let key = sheet.key.as_ref().map(|(deal, code)| {
        let less = sheet.official().filter(|official| official.currency == deal.currency).map(|official| {
            let less = Money::new(official.now().cents.saturating_sub(deal.now().cents), &deal.currency);
            format!("{less} less than on {}.", name(&official.store))
        });
        let code = code.as_ref().map(|code| format!("With the code {}.", name(code)));
        (less.unwrap_or_default(), code.unwrap_or_default())
    });
    let advice = known
        .and_then(|prices| prices.advice.as_ref())
        .map(|advice| (advice.verdict.words().to_owned(), advice.reason.clone()));
    let failed =
        sheet.prices.as_ref().and_then(|prices| prices.as_ref().err()).map(|error| (String::new(), error.clone()));
    let waiting = sheet.prices.is_none() && sheet.since > 0.5;
    let sale = best
        .filter(|_| known.is_some())
        .and_then(|deal| deal.ends)
        .map(|ends| (String::new(), format!("On sale until {}.", onlauncher_core::meta::deals::day(ends))));
    let wait = waiting.then(|| (String::new(), "Asking the stores…".to_owned()));
    let verdict = match &sheet.wished {
        Some(_) => Some(("Wished price.".into(), "Left and right change it, up and down faster.".into())),
        None => key.filter(|(less, code)| !less.is_empty() || !code.is_empty()).or(advice).or(failed).or(sale).or(wait),
    };
    if memory.verdict.turn(format!("{verdict:?}"), &mut kit)
        && let Some((bold, light)) = verdict
    {
        let length = (count(&bold) + count(&light)) as f32;
        let size = [40.0, 32.0, 26.0].into_iter().find(|size| length * size * 0.5 < room).unwrap_or(26.0);
        let node = Node { align_items: AlignItems::Baseline, column_gap: px(size * 0.28), ..place(VERDICT, 54.0) };
        let part = kit.commands.spawn((node, Flow::arrive(3, RISE), Pickable::IGNORE, ChildOf(root))).id();
        if !bold.is_empty() {
            kit.commands.spawn((label(bold, size, 700, theme::WHITE), ChildOf(part)));
        }
        let weight = if size < 30.0 { 600 } else { 500 };
        kit.commands.spawn((label(light, size, weight, theme::WHITE.with_alpha(0.86)), ChildOf(part)));
        memory.verdict.node = Some(part);
    }

    buttons(memory, sheet, &app, root, place(BUTTONS, 86.0), room, &mut kit);
    for (button, node, light) in &mut memory.buttons {
        let focused = sheet.focused() == Some(*button) && !app.menu;
        let feel = if *button == Buy::Open { Feel::POP } else { Feel::QUICK };
        light.follow(focused as u8 as f32, feel, dt);
        if focused && sheet.tap {
            kit.tap(*node);
        }
        if *button == Buy::Open {
            // It is white already, so a ring and its size show the focus.
            kit.ring(*node, light.at, layout.seen);
            continue;
        }
        kit.light_up(*node, light.at.clamp(0.0, 1.0));
        for part in kit.children.iter_descendants(*node) {
            if let Ok(mut word) = words.get_mut(part) {
                let now = button_name(*button, sheet, &app);
                if word.now != now {
                    word.now = now;
                }
            }
        }
    }

    let keys = sheet.found().filter(|_| sheet.key.is_some()).and_then(|shops| shops.lowest_words());
    let lowest = keys.or_else(|| Some(known?.lowest.first()?.words())).unwrap_or_default();
    // The source of the prices of keys, and their age. Not part of the key, or the line would be drawn again every
    // minute.
    let seen = sheet.found().filter(|shops| !shops.keys.is_empty()).map(|shops| shops.seen);
    if memory.lowest.turn(format!("{lowest}{seen:?}"), &mut kit) {
        let age = seen.map(|seen| deals::age(seen, onlauncher_core::history::now()));
        let [whole, short] = lowest_lines(&lowest, age.as_deref());
        let fitting = fit(&whole, room, &[(23.0, 1), (19.0, 1)]);
        // Not every language has room for all of it.
        let (line, size) = if fitting.0 == whole { fitting } else { fit(&short, room, &[(19.0, 1)]) };
        let part = (place(LOWEST, 30.0), Flow::arrive(6, RISE), Pickable::IGNORE, ChildOf(root));
        memory.lowest.node = Some(kit.commands.spawn(part).with_child(label(line, size, 600, theme::SOFT)).id());
    }

    // The description of the game, unless the chart is shown there.
    let details = sheet.details.as_ref().filter(|_| !sheet.charts());
    if memory.about.turn(details.map(|_| "about".to_owned()).unwrap_or_default(), &mut kit)
        && let Some(details) = details
    {
        let node = Node { flex_direction: FlexDirection::Column, row_gap: px(18), ..place(BELOW + 6.0, 220.0) };
        let part = kit.commands.spawn((node, Flow::arrive(7, RISE), Pickable::IGNORE, ChildOf(root))).id();
        let room = room.min(1000.0);
        if !details.description.is_empty() {
            let whole = name(&details.description);
            let (mut words, size) = fit(&whole, room, &[(27.0, 3)]);
            // Never stops in the middle of a word.
            if words != whole
                && let Some((whole, _)) = say(&words).rsplit_once(' ')
            {
                words = name(&format!("{}…", whole.trim_end_matches([',', '.', ' '])));
            }
            let words = (
                text(words, size, 500, Color::NONE),
                LineHeight::RelativeToFont(1.35),
                Paint(theme::WHITE.with_alpha(0.86)),
            );
            kit.commands.spawn((words, ChildOf(part))).insert(Node { max_width: px(room), ..default() });
        }
        let reviews = details.steam_positive.map(|share| format!("{share}% on Steam"));
        let genres =
            (!details.genres.is_empty()).then(|| details.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
        let developer = (!details.developer.is_empty()).then(|| name(&details.developer));
        let facts = [developer, genres, Some(details.release_date.clone()), reviews];
        let facts: Vec<String> = facts.into_iter().flatten().filter(|fact| !fact.is_empty()).collect();
        let (facts, size) = fit(&facts.join("  ·  "), room, &[(23.0, 2)]);
        let facts = (text(facts, size, 600, Color::NONE), LineHeight::RelativeToFont(1.4), Paint(theme::SOFT));
        kit.commands.spawn((facts, ChildOf(part))).insert(Node { max_width: px(room), ..default() });
        memory.about.node = Some(part);
    }
}

/// The lowest price of keys, and its source if that is known. The second text is a shorter one.
fn lowest_lines(lowest: &str, age: Option<&str>) -> [String; 2] {
    [age.map(|age| format!("Key prices from AllKeyShop, {age}")), age.map(|age| format!("AllKeyShop, {age}"))].map(
        |source| {
            Some(lowest.to_owned())
                .filter(|lowest| !lowest.is_empty())
                .into_iter()
                .chain(source)
                .collect::<Vec<_>>()
                .join("  ·  ")
        },
    )
}

fn reason(sheet: &Sheet) -> Option<String> {
    if let Some((deal, _)) = &sheet.key {
        return Some(format!("Best price, a key from {}", name(&deal.store)));
    }
    let best = sheet.best()?;
    let mark =
        sheet.known().and_then(|prices| prices.mark.zip(prices.lowest.first())).filter(|_| best.savings_percent > 0);
    match mark {
        Some((Mark::BestEver, lowest)) if lowest.us_only => return Some("Lowest price ever in US stores".into()),
        Some((Mark::BestEver, _)) => return Some("Lowest price ever".into()),
        Some((Mark::BestSeen, _)) => return Some("Lowest price seen here".into()),
        _ => {}
    }
    Some(match saving(best) {
        _ if best.us_only => format!("Best in US stores, {}", best.store),
        Some(saving) => format!("{saving} on {}", best.store),
        None => format!("On {}", best.store),
    })
}

fn price(memory: &mut Memory, sheet: &Sheet, root: Entity, node: Node, texts: &mut Query<&mut Text>, kit: &mut Kit) {
    let best = sheet.best();
    let about = best.and_then(|deal| deal.about.clone()).filter(|_| best.is_some_and(|deal| deal.us_only));
    // The amount and its currency, the word before it, and the usual price.
    let shown = best.map(|deal| match &about {
        Some(about) => (
            about.units(),
            about.currency.clone(),
            "about",
            Some(money(deal.price, &deal.currency)).map(|price| format!("{price} in the US")),
        ),
        None => {
            let was = (deal.savings_percent > 0).then(|| money(deal.normal_price, &deal.currency));
            (deal.price, deal.currency.clone(), "", was)
        }
    });
    let none = shown.is_none() && sheet.prices.is_some();
    let key =
        if none { "none".to_owned() } else { shown.as_ref().map(|shown| format!("{shown:?}")).unwrap_or_default() };
    if memory.price.turn(key, kit) {
        let before = memory.meter.take();
        let row = Node { align_items: AlignItems::FlexEnd, ..node };
        let part = kit.commands.spawn((row, Flow::arrive(2, RISE), Pickable::IGNORE, ChildOf(root))).id();
        memory.price.node = Some(part);
        let low = |size: f32| Node { margin: UiRect::bottom(px((BIG - size) * 0.25)), flex_shrink: 0.0, ..default() };
        if let Some((amount, currency, front, was)) = shown.clone() {
            if !front.is_empty() {
                let node = Node { margin: UiRect { right: px(18), ..low(36.0).margin }, ..low(36.0) };
                kit.commands.spawn((label(front, 36.0, 500, theme::SOFT), ChildOf(part))).insert(node);
            }
            // The invisible final price reserves the space for the one that counts.
            let space =
                kit.commands.spawn((Node { flex_shrink: 0.0, ..default() }, Pickable::IGNORE, ChildOf(part))).id();
            kit.commands.spawn((label(money(amount, &currency), BIG, 800, Color::NONE), ChildOf(space)));
            let over = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), ..default() };
            let counts = kit
                .commands
                .spawn((label(money(amount, &currency), BIG, 800, theme::WHITE), ChildOf(space)))
                .insert(over)
                .id();
            // It counts down from the usual price, which appears next to it once there is room again.
            let normal = best.filter(|deal| deal.savings_percent > 0 && about.is_none()).map(|deal| deal.normal_price);
            let from = before
                .filter(|(.., code)| *code == currency)
                .map(|(_, at, ..)| at.at)
                .or(normal)
                .unwrap_or(amount * 0.4);
            let wider = from >= 10.0 && amount < 10.0 || from >= 100.0 && amount < 100.0;
            memory.meter = Some((counts, Spring::rest(from), amount, currency));
            if let Some(was) = was {
                let node = Node { margin: UiRect { left: px(26), ..low(36.0).margin }, ..low(36.0) };
                let mut was = kit.commands.spawn((label(was, 36.0, 500, theme::WHITE.with_alpha(0.62)), ChildOf(part)));
                was.insert((node, Flow::arrive(if wider && !kit.still.0 { 12 } else { 0 }, Vec2::ZERO)));
                if front.is_empty() {
                    was.insert(Strikethrough);
                }
            }
        } else {
            let unknown = sheet.known().is_none();
            let words = if unknown { "No prices right now" } else { "Not for sale right now" };
            kit.commands.spawn((label(words, 62.0, 800, theme::WHITE), ChildOf(part))).insert(low(62.0));
        }
    }
    if let Some((entity, at, to, currency)) = &mut memory.meter {
        at.follow(*to, kit.still.feel(Feel::from(17.0)), kit.dt());
        if let Ok(mut text) = texts.get_mut(*entity) {
            text.set_if_neq(Text(counted(at.at, *to, currency)));
        }
    }
}

fn button_name(button: Buy, sheet: &Sheet, app: &App) -> String {
    let wish = app.wish(&sheet.title, sheet.appid);
    match button {
        Buy::Open => match sheet.best() {
            Some(deal) if deal.us_only => format!("Open {}", deal.store),
            Some(deal) => format!("{} on {}", deal.now(), deal.store),
            None => String::new(),
        },
        Buy::Wish if wish.is_some() => "On wishlist".into(),
        Buy::Wish => "Wishlist".into(),
        Buy::Target => match (&sheet.wished, wish.and_then(|wish| wish.target.as_ref())) {
            (Some(price), _) | (None, Some(price)) => format!("At {price}"),
            _ => "Wished price".into(),
        },
        Buy::Trailer => "Trailer".into(),
        Buy::More if sheet.about => "Prices so far".into(),
        Buy::More => "About".into(),
        Buy::Bought if sheet.bought.is_some() => "Bought".into(),
        Buy::Bought => "I bought it".into(),
    }
}

fn buttons(memory: &mut Memory, sheet: &Sheet, app: &App, root: Entity, node: Node, room: f32, kit: &mut Kit) {
    let all = sheet.buttons();
    // On narrow screens the last ones are only an icon.
    let wide = |button: Buy| {
        count(&button_name(button, sheet, app)).max(match button {
            Buy::Wish => 11,
            Buy::Target => 12,
            _ => 0,
        }) as f32
            * 14.0
            + if button == Buy::Open { 144.0 } else { 78.0 }
    };
    let mut width: f32 = all.iter().map(|button| wide(*button)).sum();
    // The heart and the bell keep their labels the longest.
    let mut icons = vec![];
    for some in [&[Buy::Trailer, Buy::More][..], &[Buy::Wish], &[Buy::Target]] {
        if width <= room {
            break;
        }
        width -= some.iter().filter(|button| all.contains(button)).map(|button| wide(*button) - 70.0).sum::<f32>();
        icons.extend_from_slice(some);
    }
    let short = |button: Buy| icons.contains(&button);
    let liked = app.wish(&sheet.title, sheet.appid).is_some();
    let key = format!("{all:?}{}{liked}{}{}", sheet.bought.is_some(), button_name(Buy::Open, sheet, app), icons.len());
    if !memory.row.turn(key, kit) {
        return;
    }
    let lights = std::mem::take(&mut memory.buttons);
    let first = lights.is_empty();
    let node = Node { align_items: AlignItems::Center, column_gap: px(4), ..node };
    let row = kit
        .commands
        .spawn((
            node,
            Flow::arrive(if first { 4 } else { 0 }, if first { RISE } else { Vec2::ZERO }),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    for (index, button) in all.into_iter().enumerate() {
        let picture = match button {
            Buy::Open => Icon::Out,
            Buy::Wish if liked => Icon::HeartFilled,
            Buy::Wish => Icon::Heart,
            Buy::Target => Icon::Bell,
            Buy::Trailer => Icon::Trailer,
            Buy::More if sheet.about => Icon::Chart,
            Buy::More => Icon::Info,
            Buy::Bought => Icon::Check,
        };
        let click = Click(Action::Side(index));
        let words = button_name(button, sheet, app);
        let node = match button {
            Buy::Open => {
                let node = kit.commands.spawn((main_button(&words, picture), click, ChildOf(row))).id();
                kit.commands.entity(node).entry::<Node>().and_modify(|mut node| node.margin = px(12).right());
                node
            }
            _ if short(button) => {
                let node = Node { width: px(66), height: px(66), flex_shrink: 0.0, ..centered(default()) };
                let inside = (icon(picture, 32.0, theme::WHITE), crate::parts::Inside);
                kit.commands
                    .spawn((pill(node, theme::WHITE.with_alpha(0.0)), Press::default(), click, ChildOf(row)))
                    .with_child(inside)
                    .id()
            }
            _ => kit.commands.spawn((second_button(&words, picture), click, ChildOf(row))).id(),
        };
        let light = lights.iter().find(|(old, ..)| *old == button).map_or(Spring::default(), |(.., light)| *light);
        memory.buttons.push((button, node, light));
    }
    memory.row.node = Some(row);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parts::wrapped, words::say_in};

    #[test]
    fn the_age_of_key_prices_fits_in_every_language() {
        let room = Layout { screen: Vec2::new(1920.0, 1080.0), ..default() }.room();
        for age in ["just now", "59 minutes ago", "3 hours ago"] {
            let [_, short] = lowest_lines("Lowest key price seen here since 28 September €105.88", Some(age));
            for language in 0..6 {
                let said = say_in(&short, language);
                let wide = wrapped(&said, 19.0, f32::INFINITY).unwrap().0;
                assert!(wide <= room, "{said}: {wide} of {room}");
                assert_eq!(said.contains(age), language == 0, "{said}");
            }
        }
        assert_eq!(lowest_lines("", Some("just now"))[1], "AllKeyShop, just now");
        assert_eq!(lowest_lines("Lowest", None)[0], "Lowest");
    }
}
