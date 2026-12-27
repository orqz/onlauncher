//! The left side: the logo, the price, whether to buy it now, the buttons, and what the game is about.
use super::{BELOW, BUTTONS, HEAD, LEFT, LOWEST, Layout, PRICE, Root, Screen, TAG, VERDICT, saving};
use crate::words::{count, say};
use crate::{
    art::Art,
    input::Click,
    motion::{Feel, Spring, Still},
    parts::{
        Fit, Flow, Icon, Paint, Pose, Press, Word, at, icon, label, light_up, main_button, picture, pill,
        second_button, tag,
    },
    state::{
        Action, App,
        prices::{Buy, Sheet},
    },
    theme::{self, text},
    views::home::words::fit,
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

/// Something that is replaced when it would look different.
#[derive(Default)]
struct Piece {
    key: String,
    node: Option<Entity>,
}

impl Piece {
    /// True when there is something new to draw. The old one leaves by itself.
    fn turn(&mut self, key: String, flows: &mut Query<&mut Flow>) -> bool {
        if self.key == key {
            return false;
        }
        if let Some(mut flow) = self.node.take().and_then(|old| flows.get_mut(old).ok()) {
            flow.leave(0, Vec2::ZERO);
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
    /// The price that counts, and what it is in.
    meter: Option<(Entity, Spring, f32, String)>,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<Layout>,
    app: Res<App>,
    worker: Res<Worker>,
    images: Res<Assets<Image>>,
    screens: Query<(Entity, &Screen)>,
    children: Query<&Children>,
    mut art: ResMut<Art>,
    mut flows: Query<&mut Flow>,
    (mut texts, mut words): (Query<&mut Text>, Query<&mut Word>),
    mut paints: Query<&mut Paint>,
    mut presses: Query<&mut Press>,
    mut rings: Query<(&mut Pose, &mut Outline)>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let dt = time.delta_secs().min(0.05);
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, s)| **s == Screen::Price) else { return };
    let Some((root, new)) = memory.root.keep(&app, &layout, screen, &mut commands) else { return };
    if new {
        *memory = Memory { root: std::mem::take(&mut memory.root), ..default() };
    }
    let Some(sheet) = &app.shop.sheet else { return };
    let room = layout.room();
    let place = |top: f32, height: f32| at(LEFT, top, room, height);

    // The logo, or the title until it is there.
    let logo = sheet.logo.clone().or_else(|| app.deal_art(&sheet.deal)?.logo.clone()).filter(|logo| !art.failed(logo));
    let size = logo.as_ref().and_then(|logo| images.get(&art.get(logo, 600, &worker)?).map(|image| image.size_f32()));
    let logo = logo.zip(size.filter(|size| size.min_element() > 0.0));
    let waits = logo.is_none() && sheet.appid.is_some() && sheet.since < 0.6;
    let key = match &logo {
        Some((path, _)) => path.display().to_string(),
        None if waits => String::new(),
        None => format!("title {}", sheet.title),
    };
    if memory.logo.turn(key, &mut flows) {
        let node = Node { align_items: AlignItems::Center, ..place(HEAD, LOGO.y) };
        let part = commands.spawn((node, Flow::arrive(0, Vec2::ZERO), Pickable::IGNORE, ChildOf(root))).id();
        match logo {
            Some((path, size)) => {
                let size = size * (LOGO / size).min_element();
                let node = Node { width: px(size.x), height: px(size.y), ..default() };
                commands.spawn((picture(Some(path), 600, Fit::Within(size), node), ChildOf(part)));
            }
            None => {
                let (words, size) =
                    fit(&crate::words::name(&sheet.title), room.min(760.0), &[(40.0, 1), (32.0, 1), (26.0, 2)]);
                commands.spawn((
                    text(words, size, 800, Color::NONE),
                    LineHeight::RelativeToFont(1.1),
                    Paint(theme::WHITE),
                    ChildOf(part),
                ));
            }
        }
        memory.logo.node = Some(part);
    }

    let best = sheet.best();
    let known = sheet.known();
    // Why to look at it, in one or two words, and what key sites ask next to it.
    let reason = reason(sheet);
    let sites = known.and_then(|prices| prices.key_sites.as_ref()?.words());
    if memory.tag.turn(format!("{reason:?}{sites:?}"), &mut flows) {
        let node = Node { align_items: AlignItems::Center, column_gap: px(22), ..place(TAG, 40.0) };
        let part = commands.spawn((node, Flow::arrive(1, RISE), Pickable::IGNORE, ChildOf(root))).id();
        if let Some(reason) = reason {
            commands.spawn((tag(reason, 21.0, theme::WHITE, theme::OUTLINE), ChildOf(part)));
        }
        if let Some(sites) = sites {
            commands.spawn((label(sites, 21.0, 600, theme::SOFT), ChildOf(part)));
        }
        memory.tag.node = Some(part);
    }

    price(memory, sheet, *still, dt, root, place(PRICE, 180.0), &mut flows, &mut texts, &mut commands);

    // The verdict and its reason. Nothing when too little is known.
    let key = sheet.key.as_ref().map(|(deal, code)| {
        let less = sheet.official().filter(|official| official.currency == deal.currency).map(|official| {
            let less = Money::new(official.now().cents.saturating_sub(deal.now().cents), &deal.currency);
            format!("{less} less than on {}.", crate::words::name(&official.store))
        });
        let code = code.as_ref().map(|code| format!("With the code {}.", crate::words::name(code)));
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
    if memory.verdict.turn(format!("{verdict:?}"), &mut flows)
        && let Some((bold, light)) = verdict
    {
        let length = (count(&bold) + count(&light)) as f32;
        let size = [40.0, 32.0, 26.0].into_iter().find(|size| length * size * 0.5 < room).unwrap_or(26.0);
        let node = Node { align_items: AlignItems::Baseline, column_gap: px(size * 0.28), ..place(VERDICT, 54.0) };
        let part = commands.spawn((node, Flow::arrive(3, RISE), Pickable::IGNORE, ChildOf(root))).id();
        if !bold.is_empty() {
            commands.spawn((label(bold, size, 700, theme::WHITE), ChildOf(part)));
        }
        let weight = if size < 30.0 { 600 } else { 500 };
        commands.spawn((label(light, size, weight, theme::WHITE.with_alpha(0.86)), ChildOf(part)));
        memory.verdict.node = Some(part);
    }

    buttons(memory, sheet, &app, dt, root, place(BUTTONS, 86.0), room, &mut flows, &mut commands);
    for (button, node, light) in &mut memory.buttons {
        let focused = sheet.focused() == Some(*button) && !app.menu;
        let feel = if *button == Buy::Open { Feel::POP } else { Feel::QUICK };
        light.follow(focused as u8 as f32, feel, dt);
        if focused
            && sheet.tap
            && let Ok(mut press) = presses.get_mut(*node)
        {
            press.tap();
        }
        if *button == Buy::Open {
            // It is white already, so a ring and some size show that it is in focus.
            if let Ok((mut pose, mut outline)) = rings.get_mut(*node) {
                let wanted = Pose { scale: Vec2::splat(1.0 + 0.04 * light.at), ..*pose };
                pose.set_if_neq(wanted);
                let color = theme::WHITE.with_alpha((light.at * layout.seen).clamp(0.0, 1.0));
                if outline.color != color {
                    outline.color = color;
                }
            }
            continue;
        }
        light_up(*node, light.at.clamp(0.0, 1.0), &mut paints, &children);
        for part in children.iter_descendants(*node) {
            if let Ok(mut word) = words.get_mut(part) {
                let now = name(*button, sheet, &app);
                if word.now != now {
                    word.now = now;
                }
            }
        }
    }

    let keys = sheet.found().filter(|_| sheet.key.is_some()).and_then(|shops| shops.lowest_words());
    let lowest = keys.or_else(|| Some(known?.lowest.first()?.words())).unwrap_or_default();
    // Whose prices of keys these are, and how old. Not in the key, or the line would come in again every minute.
    let seen = sheet.found().filter(|shops| !shops.keys.is_empty()).map(|shops| shops.seen);
    if memory.lowest.turn(format!("{lowest}{seen:?}"), &mut flows) {
        let source = seen.map(|seen| format!("Key prices from AllKeyShop, {}", deals::age(seen, crate::stock::now())));
        let line = source.into_iter().chain((!lowest.is_empty()).then_some(lowest)).collect::<Vec<_>>().join("  ·  ");
        let (line, size) = fit(&line, room, &[(23.0, 1), (19.0, 1)]);
        let part = (place(LOWEST, 30.0), Flow::arrive(6, RISE), Pickable::IGNORE, ChildOf(root));
        memory.lowest.node = Some(commands.spawn(part).with_child(label(line, size, 600, theme::SOFT)).id());
    }

    // What the game is about, unless its prices are shown there.
    let details = sheet.details.as_ref().filter(|_| !sheet.charts());
    if memory.about.turn(details.map(|_| "about".to_owned()).unwrap_or_default(), &mut flows)
        && let Some(details) = details
    {
        let node = Node { flex_direction: FlexDirection::Column, row_gap: px(18), ..place(BELOW + 6.0, 220.0) };
        let part = commands.spawn((node, Flow::arrive(7, RISE), Pickable::IGNORE, ChildOf(root))).id();
        let room = room.min(1000.0);
        if !details.description.is_empty() {
            let whole = crate::words::name(&details.description);
            let (mut words, size) = fit(&whole, room, &[(27.0, 3)]);
            // Never stops in the middle of a word.
            if words != whole
                && let Some((whole, _)) = say(&words).rsplit_once(' ')
            {
                words = crate::words::name(&format!("{}…", whole.trim_end_matches([',', '.', ' '])));
            }
            let words = (
                text(words, size, 500, Color::NONE),
                LineHeight::RelativeToFont(1.35),
                Paint(theme::WHITE.with_alpha(0.86)),
            );
            commands.spawn((words, ChildOf(part))).insert(Node { max_width: px(room), ..default() });
        }
        let reviews = details.steam_positive.map(|share| format!("{share}% on Steam"));
        let genres =
            (!details.genres.is_empty()).then(|| details.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
        let developer = (!details.developer.is_empty()).then(|| crate::words::name(&details.developer));
        let facts = [developer, genres, Some(details.release_date.clone()), reviews];
        let facts: Vec<String> = facts.into_iter().flatten().filter(|fact| !fact.is_empty()).collect();
        let (facts, size) = fit(&facts.join("  ·  "), room, &[(23.0, 2)]);
        let facts = (text(facts, size, 600, Color::NONE), LineHeight::RelativeToFont(1.4), Paint(theme::SOFT));
        commands.spawn((facts, ChildOf(part))).insert(Node { max_width: px(room), ..default() });
        memory.about.node = Some(part);
    }
}

fn reason(sheet: &Sheet) -> Option<String> {
    if let Some((deal, _)) = &sheet.key {
        return Some(format!("Best price, a key from {}", crate::words::name(&deal.store)));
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

fn price(
    memory: &mut Memory,
    sheet: &Sheet,
    still: Still,
    dt: f32,
    root: Entity,
    node: Node,
    flows: &mut Query<&mut Flow>,
    texts: &mut Query<&mut Text>,
    commands: &mut Commands,
) {
    let best = sheet.best();
    let about = best.and_then(|deal| deal.about.clone()).filter(|_| best.is_some_and(|deal| deal.us_only));
    // The amount and its currency, what goes before it, and what it was.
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
    if memory.price.turn(key, flows) {
        let before = memory.meter.take();
        let row = Node { align_items: AlignItems::FlexEnd, ..node };
        let part = commands.spawn((row, Flow::arrive(2, RISE), Pickable::IGNORE, ChildOf(root))).id();
        memory.price.node = Some(part);
        let low = |size: f32| Node { margin: UiRect::bottom(px((BIG - size) * 0.25)), flex_shrink: 0.0, ..default() };
        if let Some((amount, currency, front, was)) = shown.clone() {
            if !front.is_empty() {
                let node = Node { margin: UiRect { right: px(18), ..low(36.0).margin }, ..low(36.0) };
                commands.spawn((label(front, 36.0, 500, theme::SOFT), ChildOf(part))).insert(node);
            }
            // The unseen final price keeps the room for the one that counts.
            let space = commands.spawn((Node { flex_shrink: 0.0, ..default() }, Pickable::IGNORE, ChildOf(part))).id();
            commands.spawn((label(money(amount, &currency), BIG, 800, Color::NONE), ChildOf(space)));
            let over = Node { position_type: PositionType::Absolute, left: px(0), top: px(0), ..default() };
            let counts = commands
                .spawn((label(money(amount, &currency), BIG, 800, theme::WHITE), ChildOf(space)))
                .insert(over)
                .id();
            // It falls from what the game costs without the sale, and what that was is written next to it once there is
            // room again.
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
                let mut was = commands.spawn((label(was, 36.0, 500, theme::WHITE.with_alpha(0.62)), ChildOf(part)));
                was.insert((node, Flow::arrive(if wider && !still.0 { 12 } else { 0 }, Vec2::ZERO)));
                if front.is_empty() {
                    was.insert(Strikethrough);
                }
            }
        } else {
            let free = sheet.known().is_none();
            let words = if free { "No prices right now" } else { "Not for sale right now" };
            commands.spawn((label(words, 62.0, 800, theme::WHITE), ChildOf(part))).insert(low(62.0));
        }
    }
    if let Some((entity, at, to, currency)) = &mut memory.meter {
        at.follow(*to, still.feel(Feel::from(17.0)), dt);
        if let Ok(mut text) = texts.get_mut(*entity) {
            let now = if to.fract() == 0.0 { at.at.round() } else { (at.at * 100.0).round() / 100.0 };
            // "Free" only at the very end.
            let now = if *to >= 0.005 { now.max(0.01) } else { now.max(0.0) };
            text.set_if_neq(Text(say(&money(now, currency))));
        }
    }
}

fn name(button: Buy, sheet: &Sheet, app: &App) -> String {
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

fn buttons(
    memory: &mut Memory,
    sheet: &Sheet,
    app: &App,
    _dt: f32,
    root: Entity,
    node: Node,
    room: f32,
    flows: &mut Query<&mut Flow>,
    commands: &mut Commands,
) {
    let all = sheet.buttons();
    // On narrow screens the last ones are only an icon.
    let wide = |button: Buy| {
        count(&name(button, sheet, app)).max(match button {
            Buy::Wish => 11,
            Buy::Target => 12,
            _ => 0,
        }) as f32
            * 14.0
            + if button == Buy::Open { 144.0 } else { 78.0 }
    };
    let mut width: f32 = all.iter().map(|button| wide(*button)).sum();
    // The heart and the bell keep their words the longest.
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
    let key = format!("{all:?}{}{liked}{}{}", sheet.bought.is_some(), name(Buy::Open, sheet, app), icons.len());
    if !memory.row.turn(key, flows) {
        return;
    }
    let lights = std::mem::take(&mut memory.buttons);
    let first = lights.is_empty();
    let node = Node { align_items: AlignItems::Center, column_gap: px(4), ..node };
    let row = commands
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
        let words = name(button, sheet, app);
        let node = match button {
            Buy::Open => {
                let ring = Outline { width: px(3), offset: px(5), color: Color::NONE };
                let node = commands.spawn((main_button(&words, picture), ring, click, ChildOf(row))).id();
                commands.entity(node).entry::<Node>().and_modify(|mut node| node.margin = px(12).right());
                node
            }
            _ if short(button) => {
                let node = Node {
                    width: px(66),
                    height: px(66),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                };
                let inside = (icon(picture, 32.0, theme::WHITE), crate::parts::Inside);
                commands
                    .spawn((pill(node, theme::WHITE.with_alpha(0.0)), Press::default(), click, ChildOf(row)))
                    .with_child(inside)
                    .id()
            }
            _ => commands.spawn((second_button(&words, picture), click, ChildOf(row))).id(),
        };
        let light = lights.iter().find(|(old, ..)| *old == button).map_or(Spring::default(), |(.., light)| *light);
        memory.buttons.push((button, node, light));
    }
    memory.row.node = Some(row);
}
