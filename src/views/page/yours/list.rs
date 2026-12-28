//! All achievements, in cards that are only built near the visible part, and the filters above them.
use super::{
    super::{Focus, Motion, Nodes},
    LISTED, Parts, RISE, Set,
    draw::{FAINT, FAINT_DARK, GLASS, Icons, framed, pixels},
    items,
    place::{CARD, LIST, Plan},
    words,
};
use crate::{
    input::{Click, Scroll},
    motion::{Feel, ScrollView, Spring, snap},
    parts::{Cut, Fade, Paint, Pose, Press, at, label},
    state::{Action, App, Filter, Spot, Strip},
    theme,
    views::kit::moved,
};
use bevy::prelude::*;
use onlauncher_core::{achievements::Achievement, history::Date};

/// New cards per frame.
const AT_ONCE: usize = 4;
const RADIUS: f32 = 26.0;
/// Between the edge of a card and its picture, and the picture itself.
const PADDING: f32 = 12.0;
const ICON: f32 = CARD - 2.0 * PADDING;
/// Width of the share of players who have it.
const SHARE: f32 = 110.0;
/// Opacity of locked ones.
const LOCKED: f32 = 0.42;
/// Distance above its first place at which a card is invisible, so that it is never behind the filters.
const GONE: f32 = 40.0;

/// Rows around the focus that the plate can reach soon. Only these have dark text.
const NEAR: usize = 2;
/// The distance of the plate from a card at which its dark text appears. Less than the space between two cards.
const CLOSE: f32 = 12.0;

struct Card {
    /// Its index in the answer from Steam, and in the list.
    at: usize,
    slot: usize,
    /// The achievement it was built for.
    one: Option<Achievement>,
    /// The card, the frame of its picture, and near the plate also the dark text.
    copies: Vec<Entity>,
    picture: Entity,
    /// The line below the name, light and maybe dark.
    about: Vec<Entity>,
    /// Remaining distance to its place, and its extra scale.
    way: [Spring; 2],
    size: Spring,
    seen: Spring,
}

#[derive(Default)]
pub struct Memory {
    cards: Vec<Card>,
    view: ScrollView,
    /// The game the cards were built for.
    game: String,
    plan: Option<Plan>,
    revision: u64,
}

/// The index in focus after the wheel scrolled the list: the same one while it is visible, or the closest.
fn within(plan: &Plan, at: usize, count: usize, scroll: f32) -> usize {
    let columns = plan.columns();
    let row = plan.listed(0.0, (at / columns) as f32);
    let pitch = plan.listed(0.0, 1.0).min.y - plan.listed(0.0, 0.0).min.y;
    let (above, below) = (LIST - (row.min.y - scroll), row.max.y - scroll - plan.end());
    let by = |hidden: f32| (hidden / pitch - 0.01).ceil().max(0.0) as usize * columns;
    let at = if above > 0.0 { at + by(above) } else { at.saturating_sub(by(below)) };
    at.min(count.saturating_sub(1))
}

pub fn update(
    scroll: Res<Scroll>,
    nodes: Res<Nodes>,
    icons: Res<Icons>,
    sizes: Query<&ComputedNode>,
    mut app: ResMut<App>,
    mut motion: ResMut<Motion>,
    mut parts: Parts,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let set = nodes.yours.list;
    let dt = parts.kit.dt();
    let open = motion.open && app.listing();
    if !open {
        if motion.list.at > 0.01 && motion.game == memory.game {
            // The cards don't change while they fade.
            let at = Vec2::new(0.0, -memory.view.at() + motion.far * (1.0 - motion.list.at.clamp(0.0, 1.0)) * RISE);
            set.all().into_iter().for_each(|layer| parts.kit.put(layer, at, Vec2::ONE));
            return;
        }
        for mut card in memory.cards.drain(..) {
            card.copies.drain(..).for_each(|copy| parts.kit.commands.entity(copy).despawn());
        }
        for layer in set.all() {
            parts.show(layer, Vec2::ZERO, 0.0);
        }
        memory.plan = None;
        return;
    }

    let plan = Plan::new(motion.room.0, true);
    let unit = motion.unit.max(0.01);
    let first = memory.plan.is_none();
    if memory.plan != Some(plan) || memory.game != motion.game {
        for mut card in memory.cards.drain(..) {
            card.copies.drain(..).for_each(|copy| parts.kit.commands.entity(copy).despawn());
        }
        memory.plan = Some(plan);
        memory.game.clone_from(&motion.game);
    }
    let columns = plan.columns();
    let Some((count, mut chosen, above)) =
        app.page.yours.list.as_ref().map(|list| (list.shown.len(), list.at, list.above))
    else {
        return;
    };

    // A held direction already leans towards the next one.
    let mut lean = if above || app.menu { Vec2::ZERO } else { app.lean };
    let (end, _) = plan.scrolled(0.0, count);
    if first {
        memory.view = ScrollView::rest(plan.scrolled((chosen / columns) as f32, count).1);
    }
    if scroll.delta.y != 0.0 && !app.menu {
        memory.view.scroll(scroll.delta.y, end);
        lean = Vec2::ZERO;
        let near = within(&plan, chosen, count, memory.view.at());
        if near != chosen {
            chosen = near;
            app.follow_list(near);
            // Pictures are loaded around the focus.
            app.touch();
        }
        memory.view.stay(plan.scrolled((chosen / columns) as f32, count).1);
    }
    let last_row = count.saturating_sub(1) / columns;
    let row = ((chosen / columns) as f32 + lean.y).clamp(0.0, last_row as f32);
    let column = ((chosen % columns) as f32 + lean.x).clamp(0.0, (columns - 1) as f32);
    memory.view.follow(plan.scrolled(row, count).1, parts.kit.still.feel(Feel::from(17.0)), dt);
    // A shorter list has another end.
    if memory.view.at() > end + 0.5 {
        memory.view.scroll(0.0, end);
    }
    let view = snap(memory.view.at(), unit);
    let rise = motion.far * (1.0 - motion.list.at.clamp(0.0, 1.0)) * RISE;
    let layer_at = Vec2::new(0.0, rise - view);
    for layer in set.all() {
        parts.kit.put(layer, layer_at, Vec2::ONE);
        if let Ok(mut visibility) = parts.views.get_mut(layer) {
            visibility.set_if_neq(Visibility::Inherited);
        }
    }

    let app = &*app;
    let Some(list) = &app.page.yours.list else { return };
    let place = |slot: usize| plan.listed((slot % columns) as f32, (slot / columns) as f32);
    let rows = plan.rows(view);
    let wanted = (rows.start * columns).min(count)..(rows.end * columns).min(count);

    // Another filter: cards that remain move to their new places. After a new answer from Steam the indices differ, and
    // cards with other content are built again.
    let all = app.achieved();
    memory.cards.retain_mut(|card| {
        if all.get(card.at) != card.one.as_ref() {
            let Some(at) = all.iter().position(|one| Some(one) == card.one.as_ref()) else {
                card.copies.drain(..).for_each(|copy| parts.kit.commands.entity(copy).despawn());
                return false;
            };
            card.at = at;
        }
        if list.shown.get(card.slot) != Some(&card.at) {
            let Some(slot) = list.shown.iter().position(|at| *at == card.at).filter(|slot| wanted.contains(slot))
            else {
                card.copies.drain(..).for_each(|copy| parts.kit.commands.entity(copy).despawn());
                return false;
            };
            let way = place(card.slot).min - place(slot).min;
            (card.way[0].at, card.way[1].at) = (card.way[0].at + way.x, card.way[1].at + way.y);
            card.slot = slot;
            parts.kit.commands.entity(card.copies[0]).insert(Click(Action::Yours(Spot::Listed(slot))));
        }
        let near = card.slot + columns >= wanted.start && card.slot < wanted.end + columns;
        if !near {
            card.copies.drain(..).for_each(|copy| parts.kit.commands.entity(copy).despawn());
        }
        near
    });
    let mut made = 0;
    let shown_before = first || motion.list.at < 0.6;
    for slot in wanted {
        if made == AT_ONCE {
            break;
        }
        let at = list.shown[slot];
        if memory.cards.iter().any(|card| card.at == at) {
            continue;
        }
        let mut card = spawn(&mut parts.kit.commands, set, app, at, slot, place(slot).size(), pixels(unit));
        // Pictures that were already on the page move here.
        if shown_before && let Some(from) = icons.0.get(&at) {
            let to = place(slot).min + PADDING + ICON / 2.0;
            let way = from.center() - to + Vec2::new(0.0, view);
            card.way = [Spring::rest(way.x), Spring::rest(way.y)];
            card.size = Spring::rest(from.width() / ICON);
        }
        memory.cards.push(card);
        made += 1;
    }

    // The area that the plate can cover in this frame, between its old place and its target.
    let goal = plan.listed(column, row);
    let goal = moved(goal, layer_at);
    let seen = sizes.get(nodes.plate).ok().zip(parts.kit.poses.get(nodes.plate).ok());
    let seen = seen.map(|(node, pose)| Rect::from_corners(pose.at, pose.at + node.size * node.inverse_scale_factor));
    let reach = seen.filter(|seen| !seen.is_empty()).map_or(goal, |seen| seen.union(goal)).inflate(CLOSE);
    let mut darkened = 0;

    let today = Date::today();
    let news = memory.revision != app.revision;
    memory.revision = app.revision;
    for card in &mut memory.cards {
        card.way.iter_mut().for_each(|way| way.follow(0.0, parts.kit.still.feel(Feel::NORMAL), dt));
        card.size.follow(1.0, parts.kit.still.feel(Feel::NORMAL), dt);
        card.seen.follow(1.0, Feel::QUICK, dt);
        let to = place(card.slot).min;
        let way = Vec2::new(card.way[0].at, card.way[1].at);
        // Only the picture flies in. The card itself moves when a filter changes.
        let flies = (card.size.at - 1.0).abs() > 0.001;
        let top = to.y + layer_at.y;
        let hidden = ((LIST - top) / GONE).clamp(0.0, 1.0);
        for (index, &copy) in card.copies.iter().enumerate() {
            let picture = index == 1;
            // The frame is smaller than the card and in its corner.
            let corner = if picture { Vec2::splat(PADDING) } else { Vec2::ZERO };
            let wanted = to + corner + if picture || !flies { way } else { Vec2::ZERO };
            parts.kit.put(copy, wanted, Vec2::splat(if picture { card.size.at } else { 1.0 }));
            parts.kit.fade(copy, (1.0 - hidden) * if picture && flies { 1.0 } else { card.seen.at.clamp(0.0, 1.0) });
        }
        let focused = card.slot == chosen && !above;
        if focused && app.page.tap {
            parts.kit.tap(card.copies[0]);
        }
        parts.give_way(&card.copies);
        // Dark text is only visible on the plate, so elsewhere it would only cost time.
        let near = (card.slot / columns).abs_diff(chosen / columns) <= NEAR;
        if let Some(&dark) = card.copies.get(2) {
            if !near {
                parts.kit.commands.entity(dark).despawn();
                card.copies.truncate(2);
                card.about.truncate(1);
            } else if let Ok(mut view) = parts.views.get_mut(dark) {
                let place = Rect::from_corners(to + layer_at, to + layer_at + goal.size());
                let touched = !place.intersect(reach).is_empty();
                view.set_if_neq(if touched { Visibility::Inherited } else { Visibility::Hidden });
            }
        } else if near && (focused || darkened < AT_ONCE) {
            let (dark, about) = darken(&mut parts.kit.commands, set, app, card.at, goal.size());
            card.copies.push(dark);
            card.about.push(about);
            darkened += 1;
            // The line below the name may be outdated.
            memory.revision = u64::MAX;
        }
        if news {
            let Some(one) = app.achieved().get(card.at) else { continue };
            let path = app.page.yours.picture(one);
            if let Ok(mut picture) = parts.pictures.get_mut(card.picture)
                && picture.path() != path
            {
                picture.set(path.cloned());
            }
            // If only unlocked ones are listed, the day says more.
            let day = one.when.filter(|_| focused && list.filter == Filter::Unlocked);
            let about = match day {
                Some(when) => words::day(Date::of(when), today),
                None => items::caption(app, card.at).1,
            };
            for &node in &card.about {
                if parts.abouts.get(node).is_ok_and(|cut| cut.full() != about) {
                    parts.write(node, &about);
                    parts.kit.commands.entity(node).insert(Cut::new(about.as_str()));
                }
            }
        }
    }

    motion.focus = (!above && count > 0).then(|| {
        let press = memory.cards.iter().find(|card| card.slot == chosen);
        let press = press.map_or(1.0, |card| parts.kit.press(card.copies[0]));
        Focus { item: (Strip::Yours, LISTED + chosen), place: goal, radius: RADIUS, press }
    });
}

/// A node of the size of a card, with vertically centred content.
fn body(size: Vec2) -> Node {
    Node {
        border_radius: BorderRadius::all(px(RADIUS)),
        align_items: AlignItems::Center,
        ..at(0.0, 0.0, size.x, size.y)
    }
}

fn spawn(commands: &mut Commands, set: Set, app: &App, at: usize, slot: usize, size: Vec2, pixels: u32) -> Card {
    let one = app.achieved().get(at);
    let unlocked = one.is_some_and(|one| one.unlocked);
    let glass = Paint(if unlocked { GLASS } else { GLASS.with_alpha(0.022) });
    let light = commands
        .spawn((
            body(size),
            BackgroundColor(Color::NONE),
            glass,
            Press::default(),
            Click(Action::Yours(Spot::Listed(slot))),
            Fade(0.0),
            ChildOf(set.light),
        ))
        .id();
    let step_back = if unlocked { 1.0 } else { LOCKED };
    let soft = FAINT.with_alpha(FAINT.alpha() * step_back);
    let about = write(commands, light, app, at, [theme::WHITE.with_alpha(step_back), soft, theme::WHITE]);
    let path = one.and_then(|one| app.page.yours.picture(one)).cloned();
    let (frame, image) = framed(Rect::from_corners(Vec2::ZERO, Vec2::splat(ICON)), path, pixels);
    let frame = commands.spawn((frame, Fade(0.0), Pickable::IGNORE, ChildOf(set.above))).id();
    let picture = commands.spawn((image, ChildOf(frame))).id();
    Card {
        at,
        slot,
        one: one.cloned(),
        copies: vec![light, frame],
        picture,
        about: vec![about],
        way: default(),
        size: Spring::rest(1.0),
        seen: Spring::rest(0.0),
    }
}

/// The dark text of a card for the white plate. Returns it, and its line below the name.
fn darken(commands: &mut Commands, set: Set, app: &App, at: usize, size: Vec2) -> (Entity, Entity) {
    let parts = (body(size), Pose::default(), Fade(0.0), Visibility::Hidden, Pickable::IGNORE, ChildOf(set.dark));
    let dark = commands.spawn(parts).id();
    (dark, write(commands, dark, app, at, [theme::DARK, FAINT_DARK, theme::DARK]))
}

/// Writes the text of a card, in the colours of the name, the line below it, and the share of players. Returns the line
/// below the name.
fn write(
    commands: &mut Commands,
    card: Entity,
    app: &App,
    at: usize,
    [name_ink, soft, share_ink]: [Color; 3],
) -> Entity {
    let (name, about) = items::caption(app, at);
    let share = app.achieved().get(at).and_then(|one| one.share).map(words::percent).unwrap_or_default();
    let column = Node {
        position_type: PositionType::Absolute,
        left: px(PADDING + ICON + 20.0),
        right: px(SHARE),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: px(2),
        overflow: Overflow::clip(),
        ..default()
    };
    let column = commands.spawn((column, Pickable::IGNORE, ChildOf(card))).id();
    commands.spawn((label(name.as_str(), 25.0, 700, name_ink), Cut::new(name.as_str()), ChildOf(column)));
    let line = commands.spawn((label(about.as_str(), 20.0, 500, soft), Cut::new(about.as_str()), ChildOf(column))).id();
    let end = Node { position_type: PositionType::Absolute, right: px(26), ..default() };
    commands.spawn((label(share, 24.0, 700, share_ink), end, ChildOf(card)));
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_keeps_the_focus_in_view() {
        let plan = Plan::new(Vec2::new(2544.0, 1044.0), true);
        let (end, _) = plan.scrolled(0.0, 240);
        assert_eq!(within(&plan, 4, 240, 0.0), 4);
        let mut at = 4;
        for scroll in (0..end as usize).step_by(37).chain((0..end as usize).step_by(37).rev()) {
            let scroll = scroll as f32;
            at = within(&plan, at, 240, scroll);
            let place = plan.listed(0.0, (at / 3) as f32);
            assert_eq!(at % 3, 1);
            assert!(place.min.y - scroll > LIST - 2.0 && place.max.y - scroll < plan.end() + 2.0, "{scroll} {at}");
        }
    }
}
