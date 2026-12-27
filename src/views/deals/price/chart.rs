//! What the game has cost since onlauncher first saw it: a stepped line, the lowest price ever as a dotted one, and
//! the wished price in green. It draws itself from left to right.
use super::{BELOW, LEFT, Layout, Root, Screen};
use crate::{
    motion::{Feel, Spring, Still},
    parts::{Fade, Flow, Paint, Pose, at, filling, label, pill},
    state::{App, prices::Part},
    theme::{self},
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use onlauncher_core::{
    history::Date,
    meta::deals::{self, History, Money, Prices},
};

const HEIGHT: f32 = 190.0;
const THICK: f32 = 5.0;
const BUBBLE: f32 = 540.0;
const CORNER: f32 = 14.0;
const GREEN: Color = Color::srgb(0.373, 0.843, 0.529);
const YEAR: u64 = 365 * 24 * 60 * 60;

struct Parts {
    root: Entity,
    /// Cuts the line off where it has got to, and holds the picture.
    window: Entity,
    line: Entity,
    dot: Entity,
    wish: Entity,
    bubble: Entity,
}

#[derive(Default)]
pub struct Memory {
    root: Root,
    parts: Option<Parts>,
    drawn: Spring,
    dot: [Spring; 2],
    wish: Spring,
    wished: Spring,
    bubble: Spring,
    said: String,
}

/// Turns times and amounts into places.
struct Scale {
    from: u64,
    until: u64,
    low: u64,
    high: u64,
    width: f32,
}

impl Scale {
    fn new(history: &History, lowest: Option<&Money>, width: f32) -> Option<Self> {
        let (first, last) = history.points.first().zip(history.points.last())?;
        let from = first.from.max(last.until.saturating_sub(YEAR));
        let shown = history.points.iter().filter(|point| point.until >= from).map(|point| point.now);
        let all = || shown.clone().chain(lowest.map(|lowest| lowest.cents));
        let (low, high) = (all().min()?, all().max()?);
        Some(Self { from, until: last.until.max(from + 1), low, high, width })
    }

    fn x(&self, time: u64) -> f32 {
        (time.saturating_sub(self.from) as f32 / (self.until - self.from) as f32).min(1.0) * self.width
    }

    /// Down from the top. Everything stays inside.
    fn y(&self, cents: u64) -> f32 {
        let part = (cents as f32 - self.low as f32) / (self.high - self.low).max(1) as f32;
        let edge = THICK * 2.0;
        if self.high == self.low { HEIGHT / 2.0 } else { edge + (1.0 - part.clamp(0.0, 1.0)) * (HEIGHT * 0.62 - edge) }
    }
}

fn lowest(prices: &Prices) -> Option<&Money> {
    let same = |money: &&Money| money.currency == prices.history.currency;
    prices.lowest.iter().filter(|lowest| !lowest.us_only).map(|lowest| &lowest.price).find(same)
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    layout: Res<Layout>,
    app: Res<App>,
    screens: Query<(Entity, &Screen)>,
    mut images: ResMut<Assets<Image>>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut fades: Query<&mut Fade>,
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
    let prices = sheet.known().filter(|_| sheet.charts());
    let Some(prices) = prices else {
        if let Some(parts) = memory.parts.take()
            && let Ok(mut flow) = flows.get_mut(parts.root)
        {
            flow.leave(0, Vec2::ZERO);
        }
        return;
    };
    let history = &prices.history;
    let Some(scale) = Scale::new(history, lowest(prices), layout.room().floor()) else { return };
    if memory.parts.is_none() {
        memory.parts = Some(spawn(&mut commands, &mut images, root, prices, &scale, layout.unit));
        memory.drawn = Spring::rest(0.0);
        let last = history.points.last().map_or(0, |point| point.now);
        memory.dot = [Spring::rest(scale.width), Spring::rest(scale.y(last))];
        return;
    }
    let Some(parts) = &memory.parts else { return };
    memory.drawn.follow(1.0, still.feel(Feel::SOFT), dt);
    let hidden = (1.0 - memory.drawn.at.clamp(0.0, 1.0)) * (scale.width + 20.0);
    for (part, x) in [(parts.window, -hidden), (parts.line, hidden)] {
        if let Ok(mut pose) = poses.get_mut(part) {
            pose.set_if_neq(Pose::at(x, 0.0));
        }
    }

    // The dot is where the price is now, or what is looked at.
    let walks = sheet.part == Part::Chart && !app.menu;
    let last = history.points.len() - 1;
    let point = &history.points[if walks { sheet.point.min(last) } else { last }];
    let end = point.until.max(scale.from);
    let middle = if walks { scale.x(point.from.max(scale.from) / 2 + end / 2) } else { scale.x(end) };
    memory.dot[0].follow(middle, still.feel(Feel::QUICK), dt);
    memory.dot[1].follow(scale.y(point.now), still.feel(Feel::QUICK), dt);
    let dot = Vec2::new(memory.dot[0].at, memory.dot[1].at);
    let landed = (memory.drawn.at * 6.0 - 5.0).clamp(0.0, 1.0);
    if let Ok(mut pose) = poses.get_mut(parts.dot) {
        pose.set_if_neq(Pose { at: dot, scale: Vec2::splat(1.5 - 0.5 * landed), ..default() });
    }
    if let Ok(mut fade) = fades.get_mut(parts.dot) {
        fade.set_if_neq(Fade(landed));
    }

    let target = sheet.wished.as_ref().or_else(|| app.wish(&sheet.title, sheet.appid)?.target.as_ref());
    let target = target.filter(|target| target.currency == history.currency);
    memory.wished.follow(target.is_some() as u8 as f32, Feel::QUICK, dt);
    if let Some(target) = target {
        if memory.wished.at < 0.02 {
            memory.wish = Spring::rest(scale.y(target.cents));
        }
        // It may be lower than anything so far.
        let below = scale.low.saturating_sub(target.cents) as f32 / scale.low.max(1) as f32;
        memory.wish.follow(scale.y(target.cents) + below * HEIGHT * 0.34, still.feel(Feel::QUICK), dt);
    }
    if let (Ok(mut pose), Ok(mut fade)) = (poses.get_mut(parts.wish), fades.get_mut(parts.wish)) {
        pose.set_if_neq(Pose::at(0.0, memory.wish.at));
        fade.set_if_neq(Fade(memory.wished.at.clamp(0.0, 1.0)));
    }

    memory.bubble.follow(walks as u8 as f32, Feel::QUICK, dt);
    if walks {
        let price = Money::new(point.now, &history.currency);
        let days = (deals::day(point.from), deals::day(point.until));
        let words = if days.0 == days.1 {
            format!("{price} on Steam, {}", days.0)
        } else {
            format!("{price} on Steam, {} to {}", days.0, days.1)
        };
        if memory.said != words {
            commands.entity(parts.bubble).despawn_related::<Children>();
            commands.entity(parts.bubble).with_child(label(words.clone(), 21.0, 600, theme::DARK));
            memory.said = words;
        }
    }
    if let (Ok(mut pose), Ok(mut fade)) = (poses.get_mut(parts.bubble), fades.get_mut(parts.bubble)) {
        let x = (dot.x - BUBBLE / 2.0).clamp(0.0, (scale.width - BUBBLE).max(0.0));
        pose.set_if_neq(Pose::at(x, dot.y - 66.0));
        fade.set_if_neq(Fade(memory.bubble.at.clamp(0.0, 1.0)));
    }
}

fn spawn(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    screen: Entity,
    prices: &Prices,
    scale: &Scale,
    unit: f32,
) -> Parts {
    let root = commands
        .spawn((at(LEFT, BELOW, scale.width, 240.0), Flow::arrive(5, Vec2::ZERO), Pickable::IGNORE, ChildOf(screen)))
        .id();
    // Room for the thick line at the ends.
    let node = Node { overflow: Overflow::clip(), ..at(-10.0, 0.0, scale.width + 20.0, HEIGHT) };
    let window = commands.spawn((node, Pose::at(-scale.width - 20.0, 0.0), Pickable::IGNORE, ChildOf(root))).id();
    let line = commands.spawn((filling(), Pose::at(scale.width + 20.0, 0.0), Pickable::IGNORE, ChildOf(window))).id();
    let size =
        UVec2::new(((scale.width + 20.0) * unit).round().max(1.0) as u32, (HEIGHT * unit).round().max(1.0) as u32);
    let bytes = pixels(&path(&prices.history, scale), size, unit, lowest(prices).map(|lowest| scale.y(lowest.cents)));
    let extent = Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 };
    let image =
        Image::new(extent, TextureDimension::D2, bytes, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    let picture =
        ImageNode { image: images.add(image), image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() };
    commands.spawn((picture, filling(), Paint(Color::WHITE), Pickable::IGNORE, ChildOf(line)));

    for (x, name) in months(scale) {
        commands.spawn((label(name, 20.0, 500, theme::SOFT), ChildOf(root))).insert(at(x, HEIGHT + 14.0, 140.0, 26.0));
    }
    let wish = (pill(at(0.0, -1.5, scale.width, 3.0), GREEN), Fade(0.0), Pickable::IGNORE, ChildOf(root));
    let wish = commands.spawn(wish).id();
    let ring = Node { border: px(4).all(), ..at(-13.0, -13.0, 26.0, 26.0) };
    let dot = (
        pill(ring, theme::WHITE),
        BorderColor::all(Color::NONE),
        crate::parts::Line(theme::DARK),
        Fade(0.0),
        Pickable::IGNORE,
        ChildOf(root),
    );
    let dot = commands.spawn(dot).id();
    let node =
        Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..at(0.0, 0.0, BUBBLE, 44.0) };
    let bubble = commands.spawn((pill(node, theme::WHITE), Fade(0.0), Pickable::IGNORE, ChildOf(root))).id();
    Parts { root, window, line, dot, wish, bubble }
}

/// Where months start, as long as there is room for their names.
fn months(scale: &Scale) -> Vec<(f32, String)> {
    let day = 24 * 60 * 60;
    let mut found: Vec<(f32, String)> = vec![(0.0, String::new())];
    let mut time = scale.from;
    let name = |time| deals::day(time).split(' ').nth(1).unwrap_or_default().to_owned();
    found[0].1 = name(time);
    while time < scale.until {
        time += day;
        let x = scale.x(time);
        if Date::of(time).day == 1 && found.last().is_some_and(|(last, _)| x - last > 130.0) && x < scale.width - 90.0 {
            found.push((x, name(time)));
        }
    }
    found
}

/// The line, with corners as many short pieces.
fn path(history: &History, scale: &Scale) -> Vec<Vec2> {
    let mut steps: Vec<Vec2> = vec![];
    let shown: Vec<_> = history.points.iter().filter(|point| point.until >= scale.from).collect();
    for (index, point) in shown.iter().enumerate() {
        let y = scale.y(point.now);
        // Nobody looked in between, so the old price is taken to have stayed.
        let end = shown.get(index + 1).map_or(point.until, |next| next.from);
        steps.push(Vec2::new(scale.x(point.from), y));
        steps.push(Vec2::new(scale.x(end), y));
    }
    steps.dedup_by(|a, b| a.distance(*b) < 0.5);
    let mut line = vec![];
    for (index, &at) in steps.iter().enumerate() {
        let around = index.checked_sub(1).and_then(|before| steps.get(before)).zip(steps.get(index + 1));
        let Some((&before, &after)) = around else {
            line.push(at);
            continue;
        };
        let round = CORNER.min(before.distance(at) / 2.0).min(after.distance(at) / 2.0);
        let (from, to) =
            (at + (before - at).normalize_or_zero() * round, at + (after - at).normalize_or_zero() * round);
        for step in 0..=6 {
            let t = step as f32 / 6.0;
            line.push(from.lerp(at, t).lerp(at.lerp(to, t), t));
        }
    }
    line
}

/// Draws the line and the light below it, white on nothing. `low` is the height of the dotted line.
fn pixels(line: &[Vec2], size: UVec2, unit: f32, low: Option<f32>) -> Vec<u8> {
    let (wide, high) = (size.x as usize, size.y as usize);
    let mut ink = vec![0.0_f32; wide * high];
    let place = |at: Vec2| (at + Vec2::new(10.0, 0.0)) * unit;
    let half = THICK / 2.0 * unit;
    // The height of the line above every column, for what is below it.
    let mut tops = vec![f32::MAX; wide];
    for pair in line.windows(2) {
        let (a, b) = (place(pair[0]), place(pair[1]));
        let (low, high_corner) = (a.min(b) - half - 1.0, a.max(b) + half + 1.0);
        let way = b - a;
        let columns = low.x.max(0.0) as usize..(high_corner.x.max(0.0) as usize + 1).min(wide);
        for y in low.y.max(0.0) as usize..(high_corner.y.max(0.0) as usize + 1).min(high) {
            for x in columns.clone() {
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let along = ((at - a).dot(way) / way.length_squared().max(0.001)).clamp(0.0, 1.0);
                let part = (half + 0.5 - at.distance(a + way * along)).clamp(0.0, 1.0);
                let ink = &mut ink[y * wide + x];
                *ink = ink.max(part);
            }
        }
        let from = a.x.max(0.0) as usize;
        for (x, top) in tops.iter_mut().enumerate().take(b.x.max(0.0) as usize + 1).skip(from) {
            let along = ((x as f32 + 0.5 - a.x) / way.x.max(0.001)).clamp(0.0, 1.0);
            *top = top.min(a.y + way.y * along);
        }
    }
    let mut bytes = vec![0; wide * high * 4];
    for y in 0..high {
        for x in 0..wide {
            let at = y as f32 + 0.5;
            let below = if at > tops[x] { 0.075 * (1.0 - at / high as f32).max(0.0) } else { 0.0 };
            let inside = (10.0 * unit..wide as f32 - 10.0 * unit).contains(&(x as f32));
            let dotted =
                inside && low.is_some_and(|low| (at - low * unit).abs() < unit && (x as f32 / unit) % 11.0 < 4.0);
            let alpha = ink[y * wide + x].max(below).max(if dotted { 0.6 } else { 0.0 });
            // So faint a light would show its steps as stripes.
            let grain = ((x * 13 + y * 7) % 16) as f32 / 16.0;
            bytes[(y * wide + x) * 4..][..4].copy_from_slice(&[255, 255, 255, (alpha * 255.0 + grain).floor() as u8]);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::meta::deals::Point;

    const DAY: u64 = 24 * 60 * 60;

    fn history(prices: &[(u64, u64, u64)]) -> History {
        let points =
            prices.iter().map(|&(from, until, now)| Point { from: from * DAY, until: until * DAY, now, normal: 2000 });
        History { currency: "EUR".into(), points: points.collect() }
    }

    #[test]
    fn the_line_stays_inside_and_goes_forward() {
        for prices in [
            vec![(100, 130, 2000), (131, 140, 999), (141, 190, 2000)],
            vec![(100, 108, 500)],
            vec![(1, 900, 700), (901, 902, 0)],
        ] {
            let history = history(&prices);
            let scale = Scale::new(&history, Some(&Money::new(400, "EUR")), 1000.0).unwrap();
            let line = path(&history, &scale);
            assert!(line.len() > 1);
            assert!(
                line.iter().all(|at| (-0.1..=1000.1).contains(&at.x) && (THICK..=HEIGHT - THICK).contains(&at.y)),
                "{line:?}"
            );
            assert!(line.windows(2).all(|pair| pair[1].x >= pair[0].x - 0.01));
            let size = UVec2::new(1020, 190);
            let bytes = pixels(&line, size, 1.0, Some(100.0));
            assert_eq!(bytes.len(), (size.x * size.y * 4) as usize);
            assert!(bytes.iter().skip(3).step_by(4).any(|alpha| *alpha == 255));
            let months = months(&scale);
            assert!(
                months.windows(2).all(|pair| pair[1].0 - pair[0].0 > 100.0)
                    && months.iter().all(|(_, name)| !name.is_empty())
            );
        }
    }
}
