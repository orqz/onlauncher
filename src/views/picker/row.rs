//! The covers: a fan next to the question that turns into a row, spins through the white plate and stops at one.
use super::super::Screen;
use crate::{
    art::Art,
    motion::{Feel, Spring, smooth},
    parts::{Fade, Paint, Pose, Shade, at, centered, filling, fit, plate},
    picker::{FAN, Step},
    rest::Rest,
    rumble,
    sound::Cue,
    state::App,
    theme,
    views::kit::Kit,
    worker::Worker,
};
use bevy::{
    input::gamepad::GamepadRumbleRequest,
    prelude::*,
    reflect::TypePath,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use std::path::PathBuf;

const COVER: Vec2 = Vec2::new(340.0, 510.0);
/// Scale of the cover in the plate relative to the others, and how far the plate extends beyond it.
const GROWN: f32 = 420.0 / 340.0;
const EDGE: f32 = 12.0;
const RADIUS: f32 = 26.0;
/// Distance from one cover to the next, and the extra distance of those next to the plate.
const PITCH: f32 = 385.0;
const ASIDE: f32 = 36.0;
/// Seconds until it is slow enough to stop, and the distance in covers from which it does.
const RUN: f32 = 2.2;
const NEAR: f32 = 0.35;
/// The part of a run in which it speeds up.
const START: f32 = 0.07;
/// Shutter time of a camera, in seconds. The motion blur covers the distance moved in this time.
const SHUTTER: f32 = 1.0 / 48.0;
/// Size of the node relative to its cover. It has to contain the motion blur and the shadow.
const AROUND: Vec2 = Vec2::new(2.0, 1.3);
/// Nodes for covers. More than fit on the widest screen.
const NODES: usize = 15;

#[derive(ShaderType, Clone, Copy, Default, PartialEq)]
struct Look {
    cover: Vec4,
    light: Vec4,
    card: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Default)]
pub struct Smear {
    #[uniform(0)]
    look: Look,
    #[texture(1)]
    #[sampler(2)]
    art: Option<Handle<Image>>,
}

impl UiMaterial for Smear {
    fn fragment_shader() -> ShaderRef {
        "embedded://onlauncher/shaders/smear.wesl".into()
    }
}

pub fn plugin(app: &mut bevy::app::App) {
    app.add_plugins(UiMaterialPlugin::<Smear>::default());
}

struct Slot {
    node: Entity,
    /// The title, for games without a cover.
    words: Entity,
    title: Option<usize>,
    material: Handle<Smear>,
    depth: i32,
}

/// The movement of one run.
#[derive(Clone, Copy, Debug)]
struct Run {
    from: f32,
    stop: f32,
    age: f32,
    at: f32,
    /// Covers per second.
    speed: f32,
    landing: bool,
    /// Seconds since it stopped.
    rested: f32,
}

impl Run {
    fn new(from: f32, stop: f32) -> Self {
        Self { from, stop, age: 0.0, at: from, speed: 0.0, landing: false, rested: 0.0 }
    }

    /// The first part follows a curve that slows down. The last part is a soft spring, which goes a little too far and
    /// comes back.
    fn go(&mut self, dt: f32) {
        // Small steps, so that it moves the same at any frame rate.
        let steps = (dt / 0.002).ceil().max(1.0);
        for _ in 0..steps as usize {
            let dt = dt / steps;
            if self.landing {
                let pull = (self.stop - self.at) * 95.0 - self.speed * 10.5;
                self.speed += pull * dt;
                self.at += self.speed * dt;
            } else {
                self.age += dt;
                let before = self.at;
                let part = (self.age / RUN).min(1.0);
                let warm = (part + START * ((-part / START).exp() - 1.0)) / (1.0 - START);
                self.at = self.from + (self.stop - self.from) * (1.0 - (1.0 - warm.clamp(0.0, 1.0)).powi(3));
                self.speed = (self.at - before) / dt.max(1e-6);
                self.landing = self.stop - self.at <= NEAR;
            }
        }
        let still = self.landing && (self.stop - self.at).abs() < 0.004 && self.speed.abs() < 0.06;
        self.rested = if still { self.rested + dt } else { 0.0 };
        if still {
            (self.at, self.speed) = (self.stop, 0.0);
        }
    }
}

#[derive(Default)]
pub struct Memory {
    root: Option<Entity>,
    plate: Option<Entity>,
    slots: Vec<Slot>,
    run: Option<Run>,
    round: u32,
    /// From the fan to the row, and from the row to the art of the winner.
    fold: Spring,
    open: Spring,
    frame: Spring,
    /// Every cover pushes the plate a little.
    kick: Spring,
    /// The covers of the fan appear one after the other.
    fan: [Spring; FAN],
    fanned: Vec<PathBuf>,
}

/// The centre of a cover relative to that of the fan, and its rotation. `aside` counts from the middle one.
fn fan(aside: f32) -> (Vec2, f32) {
    let far = aside.abs();
    let x = if far <= 1.0 { 165.0 * far } else { 165.0 + 130.0 * (far - 1.0) };
    (Vec2::new(x * aside.signum(), 19.0 * far + 12.0 * far * (far - 1.0)), (7.0 * aside).to_radians())
}

/// The scale of the fan on a screen of this width, and its centre.
fn fan_place(width: f32) -> (f32, f32) {
    let small = ((width - 1320.0) / 1041.0).clamp(0.3, 1.0);
    (small, width - 130.0 - 535.0 * small)
}

/// The left end of the fan.
pub fn fan_from(width: f32) -> f32 {
    let (small, middle) = fan_place(width);
    let (place, turn) = fan(-2.0);
    let half = (COVER.x * turn.cos() + COVER.y * turn.sin().abs()) / 2.0;
    middle + (place.x - half) * small
}

/// The same in the row, with its scale.
fn row(aside: f32) -> (Vec2, f32) {
    let near = smooth(1.0 - aside.abs());
    (Vec2::new(aside * PITCH + aside.clamp(-1.0, 1.0) * ASIDE, 0.0), 1.0 + (GROWN - 1.0) * near)
}

pub fn update(
    (window, scale): (Single<&Window>, Res<UiScale>),
    worker: Res<Worker>,
    screens: Query<(Entity, &Screen)>,
    mut app: ResMut<App>,
    mut art: ResMut<Art>,
    mut rest: ResMut<Rest>,
    mut taps: MessageWriter<GamepadRumbleRequest>,
    mut materials: ResMut<Assets<Smear>>,
    mut nodes: Query<&mut Node>,
    mut kit: Kit,
    mut memory: Local<Memory>,
) {
    let dt = kit.dt();
    let memory = &mut *memory;
    let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Picker) else { return };
    let Some(picker) = &app.picker else {
        // It fades with its screen. The next question starts from the beginning.
        (memory.run, memory.round) = (None, 0);
        (memory.fold, memory.open, memory.frame) = default();
        memory.fan = default();
        return;
    };
    if memory.root.is_none() {
        spawn(memory, &mut kit.commands, &mut materials, screen);
    }
    let Some(plate) = memory.plate else { return };
    let size = window.size() / scale.0;

    // A new run continues from the cover in the centre.
    let mut land = false;
    if picker.round == 0 && memory.round != 0 {
        memory.round = 0;
    }
    if picker.step == Step::Spin && picker.round != memory.round {
        memory.round = picker.round;
        let from = if memory.open.at > 0.5 || memory.fold.at > 0.5 && picker.row.len() > FAN {
            0.0
        } else {
            middle(picker.fan.len())
        };
        memory.run = Some(Run::new(from.min(picker.stop as f32), picker.stop as f32));
        memory.open = Spring::rest(0.0);
        if kit.still.0 {
            land = true;
        }
    }
    let mut passed = false;
    if let Some(run) = &mut memory.run {
        match picker.step {
            Step::Ask => memory.run = None,
            Step::Spin if !kit.still.0 && memory.fold.at > 0.55 => {
                let before = run.at.round();
                run.go(dt * if picker.hurry { 3.0 } else { 1.0 });
                passed = run.at.round() != before;
                land |= run.rested > 0.18;
                rest.keep_active();
            }
            // Reduced motion was turned on during the run.
            Step::Spin if kit.still.0 => land = true,
            _ => {}
        }
    }
    let spinning = picker.step != Step::Ask;
    memory.fold.follow(spinning as u8 as f32, kit.still.feel(Feel::from(15.0)), dt);
    memory.frame.follow((picker.step == Step::Spin) as u8 as f32, Feel::from(13.0), dt);
    memory.open.follow((picker.step == Step::Result) as u8 as f32, kit.still.feel(Feel::from(10.0)), dt);
    memory.kick.follow(0.0, Feel::POP, dt);
    let (fold, open) = (memory.fold.at, memory.open.at.clamp(0.0, 1.0));

    let run = memory.run;
    let games = if run.is_some() { &picker.row } else { &picker.fan };
    let speed = run.map_or(0.0, |run| run.speed);
    let at = run.map_or(middle(picker.fan.len()), |run| run.at);

    // Loads everything the row will need in advance.
    for &game in &picker.row {
        if let Some(path) = app.games.get(game).and_then(|game| app.cover(game)).filter(|_| spinning) {
            art.get(&path, 640, &worker);
        }
    }
    let winner = picker.row.get(picker.stop).and_then(|&game| app.games.get(game));
    if let Some(path) = winner.filter(|_| spinning).and_then(|game| app.scene(game)) {
        art.hero(&path, &worker);
    }
    // Other answers have other covers, which appear one after the other.
    let fanned: Vec<PathBuf> =
        picker.fan.iter().filter_map(|&at| Some(PathBuf::from(&app.games.get(at)?.id))).collect();
    if fanned != memory.fanned {
        for (index, spring) in memory.fan.iter_mut().enumerate() {
            if fanned.get(index) != memory.fanned.get(index) && !kit.still.0 && !spinning {
                *spring = Spring::rest(-0.25 * index as f32);
            }
        }
        memory.fanned = fanned;
    }
    for spring in &mut memory.fan {
        if spring.at < 0.0 {
            spring.at = (spring.at + dt * 5.0).min(0.0);
        } else {
            spring.follow(1.0, kit.still.feel(Feel::NORMAL), dt);
        }
    }

    // The fan is smaller where there is less room next to the question.
    let (small, fanned) = fan_place(size.x);
    let fanned = Vec2::new(fanned, 508.0 / 1080.0 * size.y);
    let center = size / 2.0;
    let reach = (center.x / PITCH).ceil() + 1.0;
    let ends = ((at - reach).max(0.0) as usize, ((at + reach) as usize + 1).min(games.len()));
    let mut used = [false; NODES];
    for (index, &number) in games.iter().enumerate().take(ends.1).skip(ends.0) {
        let Some(game) = app.games.get(number) else { continue };
        let slot = index % NODES;
        used[slot] = true;
        let slot = &mut memory.slots[slot];
        let aside = index as f32 - at;
        let come = memory.fan.get(index).filter(|_| !spinning).map_or(1.0, |spring| spring.at.max(0.0));
        let (in_fan, turn) = fan(aside.clamp(-2.0, 2.0));
        let (in_row, grown) = row(aside);
        let in_fan = fanned + in_fan * small * (0.6 + 0.4 * come) + Vec2::new(0.0, (1.0 - come) * 70.0);
        // The winner opens into its art, and the others move aside.
        let won = run.is_some() && index == picker.stop;
        let away = if won { 0.0 } else { aside.signum() * open * 260.0 };
        let place = in_fan.lerp(center + in_row + Vec2::new(away, 0.0), fold);
        let by = (small + (grown - small) * fold) * if won { 1.0 + 0.9 * open } else { 1.0 };
        let tilt = turn * (1.0 - fold) * come;
        let corner = place - COVER / 2.0 * AROUND;
        kit.turn(slot.node, corner, Vec2::splat(by), tilt);
        // Covers of the fan that are not in the row yet, and those that were never in the fan.
        let there = if index < picker.fan.len() && ends.1 > 0 { 1.0 } else { fold.clamp(0.0, 1.0) };
        let gone = if won { ((open - 0.25) / 0.6).clamp(0.0, 1.0) } else { (open * 1.8).min(1.0) };
        let seen = there * come.min(1.0) * (1.0 - gone);
        let near = (1.0 - aside.abs()).max(0.0);
        let smear = (speed * SHUTTER * PITCH / COVER.x).abs().min(AROUND.x - 1.0) * (1.0 - 0.7 * near) / by;

        let path = app.cover(game);
        let picture = path.as_ref().and_then(|path| art.get(path, 640, &worker).or_else(|| art.stand_in(path)));
        let card = theme::CARD.mix(&theme::tint(&game.title), if path.is_some() { 0.0 } else { 0.35 });
        let dark = 1.0 - 0.28 * fold.clamp(0.0, 1.0) * (1.0 - near) * memory.frame.at.clamp(0.0, 1.0);
        let look = Look {
            cover: Vec4::new(1.0 / AROUND.x, 1.0 / AROUND.y, RADIUS / COVER.x, if smear < 0.004 { 0.0 } else { smear }),
            light: Vec4::new(seen, 1.0 - fold.clamp(0.0, 1.0), picture.is_some() as u8 as f32, dark),
            card: card.to_linear().to_vec4(),
        };
        let differs = materials.get(&slot.material).is_none_or(|old| old.look != look || old.art != picture);
        if differs && let Some(mut material) = materials.get_mut(&slot.material) {
            (material.look, material.art) = (look, picture);
        }
        // The closest one is on top.
        let depth = 1 - (aside.abs() * 2.0).round() as i32;
        if slot.depth != depth {
            slot.depth = depth;
            kit.commands.entity(slot.node).insert(ZIndex(depth));
        }
        let wanted = path.is_none().then_some(number);
        if slot.title != wanted {
            slot.title = wanted;
            kit.commands.entity(slot.words).despawn_related::<Children>();
            if wanted.is_some() {
                let (words, letters) =
                    fit(&crate::words::name(&game.title), COVER.x - 60.0, &[(40.0, 3), (34.0, 4), (28.0, 6)]);
                let words = (
                    theme::text(words, letters, 700, Color::NONE),
                    TextLayout::justify(Justify::Center),
                    Paint(theme::WHITE),
                );
                kit.commands.entity(slot.words).with_child(words);
            }
        }
        if wanted.is_some() {
            kit.fade(slot.words, seen * (1.0 - smear * 6.0));
        }
    }
    for (slot, used) in memory.slots.iter_mut().zip(used) {
        let display = if used { Display::Flex } else { Display::None };
        if let Ok(mut node) = nodes.get_mut(slot.node)
            && node.display != display
        {
            node.display = display;
        }
    }

    if passed {
        // At low speed every cover can be noticed.
        memory.kick.at = memory.kick.at.max((0.05 - speed.abs() * 0.004).max(0.012));
        rumble::tick(&app, &mut taps);
        app.cue = Some(Cue::Move);
    }
    // With reduced motion nothing passes through it.
    let shown = if kit.still.0 { 0.0 } else { memory.frame.at.clamp(0.0, 1.0) };
    let whole = COVER * GROWN + 2.0 * EDGE;
    // It leans a little against fast covers.
    let lean = -(speed.abs() * 0.5).min(12.0);
    let by = (0.86 + 0.14 * fold.min(1.1)) * (1.0 - memory.kick.at) * (1.0 + 0.5 * open);
    kit.put(plate, center - whole / 2.0 + Vec2::new(lean, 0.0), Vec2::splat(by));
    kit.fade(plate, shown * fold);
    if land {
        kit.tap(plate);
        if let Some(run) = &mut memory.run {
            (run.at, run.speed) = (run.stop, 0.0);
        }
        app.land_picker();
        app.cue = Some(Cue::Choose);
    }
}

/// The index of the cover in the middle of the fan.
fn middle(count: usize) -> f32 {
    count.saturating_sub(1) as f32 / 2.0
}

fn spawn(memory: &mut Memory, commands: &mut Commands, materials: &mut Assets<Smear>, screen: Entity) {
    let root = commands.spawn((filling(), Pickable::IGNORE, ChildOf(screen))).id();
    let size = COVER * GROWN + 2.0 * EDGE;
    let shadow = BoxShadow::new(Color::NONE, px(0), px(16), px(0), px(60));
    let frame = plate(at(0.0, 0.0, size.x, size.y), RADIUS * GROWN + EDGE);
    memory.plate = Some(commands.spawn((frame, shadow, Shade(0.5), Fade(0.0), ZIndex(-100), ChildOf(root))).id());
    memory.slots = (0..NODES)
        .map(|_| {
            let material = materials.add(Smear::default());
            let size = COVER * AROUND;
            let node = Node { display: Display::None, ..at(0.0, 0.0, size.x, size.y) };
            let node =
                (node, MaterialNode(material.clone()), Pose::default(), ZIndex(0), Pickable::IGNORE, ChildOf(root));
            let node = commands.spawn(node).id();
            let words = at(COVER.x * (AROUND.x - 1.0) / 2.0, 0.0, COVER.x, size.y);
            let words = centered(words);
            let words = commands.spawn((words, Fade(0.0), Pickable::IGNORE, ChildOf(node))).id();
            Slot { node, words, title: None, material, depth: 0 }
        })
        .collect();
    memory.root = Some(root);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(from: f32, stop: f32, frame: f32) -> (f32, f32, f32) {
        let mut run = Run::new(from, stop);
        let (mut time, mut furthest, mut fastest) = (0.0, 0.0_f32, 0.0_f32);
        while run.rested < 0.1 {
            run.go(frame);
            time += frame;
            furthest = furthest.max(run.at);
            fastest = fastest.max(run.speed);
            assert!(time < 6.0, "it never comes to rest: {run:?}");
        }
        assert_eq!(run.at, stop);
        (time, furthest - stop, fastest)
    }

    #[test]
    fn it_slows_down_and_lands_with_a_small_bounce() {
        for frame in [1.0 / 180.0, 1.0 / 60.0, 1.0 / 30.0] {
            let (time, over, fastest) = run(2.0, 30.0, frame);
            assert!((1.9..3.6).contains(&time), "{time}");
            // Noticeable, but never so far that the next cover seems to win.
            assert!((0.01..0.2).contains(&over), "{over}");
            assert!((20.0..60.0).contains(&fastest), "{fastest}");
        }
    }

    #[test]
    fn a_short_way_works_too() {
        run(0.0, 0.0, 1.0 / 60.0);
        run(0.0, 1.0, 1.0 / 60.0);
    }
}
