//! The picture to keep. It is drawn once, as large as it is saved, and that drawing is what the last page shows.
use super::{Screen, pages, span};
use crate::{
    art::{Art, Hero},
    motion::{Feel, Spring, Still},
    parts::{Flow, Paint, Pose, Shade, at, crop, filling, label, logo},
    review::{Page, Save},
    state::App,
    theme,
    views::you::{fact, number_of, pieces},
    worker::{Msg, Worker},
};
use bevy::{
    camera::{ImageRenderTarget, RenderTarget},
    prelude::*,
    render::{
        gpu_readback::{ReadbackComplete, ReadbackOnce},
        render_resource::{TextureFormat, TextureUsages},
    },
};
use onlauncher_core::history::{Date, Year, keep_picture};
use std::path::PathBuf;

const SIZE: Vec2 = Vec2::new(1920.0, 1080.0);
const COVER: Vec2 = Vec2::new(176.0, 264.0);
pub const COVER_PIXELS: u32 = 320;
/// Room for the words left of it.
pub const LEFT: f32 = 560.0;
const WIDEST: f32 = 1240.0;
/// Free space right of it.
const RIGHT: f32 = 100.0;
/// Rows of words and covers on it.
const ROWS: u32 = 4;
/// Frames until everything on it has surely been drawn.
const FRAMES: u32 = 12;
/// From the top to the days and games.
const FACTS: f32 = 531.0;
/// Seconds after which it does without a picture that does not come.
const PATIENCE: f32 = 3.0;
/// How far it is turned when it comes in.
const TILT: f32 = 0.11;

struct Card {
    about: Year,
    camera: Entity,
    root: Entity,
    image: Handle<Image>,
    /// Rows that are on it.
    rows: u32,
    drawn: u32,
}

#[derive(Default)]
pub struct Memory {
    card: Option<Card>,
    /// The card on the page.
    shown: Option<Entity>,
    tilt: Spring,
    waited: f32,
    /// Seconds since the page turned.
    page: (usize, f32),
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    mut app: ResMut<App>,
    worker: Res<Worker>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(Entity, &Screen)>,
    mut art: ResMut<Art>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<&mut Camera>,
    mut flows: Query<&mut Flow>,
    mut poses: Query<&mut Pose>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let dt = time.delta_secs().min(0.05);
    let here = app.review.as_ref().is_some_and(|review| review.page() == Page::Picture);
    if !here
        && let Some(shown) = memory.shown.take()
        && let Ok(mut flow) = flows.get_mut(shown)
    {
        flow.leave(0, if app.review.is_some() { Vec2::new(420.0, 0.0) } else { Vec2::new(0.0, 60.0) });
    }
    let Some(review) = &app.review else {
        // The page is still fading, and shows the picture for as long as it does.
        if let Some(card) = memory.card.take() {
            card.remove(&mut commands);
        }
        (memory.waited, memory.page) = (0.0, (0, 0.0));
        return;
    };
    if let Some(card) = memory.card.take_if(|card| card.about != review.year) {
        card.remove(&mut commands);
    }
    memory.page = if memory.page.0 == review.at { (review.at, memory.page.1 + dt) } else { (review.at, 0.0) };
    // It is made while the page before it stands still.
    let near = here || review.at + 2 >= review.pages.len() && memory.page.1 > 0.5;
    if memory.card.is_none() && near {
        memory.waited += dt;
        let game = review.art.last().and_then(|&at| app.games.get(at));
        let hero = game.and_then(|game| app.hero(game)).filter(|hero| !art.failed(hero));
        let drawn = hero.as_ref().and_then(|hero| art.hero(hero, &worker));
        let covers: Vec<PathBuf> = review
            .year
            .games
            .iter()
            .take(5)
            .filter_map(|total| app.cover(app.games.iter().find(|game| game.id == total.id)?))
            .filter(|cover| !art.failed(cover))
            .collect();
        let ready =
            covers.iter().filter(|cover| art.get(cover, COVER_PIXELS, &worker).is_some()).count() == covers.len();
        if ready && (hero.is_none() || drawn.is_some()) || memory.waited > PATIENCE {
            memory.card = Some(draw(&mut commands, &mut images, &review.year, drawn, scale.0));
            memory.waited = 0.0;
        }
    }
    let Some(card) = &mut memory.card else { return };
    if card.rows < ROWS {
        // One in each frame. The letters of all of them at once would take longer than a frame has.
        write_row(&mut commands, &app, &card.about, card.root, card.rows);
        card.rows += 1;
    } else {
        card.drawn += 1;
    }
    let ready = card.drawn > FRAMES;
    let (save, year) = (review.save, review.year.year);
    if let Ok(mut camera) = cameras.get_mut(card.camera) {
        // Afterwards it costs nothing.
        if camera.is_active == ready {
            camera.is_active = !ready;
        }
    }
    if ready && save == Save::Wanted {
        // Not a Screenshot: that misses a camera with a scale of its own, and gives a black picture.
        commands.spawn(ReadbackOnce::texture(card.image.clone())).observe(
            move |read: On<ReadbackComplete>, worker: Res<Worker>, mut commands: Commands| {
                let pixels = read.data.clone();
                worker.run(move || Msg::Saved(write(pixels, year)));
                commands.entity(read.entity).despawn();
            },
        );
        if let Some(review) = &mut app.review {
            review.save = Save::Busy;
        }
    }
    if here && ready && memory.shown.is_none() {
        let Some((screen, _)) = screens.iter().find(|(_, screen)| **screen == Screen::Review) else { return };
        let room = window.size() / scale.0;
        let width = (room.x - RIGHT - theme::EDGE - LEFT - 40.0).clamp(400.0, WIDEST);
        let height = width * SIZE.y / SIZE.x;
        let round = 44.0 * width / SIZE.x;
        let node = Node {
            left: auto(),
            right: px(RIGHT),
            top: percent(50),
            margin: px(-height / 2.0).top(),
            border_radius: BorderRadius::all(px(round)),
            ..at(0.0, 0.0, width, height)
        };
        let shadow = BoxShadow::new(Color::NONE, px(0), px(30), px(0), px(90));
        let picture = ImageNode {
            image: card.image.clone(),
            image_mode: NodeImageMode::Stretch,
            color: Color::NONE,
            ..default()
        };
        let flow = Flow::arrive(3, Vec2::new(420.0, 0.0));
        memory.tilt = Spring::rest(if still.0 { 0.0 } else { TILT });
        let pose = Pose { tilt: memory.tilt.at, ..default() };
        let card =
            (node, picture, Paint(Color::WHITE), shadow, Shade(0.55), flow, pose, Pickable::IGNORE, ChildOf(screen));
        memory.shown = Some(commands.spawn(card).id());
    }
    if let Some(mut pose) = memory.shown.and_then(|shown| poses.get_mut(shown).ok()) {
        // It hangs a moment behind and swings upright.
        memory.tilt.follow(0.0, still.feel(Feel::from(9.0)), dt);
        let wanted = Pose { tilt: memory.tilt.at, ..*pose };
        pose.set_if_neq(wanted);
    }
}

impl Card {
    fn remove(self, commands: &mut Commands) {
        commands.entity(self.camera).despawn();
        commands.entity(self.root).despawn();
    }
}

/// Runs on a thread of its own.
fn write(pixels: Vec<u8>, year: i32) -> Result<PathBuf, String> {
    let wrong = || "The picture could not be saved.".to_owned();
    let image = image::RgbaImage::from_raw(SIZE.x as u32, SIZE.y as u32, pixels).ok_or_else(wrong)?;
    let image = image::DynamicImage::from(image).to_rgb8();
    let mut png = std::io::Cursor::new(vec![]);
    image.write_to(&mut png, image::ImageFormat::Png).map_err(|_| wrong())?;
    keep_picture(year, &png.into_inner())
}

fn draw(commands: &mut Commands, images: &mut Assets<Image>, year: &Year, hero: Option<Hero>, scale: f32) -> Card {
    let mut image = Image::new_target_texture(SIZE.x as u32, SIZE.y as u32, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = images.add(image);
    let camera = commands.spawn((
        Camera2d,
        Camera { order: -1, clear_color: ClearColorConfig::Custom(theme::GROUND), ..default() },
        // One unit is one pixel, whatever the size of the window.
        RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 / scale }),
        Msaa::Off,
    ));
    let camera = camera.id();
    let root = commands.spawn((filling(), UiTargetCamera(camera), Pickable::IGNORE)).id();
    if let Some(hero) = hero {
        let rect = images.get(&hero.sharp).map(|image| crop(image.size_f32(), SIZE.x / SIZE.y));
        let picture = ImageNode { image: hero.sharp, image_mode: NodeImageMode::Stretch, rect, ..default() };
        commands.spawn((picture, filling(), Pickable::IGNORE, ChildOf(root)));
    }
    let dark = |alpha: f32| Color::srgb(0.027, 0.027, 0.039).with_alpha(alpha);
    let shades = BackgroundGradient(vec![
        LinearGradient::to_right(vec![
            ColorStop::percent(dark(0.88), 0.0),
            ColorStop::percent(dark(0.72), 38.0),
            ColorStop::percent(dark(0.0), 78.0),
        ])
        .into(),
        LinearGradient::to_top(vec![ColorStop::percent(dark(0.82), 0.0), ColorStop::percent(dark(0.0), 60.0)]).into(),
    ]);
    commands.spawn((filling(), shades, Pickable::IGNORE, ChildOf(root)));
    Card { about: year.clone(), camera, root, image, rows: 0, drawn: 0 }
}

fn write_row(commands: &mut Commands, app: &App, year: &Year, root: Entity, row: u32) {
    let column = |top: Val, bottom: Val| Node {
        position_type: PositionType::Absolute,
        left: px(84),
        top,
        bottom,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        ..default()
    };
    match row {
        0 => {
            let head = commands.spawn((column(px(64), auto()), ChildOf(root))).id();
            commands.spawn((label(year.year.to_string(), 92.0, 800, theme::WHITE), ChildOf(head)));
            if let Some(span) = span(year, Date::playing()) {
                commands.spawn((label(span, 27.0, 500, theme::SOFT), ChildOf(head)));
            }
        }
        1 => {
            let middle = commands.spawn((column(px(300), auto()), ChildOf(root))).id();
            let row = commands
                .spawn((Node { margin: px(-6).left(), align_items: AlignItems::FlexEnd, ..default() }, ChildOf(middle)))
                .id();
            number_of(commands, row, &pieces(year.seconds / 60), false, [220.0, 92.0]);
        }
        2 => {
            let middle = commands.spawn((column(px(FACTS), auto()), ChildOf(root))).id();
            let row = commands
                .spawn((Node { column_gap: px(36), align_items: AlignItems::Center, ..default() }, ChildOf(middle)))
                .id();
            fact(commands, row, &pages::days(year.days), "played");
            fact(commands, row, &pages::games(year.games.len()), "");
            if !year.finished.is_empty() {
                fact(commands, row, &year.finished.len().to_string(), "finished");
            }
        }
        _ => {
            let end = commands.spawn((column(auto(), px(74)), ChildOf(root))).id();
            commands.spawn((
                label("Most played", 23.0, 600, theme::WHITE),
                Node { margin: px(22).bottom(), ..default() },
                ChildOf(end),
            ));
            let row = commands.spawn((Node { column_gap: px(22), ..default() }, ChildOf(end))).id();
            for total in year.games.iter().take(5) {
                let place =
                    commands.spawn((Node { width: px(COVER.x), height: px(COVER.y), ..default() }, ChildOf(row))).id();
                pages::cover(commands, app, place, super::title(app, year, &total.id), &total.id, 22.0);
            }
            commands.spawn((
                logo(Node { position_type: PositionType::Absolute, right: px(84), bottom: px(74), ..default() }),
                ChildOf(root),
            ));
        }
    }
}
