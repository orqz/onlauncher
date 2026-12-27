//! The words and covers of a page. What is closer to the eye comes from further away and arrives later, so a turn has
//! depth.
use super::{Screen, day, span, title};
use crate::{
    art::Art,
    backdrop::INSET,
    clock,
    input::Click,
    motion::Still,
    parts::{
        Fit, Flow, Icon, Paint, Pop, Press, at, dark_pill, filling, label, main_button, picture, stars, stars_width,
        tag,
    },
    review::{Page, Review},
    state::{Action, App},
    theme,
    views::{
        home,
        you::{fact, number, pieces},
    },
    words::name,
    worker::Worker,
};
use bevy::prelude::*;
use onlauncher_core::{
    Game,
    history::{Date, time_of_day},
};

const LOGO: Vec2 = Vec2::new(620.0, 250.0);
const LOW_LOGO: Vec2 = Vec2::new(420.0, 130.0);
const LOGO_PIXELS: u32 = 800;
/// From the bottom of the screen to that of the words.
const BOTTOM: f32 = INSET + 96.0;
/// Free space right of the covers.
const RIGHT: f32 = 100.0;
const GAP: f32 = 24.0;
/// The most room that words next to covers need.
const WORDS: f32 = 640.0;
/// Seconds to wait for a logo before the title is written instead.
const PATIENCE: f32 = 0.35;
/// An evening starts at five.
const EVENING: u32 = 17;

/// The page, the revision of the review, whether the logo is there, and the size of the screen.
type About = (Page, u32, bool, Vec2);

/// A page on the screen, and what it was made from.
struct Group {
    about: About,
    root: Entity,
    /// Everything that moves by itself, and how far it comes.
    parts: Vec<(Entity, f32)>,
}

#[derive(Default)]
pub struct Memory {
    group: Option<Group>,
    /// Pages on their way out, and the seconds they have left.
    old: Vec<(Entity, f32)>,
    waited: f32,
    button: Option<Entity>,
}

pub fn update(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    worker: Res<Worker>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(Entity, &Screen)>,
    mut art: ResMut<Art>,
    mut flows: Query<&mut Flow>,
    mut presses: Query<&mut Press>,
    mut commands: Commands,
    mut memory: Local<Memory>,
) {
    let memory = &mut *memory;
    let dt = time.delta_secs().min(0.05);
    memory.old.retain_mut(|(root, left)| {
        *left -= dt;
        if *left <= 0.0 {
            commands.entity(*root).despawn();
        }
        *left > 0.0
    });
    let review = app.review.as_ref();
    // Everything of the other pages is loaded before it is turned to.
    for game in review.iter().flat_map(|review| &review.art).filter_map(|&at| app.games.get(at)) {
        if let Some(hero) = app.hero(game) {
            art.hero(&hero, &worker);
        }
        if let Some(logo) = app.logo(game) {
            art.get(&logo, LOGO_PIXELS, &worker);
        }
    }
    let named = review.and_then(|review| named(review, &app));
    let logo = named.as_ref().and_then(|(game, _)| app.logo((*game)?)).filter(|logo| !art.failed(logo));
    let there = logo.as_ref().is_some_and(|logo| art.get(logo, LOGO_PIXELS, &worker).is_some());
    let screen = window.size() / scale.0;
    let about = review.map(|review| (review.page(), review.revision, there, screen));
    if memory.group.as_ref().map(|group| &group.about) != about.as_ref() {
        // The same page again, because of its logo or the window. It only changes places.
        let same = memory.group.as_ref().zip(review).is_some_and(|(group, review)| group.about.0 == review.page());
        memory.waited += dt;
        let hold = logo.is_some() && !there && memory.waited < PATIENCE;
        let way = review.map_or(1.0, |review| review.way);
        if let Some(group) = memory.group.take_if(|_| !(hold && same)) {
            for (order, (part, far)) in group.parts.into_iter().enumerate() {
                if let Ok(mut flow) = flows.get_mut(part) {
                    let to = match review {
                        Some(_) if same => Vec2::ZERO,
                        Some(_) => Vec2::new(-way * far, 0.0),
                        None => Vec2::new(0.0, 60.0),
                    };
                    flow.leave(order.min(4) / 2, to);
                }
            }
            memory.old.push((group.root, 0.8));
            memory.button = None;
        }
        if let (Some(review), Some(about), false, Some((root, _))) =
            (review, about, hold, screens.iter().find(|(_, screen)| **screen == Screen::Review))
        {
            memory.waited = 0.0;
            let root = commands.spawn((filling(), Pickable::IGNORE, ChildOf(root))).id();
            let mut page = Drawing {
                commands: &mut commands,
                app: &app,
                review,
                root,
                screen,
                way: if same { 0.0 } else { way },
                still: still.0,
                parts: vec![],
            };
            let title = named.map(|(_, title)| title).unwrap_or_default();
            memory.button = page.draw(logo.filter(|_| there), &title);
            memory.group = Some(Group { about, root, parts: page.parts });
        }
    } else {
        memory.waited = 0.0;
    }
    if review.is_some_and(|review| review.tap)
        && let Some(mut press) = memory.button.and_then(|button| presses.get_mut(button).ok())
    {
        press.tap();
    }
}

/// The game that a page is about, if it is still in the library, and its title.
fn named<'a>(review: &Review, app: &'a App) -> Option<(Option<&'a Game>, String)> {
    let year = &review.year;
    let id = match review.page() {
        Page::Most => &year.games.first()?.id,
        Page::Longest => &year.longest.as_ref()?.id,
        Page::Stars => &year.rated.first()?.0,
        _ => return None,
    };
    Some((app.games.iter().find(|game| game.id == *id), title(app, year, id)))
}

struct Drawing<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    app: &'a App,
    review: &'a Review,
    root: Entity,
    screen: Vec2,
    way: f32,
    still: bool,
    parts: Vec<(Entity, f32)>,
}

impl Drawing<'_, '_, '_> {
    /// A part of the page. The next one always comes from a little further away.
    fn part(&mut self, parent: Entity, node: Node) -> Entity {
        let far = 90.0 + 55.0 * self.parts.len() as f32;
        // The words before need a moment to leave.
        let flow = Flow::arrive(self.parts.len() + 2, Vec2::new(self.way * far, 0.0));
        let part = self.commands.spawn((node, flow, Pickable::IGNORE, ChildOf(parent))).id();
        self.parts.push((part, far));
        part
    }

    fn head(&mut self, column: Entity, words: String) {
        let head = self.part(column, Node::default());
        self.commands.spawn((tag(words, 21.0, theme::WHITE, theme::OUTLINE), ChildOf(head)));
    }

    /// The logo, or the title of a game without one.
    fn logo(&mut self, column: Entity, logo: Option<std::path::PathBuf>, title: &str, room: Vec2) {
        let node = Node { margin: UiRect { top: px(34), bottom: px(30), ..default() }, ..default() };
        let part = self.part(column, node);
        match logo {
            Some(logo) => {
                _ = self
                    .commands
                    .spawn((picture(Some(logo), LOGO_PIXELS, Fit::Within(room), Node::default()), ChildOf(part)))
            }
            None => {
                let (words, size) = home::fit(title, WORDS, &[(84.0, 1), (66.0, 2), (52.0, 3)]);
                let words = (
                    theme::text(words, size, 800, Color::NONE),
                    Paint(theme::WHITE),
                    Node { max_width: px(WORDS), ..default() },
                );
                self.commands.spawn((words, ChildOf(part)));
            }
        }
    }

    fn number(&mut self, column: Entity, figures: &[(u32, &'static str)]) {
        let node = Node {
            margin: UiRect { left: px(-5), top: px(18), bottom: px(26), ..default() },
            align_items: AlignItems::FlexEnd,
            ..default()
        };
        let row = self.part(column, node);
        number(self.commands, row, figures, !self.still);
    }

    fn facts(&mut self, column: Entity, facts: &[(String, &str)]) {
        let node = Node { height: px(40), column_gap: px(36), align_items: AlignItems::Center, ..default() };
        let row = self.part(column, node);
        for (number, words) in facts {
            fact(self.commands, row, number, words);
        }
    }

    /// Covers in the corner on the right, as many as there is room for.
    fn covers(&mut self, head: &str, width: f32, games: &[(&str, String, Option<u8>)]) {
        let room = (self.screen.x - RIGHT - theme::EDGE - WORDS) / (width + GAP);
        let most = if self.screen.x > 2000.0 { 4.0 } else { 3.0 };
        let games = &games[..games.len().min(room.clamp(0.0, most) as usize)];
        let Some(count) = games.len().checked_sub(1) else { return };
        let size = Vec2::new(width, width * 1.5);
        let all = count as f32 * (width + GAP) + width;
        let place = Node {
            left: auto(),
            top: auto(),
            right: px(RIGHT),
            bottom: px(BOTTOM),
            ..at(0.0, 0.0, all, size.y + 108.0)
        };
        let around = self.commands.spawn((place, Pickable::IGNORE, ChildOf(self.root))).id();
        if !head.is_empty() {
            let part = self.part(around, at(0.0, 0.0, all, 44.0));
            // The art is not darkened as high as this.
            let pill =
                Node { height: px(44), padding: px(20).horizontal(), align_items: AlignItems::Center, ..default() };
            self.commands.spawn((dark_pill(pill), Pickable::IGNORE, ChildOf(part))).with_child(label(
                head,
                21.0,
                600,
                theme::WHITE,
            ));
        }
        for (index, (id, under, rating)) in games.iter().enumerate() {
            let x = index as f32 * (width + GAP);
            let part = self.part(around, at(x, 60.0, width, size.y + 48.0));
            let card =
                self.commands.spawn((at(0.0, 0.0, size.x, size.y), Pop::up(), Pickable::IGNORE, ChildOf(part))).id();
            cover(self.commands, self.app, card, title(self.app, &self.review.year, id), id, 22.0);
            let below = self
                .commands
                .spawn((
                    Node {
                        height: px(34),
                        align_items: AlignItems::Center,
                        ..at(4.0, size.y + 12.0, width - 8.0, 34.0)
                    },
                    Pickable::IGNORE,
                    ChildOf(part),
                ))
                .id();
            match rating {
                Some(halves) => _ = self.commands.spawn((stars(*halves, 26.0, theme::WHITE), ChildOf(below))),
                None => _ = self.commands.spawn((label(under.as_str(), 23.0, 600, theme::WHITE), ChildOf(below))),
            }
        }
    }

    /// Returns the button of the page.
    fn draw(&mut self, logo: Option<std::path::PathBuf>, title: &str) -> Option<Entity> {
        let year = &self.review.year;
        let today = Date::playing();
        let last = self.review.page() == Page::Picture;
        let place = Node {
            left: px(theme::EDGE),
            bottom: px(if last { 0.0 } else { BOTTOM }),
            top: if last { px(0) } else { auto() },
            ..default()
        };
        let column = Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            justify_content: JustifyContent::Center,
            ..place
        };
        let column = self.commands.spawn((column, Pickable::IGNORE, ChildOf(self.root))).id();
        let head = || match year.since {
            Some(since) => format!("Since {} {}", day(since), since.year),
            None => year.year.to_string(),
        };
        match self.review.page() {
            Page::Hours => {
                self.head(column, head());
                self.number(column, &pieces(year.seconds / 60));
                self.facts(column, &[(days(year.days), "played"), (games(year.games.len()), "")]);
            }
            Page::Most => {
                self.head(column, "Most played".into());
                self.logo(column, logo, title, LOGO);
                let played = year.games.first().map_or(0, |total| total.seconds);
                self.facts(column, &[(hours(played), "played"), (many(year.sessions, "session", "sessions"), "")]);
                let others: Vec<_> =
                    year.games.iter().skip(1).map(|total| (total.id.as_str(), hours(total.seconds), None)).collect();
                self.covers("And then", 190.0, &others);
            }
            Page::Longest => {
                let longest = year.longest.as_ref()?;
                let evening = time_of_day(longest.start).0 >= EVENING;
                self.head(column, if evening { "Longest evening" } else { "Longest session" }.into());
                self.logo(column, logo, title, LOW_LOGO);
                self.number(column, &pieces((longest.seconds / 60).max(1)));
                let clock = self.app.config.comfort.clock;
                let times = format!("{} to {}", clock::at(clock, longest.start), clock::at(clock, longest.end));
                self.facts(column, &[(day(Date::of_play(longest.start)), ""), (times, "")]);
            }
            Page::Finished => {
                self.head(column, "Finished".into());
                self.number(column, &[(year.finished.len() as u32, "")]);
                if let Some((id, _)) = year.finished.first() {
                    let (title, _) = home::fit(&super::title(self.app, year, id), 420.0, &[(32.0, 1)]);
                    self.facts(column, &[(title, if year.finished.len() == 1 { "" } else { "was the last one" })]);
                }
                let covers: Vec<_> = year.finished.iter().map(|(id, date)| (id.as_str(), day(*date), None)).collect();
                self.covers("", 230.0, &covers);
            }
            Page::Stars => {
                let (id, rating) = year.rated.first()?;
                self.head(column, "Your best rated".into());
                self.logo(column, logo, title, Vec2::new(LOGO.x, 220.0));
                let row = self.part(column, Node { width: px(stars_width(84.0)), height: px(84), ..default() });
                self.commands.spawn((stars(rating.halves(), 84.0, theme::WHITE), ChildOf(row)));
                // Only the first line, and never one that has to be cut.
                let note = self.app.config.note(id).lines().next().unwrap_or_default().trim();
                let quote = name(&format!("“{note}”"));
                if !note.is_empty() && home::fit(&quote, WORDS + 160.0, &[(40.0, 2)]).0 == quote {
                    let row =
                        self.part(column, Node { margin: px(34).top(), max_width: px(WORDS + 160.0), ..default() });
                    self.commands.spawn((
                        theme::text(quote, 40.0, 500, Color::NONE),
                        Paint(theme::WHITE),
                        ChildOf(row),
                    ));
                }
                let others: Vec<_> = year
                    .rated
                    .iter()
                    .skip(1)
                    .map(|(id, rating)| (id.as_str(), String::new(), Some(rating.halves())))
                    .collect();
                self.covers("You also rated", 190.0, &others);
            }
            Page::Picture => {
                self.head(column, span(year, today).unwrap_or_else(|| year.year.to_string()));
                let words = if year.so_far {
                    format!("Your {} so far", year.year)
                } else {
                    format!("That was your {}", year.year)
                };
                let row = self
                    .part(column, Node { width: px(super::card::LEFT), margin: UiRect::vertical(px(34)), ..default() });
                let (words, size) = home::fit(&words, super::card::LEFT, &[(84.0, 1), (66.0, 1), (66.0, 2), (52.0, 4)]);
                self.commands.spawn((theme::text(words, size, 800, Color::NONE), Paint(theme::WHITE), ChildOf(row)));
                let row = self.part(column, Node::default());
                let button = self
                    .commands
                    .spawn((main_button("Save picture", Icon::Download), Click(Action::Accept), ChildOf(row)))
                    .id();
                let row =
                    self.part(column, Node { margin: px(26).top(), max_width: px(super::card::LEFT), ..default() });
                self.commands.spawn((
                    theme::text("Stays on this PC until you share it", 23.0, 500, Color::NONE),
                    Paint(theme::SOFT),
                    ChildOf(row),
                ));
                return Some(button);
            }
        }
        None
    }
}

/// The cover of a game that fills `parent`, or its title.
pub fn cover(commands: &mut Commands, app: &App, parent: Entity, title: String, id: &str, radius: f32) {
    let round = || BorderRadius::all(px(radius));
    let ground = Color::srgb(0.086, 0.086, 0.106);
    let node = Node {
        border_radius: round(),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        padding: px(14).all(),
        ..filling()
    };
    let ground =
        commands.spawn((node, BackgroundColor(Color::NONE), Paint(ground), Pickable::IGNORE, ChildOf(parent))).id();
    match app.games.iter().find(|game| game.id == id).and_then(|game| app.cover(game)) {
        Some(path) => {
            let node = Node { border_radius: round(), ..filling() };
            commands
                .spawn((picture(Some(path), super::card::COVER_PIXELS, Fit::Cover(2.0 / 3.0), node), ChildOf(parent)));
        }
        None => {
            let (words, size) = home::fit(&title, 140.0, &[(22.0, 4), (18.0, 6)]);
            let words =
                (theme::text(words, size, 700, Color::NONE), TextLayout::justify(Justify::Center), Paint(theme::SOFT));
            commands.spawn((words, ChildOf(ground)));
        }
    }
}

pub fn hours(seconds: u64) -> String {
    match seconds / 3600 {
        0 => format!("{} min", (seconds / 60).max(1)),
        hours => format!("{hours} h"),
    }
}

fn many(count: usize, one: &str, more: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {more}") }
}

pub fn days(count: usize) -> String {
    many(count, "day", "days")
}

pub fn games(count: usize) -> String {
    many(count, "game", "games")
}
