//! The line icons, drawn at exactly the size they are shown at.
use super::Paint;
use bevy::{
    asset::RenderAssetUsages,
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(PostUpdate, draw.before(bevy::ui::UiSystems::Prepare));
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Home,
    Search,
    Deals,
    Add,
    Settings,
    Star,
    StarFilled,
    Play,
    Pause,
    Shelf,
    Trailer,
    Check,
    Alert,
    Previous,
    Next,
    /// Leaves the app.
    Out,
    Folder,
    Up,
    Program,
    Disc,
    Controller,
    Minus,
    Close,
    Download,
    /// Deletes a letter.
    Erase,
    Power,
    Pulse,
    Link,
    /// This and the next four are the symbols on controllers.
    Ring,
    Square,
    Triangle,
    View,
    Menu,
    Again,
    Sift,
    Higher,
    Lower,
    Heart,
    HeartFilled,
    Bell,
    Info,
    Chart,
    Record,
    Camera,
    Microphone,
    Chat,
    Speaker,
    Muted,
    Headphones,
    Moon,
    Dice,
    SkipBack,
    SkipOn,
    Battery,
}

#[derive(Component, Clone, Copy)]
pub struct Drawn(Icon, f32);

pub fn icon(icon: Icon, size: f32, color: Color) -> impl Bundle {
    (
        Drawn(icon, size),
        ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() },
        super::sized(size, size),
        Paint(color),
        Pickable::IGNORE,
    )
}

impl Drawn {
    pub fn set(&mut self, icon: Icon) {
        self.0 = icon;
    }
}

enum Shape {
    /// Straight lines from point to point.
    Lines(&'static [(f32, f32)]),
    /// The same, closed and filled.
    Filled(&'static [(f32, f32)]),
    /// Centre and radius.
    Circle(f32, f32, f32),
    /// Centre and radius of a part of a circle, and its start and end: in degrees, clockwise from the right.
    Arc(f32, f32, f32, f32, f32),
    /// Left, top, width, height and corner radius.
    Box(f32, f32, f32, f32, f32),
}

/// Open at the top.
const RING: Shape = Shape::Arc(15.0, 15.5, 10.0, -53.1, 233.1);

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// Icons are 30 units wide, with lines of 2.8 and round ends.
const STROKE: f32 = 2.8;
const SIZE: f32 = 30.0;
const HEART: [(f32, f32); 13] = [
    (15.0, 25.0),
    (6.2, 16.6),
    (4.5, 12.8),
    (5.4, 9.0),
    (8.6, 6.8),
    (12.2, 7.2),
    (15.0, 10.2),
    (17.8, 7.2),
    (21.4, 6.8),
    (24.6, 9.0),
    (25.5, 12.8),
    (23.8, 16.6),
    (15.0, 25.0),
];
const STAR: [(f32, f32); 11] = [
    (15.0, 4.0),
    (18.4, 11.0),
    (26.0, 12.0),
    (20.4, 17.3),
    (21.8, 24.9),
    (15.0, 21.2),
    (8.2, 24.9),
    (9.6, 17.3),
    (4.0, 12.0),
    (11.6, 11.0),
    (15.0, 4.0),
];
const FOLDER: [(f32, f32); 14] = [
    (6.0, 25.3),
    (4.2, 23.5),
    (4.2, 8.3),
    (6.0, 6.2),
    (12.0, 6.2),
    (15.0, 9.6),
    (24.0, 9.6),
    (25.8, 11.5),
    (25.8, 23.5),
    (24.0, 25.3),
    (15.0, 25.3),
    (9.0, 25.3),
    (7.0, 25.3),
    (6.0, 25.3),
];

const SPEAKER: [(f32, f32); 7] =
    [(4.5, 12.0), (8.5, 12.0), (14.5, 7.0), (14.5, 23.0), (8.5, 18.0), (4.5, 18.0), (4.5, 12.0)];

impl Icon {
    fn shapes(self) -> &'static [Shape] {
        use Shape::*;
        match self {
            Icon::Home => &[
                Box(4.0, 4.0, 9.0, 9.0, 2.5),
                Box(17.0, 4.0, 9.0, 9.0, 2.5),
                Box(4.0, 17.0, 9.0, 9.0, 2.5),
                Box(17.0, 17.0, 9.0, 9.0, 2.5),
            ],
            Icon::Search => &[Circle(13.0, 13.0, 8.5), Lines(&[(20.0, 20.0), (26.0, 26.0)])],
            Icon::Deals => &[
                Lines(&[(4.0, 4.0), (15.0, 4.0), (26.0, 15.0), (15.0, 26.0), (4.0, 15.0), (4.0, 4.0)]),
                Circle(10.0, 10.0, 0.6),
            ],
            Icon::Add => &[Lines(&[(15.0, 5.0), (15.0, 25.0)]), Lines(&[(5.0, 15.0), (25.0, 15.0)])],
            Icon::Settings => &[
                Lines(&[(4.0, 9.0), (7.6, 9.0)]),
                Lines(&[(14.4, 9.0), (26.0, 9.0)]),
                Circle(11.0, 9.0, 3.4),
                Lines(&[(4.0, 21.0), (15.6, 21.0)]),
                Lines(&[(22.4, 21.0), (26.0, 21.0)]),
                Circle(19.0, 21.0, 3.4),
            ],
            Icon::Folder => &[Lines(&FOLDER)],
            Icon::Up => &[Lines(&[(15.0, 24.0), (15.0, 7.0)]), Lines(&[(8.0, 13.0), (15.0, 6.0), (22.0, 13.0)])],
            Icon::Program => &[Box(4.0, 5.0, 22.0, 20.0, 5.0), Lines(&[(4.5, 11.5), (25.5, 11.5)])],
            Icon::Disc => &[Circle(15.0, 15.0, 11.0), Circle(15.0, 15.0, 2.6)],
            Icon::Controller => &[
                Box(3.0, 8.0, 24.0, 14.0, 7.0),
                Lines(&[(10.0, 12.6), (10.0, 17.4)]),
                Lines(&[(7.6, 15.0), (12.4, 15.0)]),
                Circle(20.0, 15.0, 0.5),
            ],
            Icon::Minus => &[Lines(&[(6.0, 15.0), (24.0, 15.0)])],
            Icon::Close => &[Lines(&[(8.0, 8.0), (22.0, 22.0)]), Lines(&[(22.0, 8.0), (8.0, 22.0)])],
            Icon::Heart => &[Lines(&HEART)],
            Icon::HeartFilled => &[Filled(&HEART)],
            Icon::Bell => &[
                Lines(&[
                    (6.5, 21.0),
                    (23.5, 21.0),
                    (21.2, 17.6),
                    (21.2, 12.6),
                    (19.4, 8.6),
                    (15.0, 6.6),
                    (10.6, 8.6),
                    (8.8, 12.6),
                    (8.8, 17.6),
                    (6.5, 21.0),
                ]),
                Lines(&[(13.2, 25.2), (16.8, 25.2)]),
            ],
            Icon::Info => {
                &[Circle(15.0, 15.0, 10.5), Lines(&[(15.0, 14.5), (15.0, 20.0)]), Lines(&[(15.0, 10.0), (15.0, 10.2)])]
            }
            Icon::Chart => &[Lines(&[(5.0, 9.0), (12.0, 9.0), (12.0, 20.0), (19.0, 20.0), (19.0, 14.0), (25.0, 14.0)])],
            Icon::Star => &[Lines(&STAR)],
            Icon::StarFilled => &[Filled(&STAR)],
            Icon::Out => &[Lines(&[(8.6, 21.4), (21.4, 8.6)]), Lines(&[(11.5, 8.6), (21.4, 8.6), (21.4, 18.5)])],
            Icon::Erase => &[Lines(&[(24.0, 15.0), (6.5, 15.0)]), Lines(&[(14.0, 7.0), (6.0, 15.0), (14.0, 23.0)])],
            Icon::Download => &[
                Lines(&[(15.0, 4.5), (15.0, 18.5)]),
                Lines(&[(8.5, 12.5), (15.0, 19.0), (21.5, 12.5)]),
                Lines(&[(6.0, 25.0), (24.0, 25.0)]),
            ],
            Icon::Power => &[Lines(&[(15.0, 4.0), (15.0, 15.0)]), RING],
            Icon::Pulse => &[Lines(&[(3.0, 16.0), (8.5, 16.0), (12.0, 7.0), (18.0, 23.0), (21.5, 16.0), (27.0, 16.0)])],
            Icon::Link => &[
                Arc(16.0, 13.93, 5.0, 45.6, 134.4),
                Lines(&[(19.5, 17.5), (23.5, 13.5)]),
                Arc(19.5, 10.5, 5.0, -126.9, 36.9),
                Lines(&[(16.5, 6.5), (15.0, 8.0)]),
                Arc(14.0, 16.07, 5.0, 225.6, 314.4),
                Lines(&[(10.5, 12.5), (6.5, 16.5)]),
                Arc(10.5, 19.5, 5.0, 53.1, 216.9),
                Lines(&[(13.5, 23.5), (15.0, 22.0)]),
            ],
            Icon::Record => &[Circle(15.0, 15.0, 10.0), Circle(15.0, 15.0, 3.0)],
            Icon::Camera => &[
                Box(3.5, 8.5, 23.0, 16.5, 4.0),
                Lines(&[(10.5, 8.5), (12.5, 5.0), (17.5, 5.0), (19.5, 8.5)]),
                Circle(15.0, 16.5, 4.2),
            ],
            Icon::Chat => &[
                Lines(&[
                    (9.0, 25.5),
                    (9.0, 21.5),
                    (6.5, 21.5),
                    (4.5, 19.5),
                    (4.5, 8.5),
                    (6.5, 6.5),
                    (25.5, 6.5),
                    (27.5, 8.5),
                    (27.5, 19.5),
                    (25.5, 21.5),
                    (14.0, 21.5),
                    (9.0, 25.5),
                ]),
                Lines(&[(10.5, 12.0), (21.5, 12.0)]),
                Lines(&[(10.5, 16.5), (18.0, 16.5)]),
            ],
            Icon::Microphone => &[
                Box(10.5, 3.5, 9.0, 14.5, 4.5),
                Lines(&[(5.8, 14.0), (6.8, 18.0), (9.6, 21.2), (15.0, 22.6), (20.4, 21.2), (23.2, 18.0), (24.2, 14.0)]),
                Lines(&[(15.0, 22.6), (15.0, 26.5)]),
            ],
            Icon::Ring => &[Circle(15.0, 15.0, 8.5)],
            Icon::Square => &[Box(7.0, 7.0, 16.0, 16.0, 1.5)],
            Icon::Triangle => &[Lines(&[(15.0, 5.5), (24.5, 22.0), (5.5, 22.0), (15.0, 5.5)])],
            Icon::View => &[Box(5.0, 5.0, 14.0, 12.0, 2.0), Lines(&[(24.0, 12.0), (24.0, 24.0), (11.0, 24.0)])],
            Icon::Menu => &[
                Lines(&[(6.0, 8.5), (24.0, 8.5)]),
                Lines(&[(6.0, 15.0), (24.0, 15.0)]),
                Lines(&[(6.0, 21.5), (24.0, 21.5)]),
            ],
            Icon::Again => &[RING, Lines(&[(22.2, 12.9), (21.0, 7.5), (26.4, 7.3)])],
            Icon::Sift => &[
                Lines(&[(4.5, 8.5), (25.5, 8.5)]),
                Lines(&[(8.5, 15.0), (21.5, 15.0)]),
                Lines(&[(12.5, 21.5), (17.5, 21.5)]),
            ],
            Icon::Higher => &[Lines(&[(8.0, 18.5), (15.0, 11.5), (22.0, 18.5)])],
            Icon::Lower => &[Lines(&[(8.0, 11.5), (15.0, 18.5), (22.0, 11.5)])],
            Icon::Speaker => &[Lines(&SPEAKER), Arc(16.5, 15.0, 5.0, -42.0, 42.0), Arc(16.5, 15.0, 9.6, -45.0, 45.0)],
            Icon::Muted => {
                &[Lines(&SPEAKER), Lines(&[(19.5, 12.0), (25.5, 18.0)]), Lines(&[(25.5, 12.0), (19.5, 18.0)])]
            }
            Icon::Headphones => &[
                Arc(15.0, 16.0, 10.0, 180.0, 360.0),
                Lines(&[(5.0, 20.0), (5.0, 16.0)]),
                Lines(&[(25.0, 20.0), (25.0, 16.0)]),
                Box(5.0, 18.0, 4.0, 7.0, 1.6),
                Box(21.0, 18.0, 4.0, 7.0, 1.6),
            ],
            Icon::Moon => &[Arc(14.62, 15.38, 10.5, 8.9, 261.1), Arc(20.0, 10.0, 8.6, 54.6, 215.4)],
            Icon::Dice => &[
                Box(5.0, 5.0, 20.0, 20.0, 5.0),
                Circle(11.0, 11.0, 0.5),
                Circle(19.0, 19.0, 0.5),
                Circle(15.0, 15.0, 0.5),
            ],
            Icon::SkipBack => {
                &[Filled(&[(22.5, 8.0), (12.5, 15.0), (22.5, 22.0), (22.5, 8.0)]), Lines(&[(8.0, 8.5), (8.0, 21.5)])]
            }
            Icon::SkipOn => {
                &[Filled(&[(7.5, 8.0), (17.5, 15.0), (7.5, 22.0), (7.5, 8.0)]), Lines(&[(22.0, 8.5), (22.0, 21.5)])]
            }
            Icon::Battery => &[
                Box(3.5, 9.0, 20.0, 12.0, 3.5),
                Lines(&[(27.0, 13.5), (27.0, 16.5)]),
                Lines(&[(8.5, 14.0), (8.5, 16.0)]),
                Lines(&[(13.0, 14.0), (13.0, 16.0)]),
            ],
            Icon::Play => &[Filled(&[(10.5, 6.5), (24.0, 15.0), (10.5, 23.5), (10.5, 6.5)])],
            Icon::Pause => &[Lines(&[(10.5, 8.0), (10.5, 22.0)]), Lines(&[(19.5, 8.0), (19.5, 22.0)])],
            Icon::Shelf => &[
                Lines(&[(6.0, 5.0), (6.0, 25.0)]),
                Lines(&[(13.0, 5.0), (13.0, 25.0)]),
                Lines(&[(19.5, 6.5), (25.0, 24.5)]),
            ],
            Icon::Trailer => {
                &[Box(3.5, 6.0, 23.0, 18.0, 4.0), Filled(&[(13.0, 11.5), (18.5, 15.0), (13.0, 18.5), (13.0, 11.5)])]
            }
            Icon::Check => &[Lines(&[(8.0, 15.5), (13.0, 20.5), (22.5, 10.0)])],
            Icon::Alert => &[Lines(&[(15.0, 8.0), (15.0, 16.5)]), Lines(&[(15.0, 22.0), (15.0, 22.2)])],
            Icon::Previous => &[Lines(&[(18.0, 8.0), (11.0, 15.0), (18.0, 22.0)])],
            Icon::Next => &[Lines(&[(12.0, 8.0), (19.0, 15.0), (12.0, 22.0)])],
        }
    }
}

impl Shape {
    /// Distance to the shape, below 0 inside it.
    fn distance(&self, p: Vec2) -> f32 {
        let line = |points: &[(f32, f32)]| {
            let pairs = points.windows(2).map(|ends| {
                let (from, to) = (Vec2::from(ends[0]), Vec2::from(ends[1]));
                let along = to - from;
                let t = ((p - from).dot(along) / along.length_squared().max(0.0001)).clamp(0.0, 1.0);
                (p - from - along * t).length()
            });
            pairs.fold(f32::MAX, f32::min)
        };
        let half = STROKE / 2.0;
        match *self {
            Shape::Lines(points) => line(points) - half,
            Shape::Filled(points) => {
                let crossings = points.windows(2).filter(|ends| {
                    let (a, b) = (Vec2::from(ends[0]), Vec2::from(ends[1]));
                    (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
                });
                if crossings.count() % 2 == 1 { -1.0 } else { line(points) - 1.0 }
            }
            Shape::Circle(x, y, radius) => ((p - v(x, y)).length() - radius).abs() - half,
            Shape::Arc(x, y, radius, from, to) => {
                let middle = v(x, y);
                let past = |angle: f32| (angle - from).rem_euclid(360.0);
                let away = if past((p - middle).to_angle().to_degrees()) <= to - from {
                    ((p - middle).length() - radius).abs()
                } else {
                    let end = |angle: f32| (p - middle - Vec2::from_angle(angle.to_radians()) * radius).length();
                    end(from).min(end(to))
                };
                away - half
            }
            Shape::Box(left, top, width, height, radius) => {
                let size = v(width, height) / 2.0;
                let q = (p - v(left, top) - size).abs() - size + radius;
                (q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - radius).abs() - half
            }
        }
    }
}

/// White ink with soft edges, one byte per channel.
fn pixels(icon: Icon, size: u32) -> Vec<u8> {
    let scale = size as f32 / SIZE;
    let shapes = icon.shapes();
    let dots = (0..size * size).flat_map(|i| {
        let p = v((i % size) as f32 + 0.5, (i / size) as f32 + 0.5) / scale;
        let away = shapes.iter().map(|shape| shape.distance(p)).fold(f32::MAX, f32::min);
        [255, 255, 255, ((0.5 - away * scale).clamp(0.0, 1.0) * 255.0) as u8]
    });
    dots.collect()
}

fn draw(
    scale: Res<UiScale>,
    window: Option<Single<&Window>>,
    mut icons: Query<(Ref<Drawn>, &mut ImageNode)>,
    mut images: ResMut<Assets<Image>>,
    mut ready: Local<HashMap<(Icon, u32), Handle<Image>>>,
    mut last: Local<f32>,
) {
    let now = scale.0 * window.map_or(1.0, |window| window.scale_factor());
    let resized = std::mem::replace(&mut *last, now) != now;
    if resized {
        ready.clear();
    }
    for (drawn, mut node) in &mut icons {
        if !resized && !drawn.is_changed() {
            continue;
        }
        let size = ((drawn.1 * now).round() as u32).clamp(4, 512);
        let handle = ready.entry((drawn.0, size)).or_insert_with(|| {
            let extent = Extent3d { width: size, height: size, depth_or_array_layers: 1 };
            let format = TextureFormat::Rgba8UnormSrgb;
            let picture = pixels(drawn.0, size);
            images.add(Image::new(extent, TextureDimension::D2, picture, format, RenderAssetUsages::RENDER_WORLD))
        });
        node.image = handle.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_have_ink_and_stay_inside() {
        use Icon::*;
        for icon in [
            Home,
            Search,
            Deals,
            Add,
            Settings,
            Star,
            StarFilled,
            Play,
            Pause,
            Shelf,
            Trailer,
            Check,
            Alert,
            Previous,
            Next,
            Out,
            Folder,
            Up,
            Program,
            Disc,
            Controller,
            Minus,
            Close,
            Download,
            Erase,
            Power,
            Pulse,
            Link,
            Again,
            Heart,
            HeartFilled,
            Bell,
            Info,
            Chart,
            Ring,
            Square,
            Triangle,
            View,
            Menu,
            Sift,
            Higher,
            Lower,
            Chat,
            Speaker,
            Muted,
            Headphones,
            Moon,
            Dice,
            SkipBack,
            SkipOn,
            Battery,
            Record,
            Camera,
            Microphone,
        ] {
            let size = 40;
            let ink = pixels(icon, size);
            let alpha = |x: u32, y: u32| ink[((y * size + x) * 4 + 3) as usize];
            assert!((0..size).all(|i| alpha(i, 0) == 0 && alpha(i, size - 1) == 0 && alpha(0, i) == 0), "{icon:?}");
            assert!(ink.iter().skip(3).step_by(4).filter(|a| **a > 200).count() > 40, "{icon:?}");
        }
    }
}
