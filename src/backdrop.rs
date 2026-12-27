//! The rounded window with the game's art, the glass cards on it, and the start-up sequence.
use crate::{
    art::{Art, Hero},
    aside::{Phase, Trip},
    camera::Camera,
    motion::{Feel, Spring, Still},
    rest::Rest,
    state::App,
    theme,
    views::{Portal, Screen},
    worker::Worker,
};
use bevy::{
    asset::embedded_asset,
    prelude::*,
    reflect::TypePath,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use std::path::PathBuf;

/// Space around the window.
pub const INSET: f32 = 18.0;

/// The meaning of each value is in the shader.
#[derive(ShaderType, Clone, Copy, Default, PartialEq)]
pub struct Scene {
    pub screen: Vec4,
    pub wave: Vec4,
    pub moves: Vec4,
    pub shape: Vec4,
    pub list: Vec4,
    pub has: Vec4,
    pub old_tint: Vec4,
    pub new_tint: Vec4,
    pub row: Vec4,
    pub rest: Vec4,
    pub look: Vec4,
    pub card: Vec4,
    pub ring: Vec4,
    pub portal: Vec4,
    pub glimpse: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct Backdrop {
    #[uniform(0)]
    pub scene: Scene,
    #[texture(1)]
    #[sampler(2)]
    pub old_art: Handle<Image>,
    #[texture(3)]
    pub new_art: Handle<Image>,
    #[texture(4)]
    pub old_soft: Handle<Image>,
    #[texture(5)]
    pub new_soft: Handle<Image>,
    /// The cover that a game opens from.
    #[texture(6)]
    pub cover: Handle<Image>,
}

impl UiMaterial for Backdrop {
    fn fragment_shader() -> ShaderRef {
        "embedded://onlauncher/shaders/backdrop.wesl".into()
    }
}

/// What the home screen tells the art. Layout units, measured from the top left of the screen.
#[derive(Resource)]
pub struct Stage {
    /// The middle of the selected card, where new art comes from.
    pub origin: Vec2,
    /// Half its size and its corners, so that the art starts with its shape.
    pub card: Vec3,
    /// The way the selection moved last.
    pub travel: Vec2,
    /// How much of the home screen is here, from 0 to 1.
    pub home: f32,
    /// How dark it gets behind the words on the left and at the bottom, from 0 to 1.
    pub shade: f32,
    /// How much of the home screen the open friends panel has taken over: the list makes way and the art behind it
    /// gets darker.
    pub friends: f32,
    /// How blurred the art is, and how dark it gets with it at the left edge and from the middle on. From 0 to 1.
    pub blur: f32,
    pub veil: Vec2,
    /// Top and bottom of the list. Glass cards fade out beyond them.
    pub list: Vec2,
    /// Over how many units they do.
    pub fade: f32,
    /// How much of everything on the window has made way for something on top of it, from 0 to 1.
    pub covered: f32,
    /// How far everything on the window has sunk back below the quick menu, from 0 to 1.
    pub sunk: f32,
    /// How much of a screen with a row of cards at the bottom is here, from 0 to 1.
    pub row: f32,
    pub panes: [Pane; PANES],
    /// Shown in place of the selected game.
    pub other: Option<Other>,
}

/// Something other than the selected game that fills the window.
#[derive(Clone, Default)]
pub struct Other {
    /// Tells one from the next.
    pub id: String,
    /// Picks a colour when there is no picture.
    pub title: String,
    pub picture: Option<PathBuf>,
    /// The picture is too small to fill the window, so only its blurred copy is used.
    pub soft: bool,
    /// Large art that may be needed next.
    pub near: Vec<PathBuf>,
    pub origin: Vec2,
    pub travel: Vec2,
}

/// Glass that comes and goes by itself, for lists that replace each other.
#[derive(Clone, Copy, Default)]
pub struct Pane {
    pub seen: f32,
    /// Top and bottom, and over how many units cards fade out beyond them.
    pub list: Vec2,
    pub fade: f32,
}

pub const PANES: usize = 4;
/// The last one is for the hours on You. The others go around on the Add screen.
pub const YOUR_PANE: usize = PANES - 1;

impl Default for Stage {
    fn default() -> Self {
        Self {
            origin: Vec2::ZERO,
            card: Vec3::ZERO,
            travel: Vec2::Y,
            home: 0.0,
            shade: 0.0,
            friends: 0.0,
            blur: 0.0,
            veil: Vec2::ZERO,
            list: Vec2::new(-1e6, 1e6),
            fade: 60.0,
            covered: 0.0,
            sunk: 0.0,
            row: 0.0,
            panes: default(),
            other: None,
        }
    }
}

/// The node with the art of the selected game, which fills the window.
#[derive(Component)]
pub struct GameArt;

/// The game that opens, on top of the screen it opens from.
#[derive(Component)]
struct Opens;

/// Makes glass cards. They all share one material, which the renderer draws in one go when they are siblings.
#[derive(Resource, Default)]
pub struct Glass {
    window: Handle<Backdrop>,
    /// The same art for a row of cards, which comes and goes on its own.
    row: Handle<Backdrop>,
    panes: [Handle<Backdrop>; PANES],
    portal: Handle<Backdrop>,
    /// The art of the screen saver, which covers everything.
    pub saver: Handle<Backdrop>,
}

impl Glass {
    /// The node needs a border radius; that is how the shader tells glass from the window.
    pub fn card(&self, node: Node) -> impl Bundle {
        (node, MaterialNode(self.window.clone()), crate::parts::Pose::default(), Pickable::IGNORE)
    }

    /// The same for a row of cards on another screen, see `Stage::row`.
    pub fn row_card(&self, node: Node) -> impl Bundle {
        (node, MaterialNode(self.row.clone()), crate::parts::Pose::default(), Pickable::IGNORE)
    }

    /// Goes over the left end of such a row. What passes below it fades out towards the left.
    pub fn curtain(&self, node: Node) -> impl Bundle {
        (node, MaterialNode(self.row.clone()))
    }

    /// The same for a list with a `Pane` of its own.
    pub fn pane(&self, pane: usize, node: Node) -> impl Bundle {
        (node, MaterialNode(self.panes[pane % PANES].clone()), crate::parts::Pose::default(), Pickable::IGNORE)
    }
}

/// The start: a white circle appears, opens up into the window, and everything floats in.
#[derive(Resource, Default)]
pub struct Boot {
    /// Frames so far.
    frames: usize,
    age: f32,
    /// How large the circle is, how far the window has opened, and how white it still is.
    pub circle: Spring,
    pub open: Spring,
    white: f32,
}

impl Boot {
    /// The window is opening, so the logo can go to its corner.
    pub fn opening(&self) -> bool {
        self.age > 0.36
    }

    /// Everything else can come in.
    pub fn ready(&self) -> bool {
        self.age > 0.68
    }

    pub fn skip(&mut self) {
        self.age = self.age.max(0.69);
    }
}

pub fn plugin(app: &mut bevy::app::App) {
    embedded_asset!(app, "shaders/backdrop.wesl");
    embedded_asset!(app, "shaders/smear.wesl");
    app.add_plugins(UiMaterialPlugin::<Backdrop>::default())
        .init_resource::<Boot>()
        .init_resource::<Stage>()
        .add_systems(PreStartup, setup)
        .add_systems(Update, clear.before(crate::views::Draw))
        .add_systems(Update, (start, paint).chain().after(crate::parts::Animate))
        .add_systems(Update, let_go.run_if(|trip: Res<Trip>| trip.phase == Phase::Gone && trip.age < 1.0));
}

fn setup(mut commands: Commands, mut backdrops: ResMut<Assets<Backdrop>>) {
    // Everything is a flat rectangle, and the interface smooths its own corners.
    commands.spawn((Camera2d, Msaa::Off, crate::direct::direct()));
    let ink = theme::DARK.to_linear().to_vec4();
    let first = Backdrop {
        // Starts with a finished change, ready for the first game.
        scene: Scene { wave: Vec4::Z, old_tint: ink, new_tint: ink, ..default() },
        old_art: default(),
        new_art: default(),
        old_soft: default(),
        new_soft: default(),
        cover: default(),
    };
    let backdrop = backdrops.add(first.clone());
    commands.spawn((
        GameArt,
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
        MaterialNode(backdrop.clone()),
        Pickable::IGNORE,
        GlobalZIndex(-10),
    ));
    let row = backdrops.add(first.clone());
    let panes = std::array::from_fn(|_| backdrops.add(first.clone()));
    let portal = backdrops.add(first.clone());
    commands.spawn((
        Opens,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            display: Display::None,
            ..default()
        },
        MaterialNode(portal.clone()),
        Pickable::IGNORE,
        GlobalZIndex(1),
    ));
    let saver = backdrops.add(first);
    commands.insert_resource(Glass { window: backdrop, row, panes, portal, saver });
}

/// Every screen says anew in each frame what it needs, so nothing of it stays behind when it is gone.
fn clear(app: Res<App>, mut stage: ResMut<Stage>, mut last: Local<Option<Screen>>) {
    (stage.shade, stage.blur, stage.veil, stage.panes, stage.card) = (0.0, 0.0, Vec2::ZERO, default(), Vec3::ZERO);
    let screen = Screen::of(&app);
    if last.replace(screen) != Some(screen) {
        stage.other = None;
    }
}

/// The renderer holds on to the art of a material until the material changes.
fn let_go(glass: Res<Glass>, mut materials: ResMut<Assets<Backdrop>>) {
    for handle in [&glass.window, &glass.row, &glass.portal].into_iter().chain(&glass.panes) {
        if let Some(mut material) = materials.get_mut(handle) {
            let _ = &mut *material;
        }
    }
}

fn start(time: Res<Time>, still: Res<Still>, mut boot: ResMut<Boot>) {
    // Capped, so a slow first frame doesn't skip the sequence.
    let dt = time.delta_secs().min(0.033);
    let boot = &mut *boot;
    boot.frames += 1;
    // The graphics card gets everything ready in the first frames, which would stop the circle right after it appears.
    let steady = boot.frames > 4 && time.delta_secs() < 0.05;
    if boot.age == 0.0 && !steady && boot.frames < 30 {
        return;
    }
    boot.age += dt;
    if boot.age > 6.0 {
        return;
    }
    boot.circle.follow(1.0, Feel::POP, dt);
    if boot.age <= dt {
        boot.white = 1.0;
    }
    if boot.opening() {
        boot.open.follow(1.0, still.feel(Feel::from(9.5)), dt);
        boot.white = theme::approach(boot.white, 0.0, 7.0, dt);
    }
}

/// How the art changes from one game to the next.
#[derive(Default)]
struct Change {
    spread: Option<Spring>,
    /// The game and art that are shown, or on their way.
    shown: Option<(String, Option<Hero>)>,
    waiting: bool,
    travel: Vec2,
    closer: Spring,
    dim: f32,
    /// Where the last change started, and the shape of the card there.
    from: (Vec2, Vec3),
    /// How much the cover of an opening game still stands in for art that loads.
    stands: f32,
    /// Everything about the last frame but its time.
    looks: Option<Scene>,
}

fn paint(
    time: Res<Time>,
    boot: Res<Boot>,
    trip: Res<Trip>,
    still: Res<Still>,
    stage: Res<Stage>,
    glass: Res<Glass>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut app: ResMut<App>,
    mut art: ResMut<Art>,
    worker: Res<Worker>,
    (camera, portal, mut opens): (Res<Camera>, Res<Portal>, Single<&mut Node, With<Opens>>),
    mut materials: ResMut<Assets<Backdrop>>,
    mut rest: ResMut<Rest>,
    mut change: Local<Change>,
) {
    let Some(mut material) = materials.get_mut(&glass.window) else { return };
    let dt = time.delta_secs().min(0.05);
    app.settle += dt;
    let change = &mut *change;
    let mut spread = change.spread.unwrap_or(Spring::rest(1.0));
    // A change that is waiting hurries the current one along, so nothing ever jumps.
    let opening = portal.opening();
    spread.follow(1.0, if change.waiting || opening.is_some() { 15.0 } else { 8.0 }, dt);

    let unit = scale.0 * window.scale_factor();
    let screen = window.physical_size().as_vec2();
    let (origin, travel) = match &stage.other {
        Some(other) => (other.origin * unit, other.travel),
        None => (stage.origin * unit, stage.travel),
    };
    // The art stays a little brighter than behind a page while a game starts.
    let away = trip.is_away();
    if opening.is_some() && !away {
        change.dim = 0.0;
    }
    let wanted = if away {
        0.64
    } else if opening.is_some() {
        0.0
    } else {
        app.dim()
    };
    // Below an opening game everything stays as it was.
    let was_open = material.scene.portal.z > 0.0;
    change.dim = match opening.is_none() && was_open {
        true => app.dim(),
        false => theme::approach(change.dim, wanted, if away { 3.5 } else { 7.0 }, dt),
    };
    let dim = if opening.is_some() { portal.behind().1 } else { change.dim };
    // The art moves closer together with the game page, and further when a game starts.
    let (near, feel) = if away { (2.2, 3.2) } else { (app.page_open as u8 as f32, 9.0) };
    change.closer.follow(near, still.feel(Feel::from(feel)), dt);
    let closer = change.closer.at;
    let scene = &mut material.scene;
    scene.screen = Vec4::new(screen.x, screen.y, unit, time.elapsed_secs());
    scene.moves = change.travel.extend(closer).extend(dim);
    let there = 1.0 - stage.covered;
    let cards = stage.home * (1.0 - stage.friends * 2.0).max(0.0) * there;
    scene.shape = Vec4::new(boot.open.at, boot.white, stage.shade * (1.0 - stage.blur), cards);
    scene.row = Vec4::new(stage.row, 0.0, stage.veil.x, stage.veil.y);
    scene.list = Vec4::new(stage.list.x * unit, stage.list.y * unit, stage.fade * unit, stage.friends * stage.home);
    scene.has.w = if opening.is_some() { portal.behind().0 } else { stage.blur };
    scene.look = camera.look();
    scene.ring = camera.wave();
    scene.card = Vec4::new(change.from.1.x, change.from.1.y, change.from.1.z, camera.dark);
    (scene.portal, scene.glimpse) = match &opening {
        Some(opening) => (
            (opening.place.center() * unit)
                .extend(opening.place.width() * unit / 2.0)
                .extend(opening.place.height() * unit / 2.0),
            Vec4::new(opening.radius * unit, 0.0, opening.seen, 0.0),
        ),
        None => (Vec4::ZERO, Vec4::ZERO),
    };
    scene.rest.z = app.config.comfort.light as u8 as f32;
    // The origin stays where it was while the art spreads, even when the list moves on.
    if spread.at > 0.995 {
        scene.wave = origin.extend(1.0).extend(still.0 as u8 as f32);
    } else {
        scene.wave.z = spread.at;
        scene.wave.w = still.0 as u8 as f32;
    }

    // Wait for the selection to rest, so scrolling past games stays calm.
    let rested = app.settle > 0.14 && boot.opening();
    let wanted = stage.other.clone().or_else(|| {
        let game = app.game()?;
        let (shown, at) = app.current();
        let near = [at.wrapping_sub(1), at + 1].into_iter();
        let near = near.filter(|_| app.settle > 0.5).filter_map(|at| app.scene(&app.games[*shown.get(at)?]));
        let picture = app.scene(game);
        Some(Other { id: game.id.clone(), title: game.title.clone(), picture, near: near.collect(), ..default() })
    });
    if let Some(other) = wanted.filter(|_| rested) {
        let path = other.picture;
        let hero = path.as_ref().and_then(|path| match other.soft {
            true => art.blurred(path, &worker).map(|haze| Hero { sharp: haze.clone(), soft: haze }),
            false => art.hero(path, &worker),
        });
        for path in &other.near {
            art.hero(path, &worker);
        }
        let loading = hero.is_none() && path.as_ref().is_some_and(|path| !art.failed(path));
        let wanted = (other.id, hero);
        change.waiting = !loading && change.shown.as_ref() != Some(&wanted);
        if change.waiting && spread.at > 0.995 {
            change.waiting = false;
            let hero = wanted.1.clone();
            let same = change.shown.as_ref().is_some_and(|(id, _)| *id == wanted.0);
            change.shown = Some(wanted);
            change.travel = travel;
            change.from = (origin, if stage.other.is_some() { Vec3::ZERO } else { stage.card * unit });
            spread = Spring::rest(0.0);
            material.old_art = material.new_art.clone();
            material.old_soft = material.new_soft.clone();
            material.scene.old_tint = material.scene.new_tint;
            material.scene.has =
                Vec4::new(material.scene.has.y, hero.is_some() as u8 as f32, same as u8 as f32, stage.blur);
            material.scene.new_tint = theme::tint(&other.title).to_linear().to_vec4();
            material.scene.card = Vec4::new(change.from.1.x, change.from.1.y, change.from.1.z, camera.dark);
            material.scene.wave = origin.extend(0.0).extend(still.0 as u8 as f32);
            material.scene.moves = change.travel.extend(closer).extend(dim);
            let hero = hero.unwrap_or_default();
            (material.new_art, material.new_soft) = (hero.sharp, hero.soft);
        }
    }
    change.spread = Some(spread);

    let whole = material.clone();
    drop(material);
    let shown = if opening.is_some() { Display::Flex } else { Display::None };
    if opens.display != shown {
        opens.display = shown;
    }
    if let Some(opening) = &opening
        && let Some(mut material) = materials.get_mut(&glass.portal)
    {
        *material = whole.clone();
        let game = app.game();
        let path = game.and_then(|game| app.scene(game));
        let hero = path.as_ref().and_then(|path| art.hero(path, &worker));
        let cover =
            portal.cover().and_then(|(path, pixels)| art.get(path, *pixels, &worker).or_else(|| art.stand_in(path)));
        // The cover stays for as long as the art is not there.
        let there = hero.is_some() || path.is_none_or(|path| art.failed(&path));
        change.stands = if there { theme::approach(change.stands, 0.0, 9.0, dt) } else { 1.0 };
        let cover_seen = if cover.is_some() { opening.cover.max(change.stands) } else { 0.0 };
        let scene = &mut material.scene;
        scene.wave.z = 1.0;
        scene.moves = Vec4::new(0.0, 0.0, scene.moves.z, change.dim);
        scene.has = Vec4::new(0.0, hero.is_some() as u8 as f32, 0.0, stage.blur);
        scene.glimpse = Vec4::new(scene.glimpse.x, cover_seen, opening.seen, 1.0);
        if let Some(game) = game {
            scene.new_tint = theme::tint(&game.title).to_linear().to_vec4();
        }
        let hero = hero.unwrap_or_default();
        (material.new_art, material.new_soft) = (hero.sharp, hero.soft);
        material.cover = cover.unwrap_or_default();
    }
    // Time alone only makes the art drift, which needs no full rate.
    let mut looks = Scene { screen: whole.scene.screen.truncate().extend(0.0), ..whole.scene };
    // Where art spreads from matters only while it does.
    if spread.at > 0.995 {
        (looks.wave.x, looks.wave.y) = (0.0, 0.0);
    }
    if change.looks.replace(looks) != Some(looks) {
        rest.stir();
    }
    if stage.row > 0.0
        && let Some(mut material) = materials.get_mut(&glass.row)
    {
        *material = whole.clone();
        material.scene.shape.w = stage.row * there;
        material.scene.row.y = 1.0;
    }
    for (pane, handle) in stage.panes.iter().zip(&glass.panes) {
        // One last time when it is gone.
        let hidden = |material: &Backdrop| material.scene.shape.w == 0.0;
        if pane.seen == 0.0 && materials.get(handle).is_none_or(hidden) {
            continue;
        }
        let Some(mut material) = materials.get_mut(handle) else { continue };
        *material = whole.clone();
        material.scene.shape.w = pane.seen * there;
        material.scene.list = Vec4::new(pane.list.x * unit, pane.list.y * unit, pane.fade * unit, whole.scene.list.w);
    }
}
