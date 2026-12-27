//! The quick menu, which comes in from the right over any screen.
use super::{Draw, unit};
use crate::words::name;
use crate::{
    backdrop::{Boot, INSET, Stage},
    clock,
    friends::{Friends, Group},
    input::Click,
    motion::{Feel, Spring, Still, snap},
    parts::{
        Fade, Icon, Paint, Pose,
        board::{self, Board, Card, End as Tail, Face, Head, How, Items, Row, Touched},
        filling,
    },
    quick::{DARK, End, Page, Spot, Tool},
    rest::Rest,
    state::{Action, App},
    theme,
    worker::Worker,
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use onlauncher_core::desk::{Power, Press};

/// Near black, one step in how much a single veil lets through would show as a stripe on something white.
const VEILS: usize = 2;
/// From the right edge of the screen to the board.
const SIDE: f32 = INSET + 46.0;

/// Height of a row with a friend.
pub const FRIEND: f32 = 84.0;

#[derive(Component)]
struct Shade;
/// Everything goes black before the PC turns off.
#[derive(Component)]
struct Night;
#[derive(Component)]
struct Menu;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(PostStartup, setup)
        .add_systems(Update, touch.before(Draw))
        .add_systems(Update, (menu, shade).chain().in_set(Draw).run_if(|boot: Res<Boot>| boot.ready()));
}

fn setup(mut images: ResMut<Assets<Image>>, mut commands: Commands) {
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(INSET),
        right: px(INSET),
        top: px(INSET),
        bottom: px(INSET),
        border_radius: BorderRadius::all(px(44)),
        ..default()
    };
    let picture = ImageNode { image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() };
    for _ in 0..VEILS {
        commands.spawn((
            Shade,
            node.clone(),
            picture.clone(),
            Paint(theme::WHITE),
            Fade(0.0),
            Pickable::IGNORE,
            GlobalZIndex(35),
        ));
    }
    let picture =
        ImageNode { image: images.add(night()), image_mode: NodeImageMode::Stretch, color: Color::NONE, ..default() };
    commands.spawn((Night, filling(), picture, Paint(theme::WHITE), Fade(0.0), Pickable::IGNORE, GlobalZIndex(90)));
    commands.spawn((
        Night,
        filling(),
        BackgroundColor(Color::NONE),
        Paint(Color::BLACK),
        Fade(0.0),
        Pickable::IGNORE,
        GlobalZIndex(91),
    ));
}

fn picture(size: UVec2, color: [u8; 3], alpha: impl Fn(f32, f32) -> f32) -> Image {
    let dots = (0..size.x * size.y).flat_map(|i| {
        let at = Vec2::new((i % size.x) as f32 + 0.5, (i / size.x) as f32 + 0.5) / size.as_vec2();
        [color[0], color[1], color[2], (alpha(at.x, at.y) * 255.0).round().clamp(0.0, 255.0) as u8]
    });
    let extent = Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 };
    Image::new(
        extent,
        TextureDimension::D2,
        dots.collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Dark at the edges first.
fn night() -> Image {
    picture(UVec2::new(256, 144), [0; 3], |x, y| (Vec2::new(x - 0.5, y - 0.5).length() * 1.7).clamp(0.0, 1.0).powi(2))
}

/// Hides what is behind the board and dims the rest, on a window this wide. There are several on top of each other.
fn veil(wide: f32) -> Image {
    picture(UVec2::new(1024, 1), [7, 7, 10], |x, _| {
        let from_right = (1.0 - x) * wide;
        let edge = SIDE + board::WIDTH;
        let part = |from: f32, to: f32| ((from_right - from) / (to - from)).clamp(0.0, 1.0);
        let seen = 0.02
            + 0.02 * part(0.0, edge)
            + 0.33 * part(edge, edge + 460.0)
            + 0.18 * part(edge + 460.0, wide.max(edge + 900.0));
        // The interface mixes light and not numbers, which needs a stronger shade for the same look.
        1.0 - seen.powf(2.2 / VEILS as f32)
    })
}

fn menu(
    time: Res<Time>,
    app: Res<App>,
    friends: Res<Friends>,
    rest: Res<Rest>,
    still: Res<Still>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut stage: ResMut<Stage>,
    mut menus: Query<(Entity, &mut Board, &mut Pose, &mut Fade), With<Menu>>,
    mut catcher: Local<Option<Entity>>,
    mut seen: Local<Spring>,
    mut commands: Commands,
) {
    let open = app.quick.open;
    let dt = time.delta_secs().min(0.05);
    seen.follow(open as u8 as f32, if open { Feel::NORMAL } else { Feel::QUICK }, dt);
    let here = seen.at.clamp(0.0, 1.0);
    if stage.sunk != here {
        stage.sunk = here;
    }
    if open && catcher.is_none() {
        // A click next to the menu closes it.
        *catcher = Some(commands.spawn((filling(), Click(Action::Quick), GlobalZIndex(35))).id());
    } else if !open && let Some(catcher) = catcher.take() {
        commands.entity(catcher).despawn();
    }
    let Ok((entity, mut board, mut pose, mut fade)) = menus.single_mut() else {
        if open {
            let node = Node {
                position_type: PositionType::Absolute,
                right: px(SIDE),
                top: px(INSET + 40.0),
                bottom: px(INSET + 62.0),
                width: px(board::WIDTH),
                ..default()
            };
            let start = Pose::at(if still.0 { 0.0 } else { board::WIDTH + SIDE }, 0.0);
            commands.spawn((
                Menu,
                node,
                contents(&app, &friends, &rest),
                start,
                Fade(0.0),
                Pickable::IGNORE,
                GlobalZIndex(36),
            ));
        }
        return;
    };
    if !open && here < 0.004 {
        commands.entity(entity).despawn();
        return;
    }
    // On its way out it keeps showing what it had.
    if open {
        board.set_if_neq(contents(&app, &friends, &rest));
    }
    let way = if still.0 { 0.0 } else { (1.0 - seen.at) * (board::WIDTH + SIDE) };
    let at = Vec2::new(snap(way, unit(&window, &scale)), 0.0);
    if pose.at != at {
        pose.at = at;
    }
    fade.set_if_neq(Fade((here * 3.0).min(1.0)));
}

fn shade(
    app: Res<App>,
    time: Res<Time>,
    stage: Res<Stage>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut images: ResMut<Assets<Image>>,
    mut shades: Query<(&mut Fade, &mut ImageNode), With<Shade>>,
    mut nights: Query<(&mut Fade, Has<ImageNode>), (With<Night>, Without<Shade>)>,
    mut made_for: Local<u32>,
    mut dark: Local<f32>,
) {
    let wide = (window.width() / scale.0 - 2.0 * INSET).round().max(1.0) as u32;
    if stage.sunk > 0.0 && std::mem::replace(&mut *made_for, wide) != wide {
        let image = images.add(veil(wide as f32));
        shades.iter_mut().for_each(|(_, mut picture)| picture.image = image.clone());
    }
    for (mut fade, _) in &mut shades {
        fade.set_if_neq(Fade(stage.sunk));
    }
    let step = time.delta_secs().min(0.05) / DARK;
    *dark = if app.quick.ending.is_some() { (*dark + step).min(1.0) } else { (*dark - step).max(0.0) };
    for (mut fade, edges) in &mut nights {
        let part = if edges { *dark * 2.0 } else { (*dark - 0.25) / 0.7 };
        fade.set_if_neq(Fade(part.clamp(0.0, 1.0)));
    }
}

/// What the mouse did.
fn touch(mut touched: MessageReader<Touched>, menus: Query<(), With<Menu>>, worker: Res<Worker>, mut app: ResMut<App>) {
    for touch in touched.read().filter(|touch| menus.contains(touch.board)) {
        let spot = app.quick_rows().into_iter().flatten().find(|spot| id(*spot) == touch.id);
        let Some(spot) = spot.filter(|_| app.quick.open) else { continue };
        app.gamepad = false;
        match (touch.how, spot) {
            (How::Click, _) => app.act(Action::QuickAt(spot), &worker),
            (How::Hold, Spot::End(end)) => app.hold_quick(end),
            (How::Slide(percent), Spot::Volume) => app.slide_volume(percent),
            _ => {}
        }
    }
}

/// Tells one thing on the board from the next.
pub fn id(spot: Spot) -> u32 {
    match spot {
        Spot::Song(press) => match press {
            Press::Previous => 0,
            Press::Pause => 1,
            Press::Next => 2,
        },
        Spot::Volume => 10,
        Spot::SoundTo => 11,
        Spot::Tool(tool) => 20 + tool as u32,
        Spot::End(End::Close) => 30,
        Spot::End(End::Power(power)) => 31 + power as u32,
        Spot::Output(at) => 100 + at as u32,
        Spot::Friend(at) => 10_000 + at as u32,
    }
}

fn contents(app: &App, friends: &Friends, rest: &Rest) -> Board {
    let quick = &app.quick;
    let rows = app.quick_rows();
    let spots = || rows.iter().flatten().copied();
    let focus = Some(id(app.quick_spot()));
    if quick.page == Page::Power {
        let filled = quick.filling.map_or(quick.ending.is_some() as u8 as f32, |(_, full)| full);
        let ends = spots().filter_map(|spot| match spot {
            Spot::End(end) => Some(Row { height: 104.0, ..end_row(end, focus == Some(id(spot))) }),
            _ => None,
        });
        let playing = app.playing.as_ref().and_then(|id| app.games.iter().find(|game| game.id == *id));
        let note = playing.map(|game| format!("{} is still open", name(&game.title))).unwrap_or_default();
        return Board {
            head: Head::Words("See you later".into(), note),
            cards: vec![Card { id: 9, items: Items::Rows(ends.collect()), last: false }],
            focus,
            filled,
            centered: true,
        };
    }

    let mut notes: Vec<_> = rest.pads().into_iter().map(|pad| note(Icon::Controller, pad.charge)).collect();
    notes.extend(quick.facts.battery.map(|charge| note(Icon::Battery, Some(charge))));
    if quick.facts.online == Some(false) {
        notes.push((Icon::Alert, "No network".into(), true));
    }
    let mut cards: Vec<_> = song(app).into_iter().chain(sound(app)).collect();
    if quick.page == Page::Main {
        cards.extend(people(app, friends, usize::MAX));
        let tools = spots().filter_map(|spot| {
            let Spot::Tool(tool) = spot else { return None };
            let (picture, words) = match tool {
                Tool::Search => (Icon::Search, "Search"),
                Tool::Picker => (Icon::Dice, "Pick for me"),
                Tool::Sleep => (Icon::Moon, "Sleep"),
                Tool::Off => (Icon::Power, "Turn off"),
            };
            Some(board::Tool { id: id(spot), picture, words: words.into() })
        });
        cards.push(Card { id: 4, items: Items::Tools(tools.collect()), last: true });
    }
    Board { head: Head::Time(clock::now(app.config.comfort.clock), notes), cards, focus, ..default() }
}

/// What plays, if something does.
pub fn song(app: &App) -> Option<Card> {
    let song = app.quick.facts.song.as_ref()?;
    let rows = app.quick_rows();
    let button = |press, picture| {
        rows.iter().flatten().any(|spot| *spot == Spot::Song(press)).then_some((id(Spot::Song(press)), picture))
    };
    let sleeve = board::Sleeve {
        picture: app.sleeve().cloned(),
        title: name(&song.title),
        artist: name(&song.artist),
        buttons: [
            button(Press::Previous, Icon::SkipBack),
            button(Press::Pause, if song.playing { Icon::Pause } else { Icon::Play }),
            button(Press::Next, Icon::SkipOn),
        ],
    };
    Some(Card { id: 1, items: Items::Song(sleeve), last: false })
}

/// The volume, and where the sound goes.
pub fn sound(app: &App) -> Option<Card> {
    let speakers = app.quick.facts.speakers.as_ref()?;
    let picture = if speakers.muted { Icon::Muted } else { Icon::Speaker };
    let mut sound = vec![Row { end: Tail::Slider(speakers.percent), ..Row::new(id(Spot::Volume), picture, "Volume") }];
    if app.quick.page == Page::Outputs {
        // As many as fit, even on a PC with a lot of them.
        let height = (560.0 / speakers.outputs.len().max(1) as f32).clamp(44.0, 88.0);
        sound.extend(speakers.outputs.iter().enumerate().map(|(at, output)| Row {
            height,
            end: Tail::Chosen(at == speakers.at),
            ..Row::new(id(Spot::Output(at)), Icon::Headphones, name(&output.name))
        }));
    } else if speakers.outputs.len() > 1 {
        let name = speakers.output().map(|output| output.name.clone()).unwrap_or_default();
        sound.push(Row { end: Tail::Value(name), ..Row::new(id(Spot::SoundTo), Icon::Headphones, "Sound to") });
    }
    Some(Card { id: 2, items: Items::Rows(sound), last: false })
}

/// Friends that play something, `most` at the most.
pub fn people(app: &App, friends: &Friends, most: usize) -> Option<Card> {
    let people = app.quick_rows().into_iter().flatten().filter_map(|spot| {
        let Spot::Friend(at) = spot else { return None };
        let entry = app.friends.people.get(at).filter(|entry| entry.group == Group::Playing)?;
        let friend = friends.list.get(entry.index)?;
        let playing = friend.playing.as_ref()?;
        Some(Row {
            height: FRIEND,
            face: Face::Person(friend.avatar.clone(), theme::face(&friend.name)),
            note: name(&playing.title),
            end: Tail::Cover(playing.cover.clone()),
            ..Row::new(id(spot), Icon::Controller, name(&friend.name))
        })
    });
    let people: Vec<_> = people.take(most).collect();
    (!people.is_empty()).then_some(Card { id: 3, items: Items::Rows(people), last: false })
}

pub fn note(picture: Icon, charge: Option<onlauncher_core::desk::Charge>) -> (Icon, String, bool) {
    let words = charge.map(|charge| format!("{}%", charge.percent)).unwrap_or_default();
    (picture, words, charge.is_some_and(|charge| charge.is_low()))
}

fn end_row(end: End, focused: bool) -> Row {
    let (picture, words, hold) = match end {
        End::Power(Power::Sleep) => (Icon::Moon, "Sleep", false),
        End::Power(Power::Restart) if focused => (Icon::Again, "Hold to restart", true),
        End::Power(Power::Restart) => (Icon::Again, "Restart", true),
        End::Power(Power::Off) if focused => (Icon::Power, "Hold to turn off", true),
        End::Power(Power::Off) => (Icon::Power, "Turn off", true),
        End::Close => (Icon::Close, "Close onlauncher", false),
    };
    Row { hold, ..Row::new(id(Spot::End(end)), picture, words) }
}
