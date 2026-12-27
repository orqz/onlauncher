//! All achievements, in cards that are built near the view only, and the filters above them.
use super::{
    super::{
        Focus, Motion, Nodes,
        place::{EDGE, HEAD, RIGHT, TOP},
    },
    LISTED, Parts, RISE, Set,
    draw::{FAINT, FAINT_DARK, GLASS, Icons, framed, pixels},
    items,
    place::{CARD, LIST, Plan},
    words,
};
use crate::{
    input::{Click, Scroll},
    motion::{Feel, ScrollView, Spring, Still, snap, stretch},
    parts::{Covered, Fade, Flow, Paint, Pose, Press, at, dark_pill, filling, label, plate},
    state::{Action, App, Filter, Spot, Strip},
    theme,
    views::parts::Cut,
};
use bevy::prelude::*;
use onlauncher_core::{achievements::Achievement, history::Date};

/// New cards in one frame.
const AT_ONCE: usize = 4;
const RADIUS: f32 = 26.0;
/// Between the edge of a card and its picture, and the picture itself.
const PADDING: f32 = 12.0;
const ICON: f32 = CARD - 2.0 * PADDING;
/// Room for how many players have it.
const SHARE: f32 = 110.0;
/// Locked ones step back.
const LOCKED: f32 = 0.42;
/// A card is gone this far above its first place, so that it never lies under the filters.
const GONE: f32 = 40.0;

/// Rows around the focus that the plate can reach soon. Only these have dark words.
const NEAR: usize = 2;
/// How close the plate comes to a card before its dark words show. Less than the space between two cards.
const CLOSE: f32 = 12.0;

struct Card {
    /// Its place in the answer from Steam, and in the list.
    at: usize,
    slot: usize,
    /// What it was made for.
    one: Option<Achievement>,
    /// The card, the frame of its picture, and near the plate also the dark words.
    copies: Vec<Entity>,
    picture: Entity,
    /// The line below the name, light and maybe dark.
    about: Vec<Entity>,
    /// Way left to its place, and how much larger it still is.
    way: [Spring; 2],
    size: Spring,
    seen: Spring,
}

#[derive(Default)]
pub struct Memory {
    cards: Vec<Card>,
    view: ScrollView,
    /// What the cards were made for.
    game: String,
    plan: Option<Plan>,
    revision: u64,
}

/// The place that is in focus after the wheel moved the list: the same one while it can be seen, or the closest.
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
    time: Res<Time>,
    still: Res<Still>,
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
    let dt = time.delta_secs().min(0.05);
    let open = motion.open && app.listing();
    if !open {
        if motion.list.at > 0.01 && motion.game == memory.game {
            // The cards stay as they are while they fade.
            let at = Vec2::new(0.0, -memory.view.at() + motion.far * (1.0 - motion.list.at.clamp(0.0, 1.0)) * RISE);
            set.all().into_iter().for_each(|layer| parts.put(layer, at));
            return;
        }
        for mut card in memory.cards.drain(..) {
            card.copies.drain(..).for_each(|copy| parts.commands.entity(copy).despawn());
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
            card.copies.drain(..).for_each(|copy| parts.commands.entity(copy).despawn());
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
            // Pictures are fetched around the focus.
            app.touch();
        }
        memory.view.stay(plan.scrolled((chosen / columns) as f32, count).1);
    }
    let last_row = count.saturating_sub(1) / columns;
    let row = ((chosen / columns) as f32 + lean.y).clamp(0.0, last_row as f32);
    let column = ((chosen % columns) as f32 + lean.x).clamp(0.0, (columns - 1) as f32);
    memory.view.follow(plan.scrolled(row, count).1, still.feel(Feel::from(17.0)), dt);
    // A shorter list ends earlier.
    if memory.view.at() > end + 0.5 {
        memory.view.scroll(0.0, end);
    }
    let view = snap(memory.view.at(), unit);
    let rise = motion.far * (1.0 - motion.list.at.clamp(0.0, 1.0)) * RISE;
    let layer_at = Vec2::new(0.0, rise - view);
    for layer in set.all() {
        parts.put(layer, layer_at);
        if let Ok(mut visibility) = parts.views.get_mut(layer) {
            visibility.set_if_neq(Visibility::Inherited);
        }
    }

    let app = &*app;
    let Some(list) = &app.page.yours.list else { return };
    let place = |slot: usize| plan.listed((slot % columns) as f32, (slot / columns) as f32);
    let rows = plan.rows(view);
    let wanted = (rows.start * columns).min(count)..(rows.end * columns).min(count);

    // Another filter: what is still there goes to its new place.
    // A new answer from Steam has other places, and a card that says something else is made again.
    let all = app.achieved();
    memory.cards.retain_mut(|card| {
        if all.get(card.at) != card.one.as_ref() {
            let Some(at) = all.iter().position(|one| Some(one) == card.one.as_ref()) else {
                card.copies.drain(..).for_each(|copy| parts.commands.entity(copy).despawn());
                return false;
            };
            card.at = at;
        }
        if list.shown.get(card.slot) != Some(&card.at) {
            let Some(slot) = list.shown.iter().position(|at| *at == card.at).filter(|slot| wanted.contains(slot))
            else {
                card.copies.drain(..).for_each(|copy| parts.commands.entity(copy).despawn());
                return false;
            };
            let way = place(card.slot).min - place(slot).min;
            (card.way[0].at, card.way[1].at) = (card.way[0].at + way.x, card.way[1].at + way.y);
            card.slot = slot;
            parts.commands.entity(card.copies[0]).insert(Click(Action::Yours(Spot::Listed(slot))));
        }
        let near = card.slot + columns >= wanted.start && card.slot < wanted.end + columns;
        if !near {
            card.copies.drain(..).for_each(|copy| parts.commands.entity(copy).despawn());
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
        let mut card = spawn(&mut parts.commands, set, app, at, slot, place(slot).size(), pixels(unit));
        // The pictures that were on the page before come along.
        if shown_before && let Some(from) = icons.0.get(&at) {
            let to = place(slot).min + PADDING + ICON / 2.0;
            let way = from.center() - to + Vec2::new(0.0, view);
            card.way = [Spring::rest(way.x), Spring::rest(way.y)];
            card.size = Spring::rest(from.width() / ICON);
        }
        memory.cards.push(card);
        made += 1;
    }

    // Where the plate can be in this frame: on its way from where it was to where it goes.
    let goal = plan.listed(column, row);
    let goal = Rect { min: goal.min + layer_at, max: goal.max + layer_at };
    let seen = sizes.get(nodes.plate).ok().zip(parts.poses.get(nodes.plate).ok());
    let seen = seen.map(|(node, pose)| Rect::from_corners(pose.at, pose.at + node.size * node.inverse_scale_factor));
    let reach = seen.filter(|seen| !seen.is_empty()).map_or(goal, |seen| seen.union(goal)).inflate(CLOSE);
    let mut darkened = 0;

    let today = Date::today();
    let news = memory.revision != app.revision;
    memory.revision = app.revision;
    for card in &mut memory.cards {
        card.way.iter_mut().for_each(|way| way.follow(0.0, still.feel(Feel::NORMAL), dt));
        card.size.follow(1.0, still.feel(Feel::NORMAL), dt);
        card.seen.follow(1.0, Feel::QUICK, dt);
        let to = place(card.slot).min;
        let way = Vec2::new(card.way[0].at, card.way[1].at);
        // Only the picture flies in. The card itself moves when a filter changes.
        let flies = (card.size.at - 1.0).abs() > 0.001;
        let top = to.y + layer_at.y;
        let hidden = ((LIST - top) / GONE).clamp(0.0, 1.0);
        for (index, &copy) in card.copies.iter().enumerate() {
            let picture = index == 1;
            // The frame is smaller than the card and lies in its corner.
            let corner = if picture { Vec2::splat(PADDING) } else { Vec2::ZERO };
            let wanted = to + corner + if picture || !flies { way } else { Vec2::ZERO };
            if let Ok(mut pose) = parts.poses.get_mut(copy) {
                let scale = Vec2::splat(if picture { card.size.at } else { 1.0 });
                if pose.at != wanted || pose.scale != scale {
                    (pose.at, pose.scale) = (wanted, scale);
                }
            }
            parts.fade(copy, (1.0 - hidden) * if picture && flies { 1.0 } else { card.seen.at.clamp(0.0, 1.0) });
        }
        let focused = card.slot == chosen && !above;
        if focused
            && app.page.tap
            && let Ok(mut press) = parts.presses.get_mut(card.copies[0])
        {
            press.tap();
        }
        parts.give_way(&card.copies);
        // Dark words show only on the plate, so elsewhere they would cost time for nothing.
        let near = (card.slot / columns).abs_diff(chosen / columns) <= NEAR;
        if let Some(&dark) = card.copies.get(2) {
            if !near {
                parts.commands.entity(dark).despawn();
                card.copies.truncate(2);
                card.about.truncate(1);
            } else if let Ok(mut view) = parts.views.get_mut(dark) {
                let place = Rect::from_corners(to + layer_at, to + layer_at + goal.size());
                let touched = !place.intersect(reach).is_empty();
                view.set_if_neq(if touched { Visibility::Inherited } else { Visibility::Hidden });
            }
        } else if near && (focused || darkened < AT_ONCE) {
            let (dark, about) = darken(&mut parts.commands, set, app, card.at, goal.size());
            card.copies.push(dark);
            card.about.push(about);
            darkened += 1;
            // The line below the name may say something else by now.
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
            // Among those that are all unlocked, the day tells more.
            let day = one.when.filter(|_| focused && list.filter == Filter::Unlocked);
            let about = match day {
                Some(when) => words::day(Date::of(when), today),
                None => items::caption(app, card.at).1,
            };
            for &node in &card.about {
                if parts.abouts.get(node).is_ok_and(|cut| cut.full() != about) {
                    parts.write(node, &about);
                    parts.commands.entity(node).insert(Cut::new(about.as_str()));
                }
            }
        }
    }

    motion.focus = (!above && count > 0).then(|| {
        let press = memory.cards.iter().find(|card| card.slot == chosen);
        let press = press.and_then(|card| parts.poses.get(card.copies[0]).ok()).map_or(1.0, |pose| pose.press);
        Focus { item: (Strip::Yours, LISTED + chosen), place: goal, radius: RADIUS, press }
    });
}

/// A node of the size of a card, with what is in it in the middle of its height.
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

/// The words of a card for the white plate. Returns them, and their line below the name.
fn darken(commands: &mut Commands, set: Set, app: &App, at: usize, size: Vec2) -> (Entity, Entity) {
    let parts = (body(size), Pose::default(), Fade(0.0), Visibility::Hidden, Pickable::IGNORE, ChildOf(set.dark));
    let dark = commands.spawn(parts).id();
    (dark, write(commands, dark, app, at, [theme::DARK, FAINT_DARK, theme::DARK]))
}

/// Writes what a card says, in the colours of the name, the line below it, and how many players have it. Returns the
/// line below the name.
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

// ---- Filters ----

const INSET: f32 = 6.0;
const HEIGHT: f32 = HEAD - 2.0 * INSET;
/// From the end of the logo to the filters.
const BEHIND: f32 = 20.0;
const ABOVE: Vec2 = Vec2::new(0.0, -150.0);
/// Width of the profile in the upper right corner, and room for words beside the filters.
const PROFILE: f32 = 356.0;
const EXPLAINED: f32 = 330.0;

#[derive(Default)]
pub struct Filters {
    /// The row, the plate, and the words behind the pill.
    parts: Option<[Entity; 3]>,
    items: Vec<Entity>,
    counts: [usize; 3],
    x: Spring,
    width: Spring,
    focus: Spring,
    placed: bool,
}

pub fn filters(
    time: Res<Time>,
    app: Res<App>,
    still: Res<Still>,
    motion: Res<Motion>,
    nodes: Res<Nodes>,
    sizes: Query<&ComputedNode>,
    mut shapes: Query<&mut Node>,
    mut parts: Parts,
    mut memory: Local<Filters>,
) {
    let memory = &mut *memory;
    let dt = time.delta_secs().min(0.05);
    let counts = app.list_counts();
    let Some(list) = app.page.yours.list.as_ref().filter(|_| motion.open && app.listing()) else {
        if let Some([root, ..]) = memory.parts.take() {
            parts.leave(root, ABOVE);
        }
        *memory = default();
        return;
    };
    let Some([root, plate, words]) = memory.parts.filter(|_| memory.counts == counts) else {
        if let Some([old, ..]) = memory.parts.take() {
            parts.commands.entity(old).despawn();
        }
        let (made, items) = spawn_filters(&mut parts.commands, nodes.window, counts);
        (memory.parts, memory.items, memory.counts, memory.placed) = (Some(made), items, counts, false);
        return;
    };
    let unit = motion.unit.max(0.01);
    let mut x = 0.0;
    let mut place = None;
    for (item, filter) in memory.items.iter().zip(Filter::ALL) {
        // Known one frame after the words were made.
        let width = sizes.get(*item).map_or(0.0, |node| node.size.x) / unit;
        if width <= 0.0 {
            return;
        }
        if filter == list.filter {
            place = Some((x, width));
        }
        x += width;
    }
    let Some((at, width)) = place else { return };
    let feel = still.feel(if memory.placed { Feel::QUICK } else { Feel::from(f32::INFINITY) });
    memory.placed = true;
    memory.x.follow(at, feel, dt);
    memory.width.follow(width, feel, dt);
    memory.focus.follow((list.above && !app.menu) as u8 as f32, Feel::QUICK, dt);
    if let Ok(mut node) = shapes.get_mut(plate)
        && node.width != px(memory.width.at)
    {
        node.width = px(memory.width.at);
    }
    let left = motion.head.max(EDGE) + BEHIND;
    if let Ok(mut node) = shapes.get_mut(root)
        && node.left != px(left)
    {
        node.left = px(left);
    }
    // A long logo leaves no room for the explanation.
    let room = motion.room.0.x - RIGHT - PROFILE - left - x - 2.0 * INSET;
    if let Ok(mut view) = parts.views.get_mut(words) {
        view.set_if_neq(if room > EXPLAINED { Visibility::Inherited } else { Visibility::Hidden });
    }
    let scale = stretch(memory.x.speed()).yx() * (1.0 + 0.05 * memory.focus.at);
    if let Ok(mut pose) = parts.poses.get_mut(plate) {
        let wanted = Pose { at: Vec2::new(memory.x.at, 0.0), scale, ..*pose };
        pose.set_if_neq(wanted);
    }
}

fn spawn_filters(commands: &mut Commands, window: Entity, counts: [usize; 3]) -> ([Entity; 3], Vec<Entity>) {
    let row = Node {
        position_type: PositionType::Absolute,
        left: px(EDGE),
        top: px(TOP),
        height: px(HEAD),
        column_gap: px(44),
        align_items: AlignItems::Center,
        ..default()
    };
    let root = commands.spawn((row, Flow::arrive(1, ABOVE), Pickable::IGNORE, ChildOf(window))).id();
    let node = Node { height: px(HEAD), padding: px(INSET).all(), flex_shrink: 0.0, ..default() };
    let pill = commands.spawn((dark_pill(node), ChildOf(root))).id();
    let inner = commands.spawn((Node { height: px(HEIGHT), ..default() }, Pickable::IGNORE, ChildOf(pill))).id();
    let mut items = vec![];
    let mut layer = |commands: &mut Commands, parent: Entity, dark: bool| {
        let color = if dark { theme::DARK } else { theme::MUTED };
        for (index, (filter, count)) in Filter::ALL.iter().zip(counts).enumerate() {
            let node = Node {
                height: px(HEIGHT),
                padding: px(26).horizontal(),
                column_gap: px(12),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            };
            let words = children![
                label(filter.name(), 23.0, 600, color),
                label(count.to_string(), 19.0, 600, color.with_alpha(0.62))
            ];
            let mut item = commands.spawn((node, words, ChildOf(parent)));
            if dark {
                item.insert(Pickable::IGNORE);
            } else {
                item.insert((Click(Action::Filter(index)), Press::default()));
                items.push(item.id());
            }
        }
    };
    layer(commands, inner, false);
    let plate = commands.spawn((plate(at(0.0, 0.0, 0.0, HEIGHT), HEIGHT / 2.0), ChildOf(inner))).id();
    let dark = Node { overflow: Overflow::clip(), ..filling() };
    let dark = commands.spawn((dark, Covered(plate), Pickable::IGNORE, ChildOf(inner))).id();
    layer(commands, dark, true);
    let words =
        commands.spawn((label("% of players who have it", 21.0, 600, FAINT), Visibility::Hidden, ChildOf(root))).id();
    ([root, plate, words], items)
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
