//! What belongs on the third part right now, and where. Nothing is drawn here.
use super::{super::words::shorten, place::Plan, words};
use crate::{
    parts::Icon,
    state::{App, Spot},
};
use bevy::math::{Rect, Vec2};
use onlauncher_core::{Game, achievements::Achievements, history::Date};
use std::path::PathBuf;

/// Where a day stands below its session.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Left,
    Middle,
    Right,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Item {
    Heading(&'static str, String),
    /// Stands for something that is still loading, with this radius.
    Shape(f32),
    /// How many are unlocked. The number itself counts up.
    Number {
        total: usize,
    },
    /// How much of all that is.
    Part,
    Card {
        at: usize,
        tag: &'static str,
        name: String,
        words: String,
        tight: bool,
    },
    Small {
        at: usize,
    },
    /// The name of the small picture in focus.
    Caption,
    All(usize),
    Fan(Vec<PathBuf>),
    Title(&'static str, f32),
    Words(String),
    Button(&'static str, Icon),
    Stars(f32),
    /// The number of stars, next to them while they are changed.
    Score,
    Note {
        size: f32,
    },
    /// A short sentence without a function.
    Remark(String),
    Session,
    /// How long a session was.
    Length(String),
    Day(String, Side),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Wanted {
    pub item: Item,
    pub place: Rect,
    pub spot: Option<Spot>,
    /// Those further down come in later.
    pub order: usize,
}

/// Room for a day, and closer than this two of them would touch.
const DAY: f32 = 150.0;

/// What a caption says about an achievement.
pub fn caption(app: &App, at: usize) -> (String, String) {
    let Some(one) = app.achieved().get(at) else { return (String::new(), String::new()) };
    let about = if one.hidden && !one.unlocked { "Hidden".into() } else { one.description.clone() };
    (one.name.clone(), about)
}

/// The words in the place of the note.
pub fn note(app: &App, room: f32, size: f32) -> String {
    if app.noting() {
        return format!("{}|", app.note().trim_start());
    }
    let words = app.note().split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return "Add a note".into();
    }
    // A note from elsewhere may be longer than two lines.
    let most = (2.0 * room / (size * 0.54)) as usize;
    format!("“{}”", shorten(&words, most.saturating_sub(4)))
}

/// In the order in which they are made, so what is seen first comes first.
pub fn wanted(app: &App, game: &Game, plan: &Plan, today: Date) -> Vec<Wanted> {
    let mut items = vec![];
    achievements(app, game, plan, today, &mut items);
    rating(app, plan, &mut items);
    sessions(app, game, plan, today, &mut items);
    items
}

fn put(items: &mut Vec<Wanted>, order: usize, item: Item, place: Rect, spot: Option<Spot>) {
    items.push(Wanted { item, place, spot, order });
}

fn achievements(app: &App, game: &Game, plan: &Plan, today: Date, items: &mut Vec<Wanted>) {
    let answer = app.achievements(game);
    if answer == Some(&Achievements::None) {
        return;
    }
    put(items, 0, Item::Heading("Achievements", String::new()), plan.heading(), None);
    let (title, about, button, icon) = match answer {
        None => {
            // About where everything will be.
            let number = plan.number();
            let shape = Rect { min: number.min + Vec2::new(6.0, 4.0), max: number.min + Vec2::new(236.0, 148.0) };
            put(items, 0, Item::Shape(26.0), shape, None);
            put(items, 0, Item::Shape(6.0), plan.bar(), None);
            for right in [false, true] {
                put(items, 1, Item::Shape(30.0), plan.card(right, plan.row * 2 - 2), None);
            }
            return;
        }
        Some(Achievements::NotSetUp) => {
            ("See what you\nunlocked", "Needs your free Steam key.".to_owned(), "Connect", Icon::Link)
        }
        Some(Achievements::Refused(problem)) => {
            ("Check your\nSteam key", problem.clone(), "Open settings", Icon::Settings)
        }
        Some(Achievements::Private) => (
            "Your Steam game\ndetails are private",
            "In Steam, open your profile, then Edit Profile and Privacy Settings, and set Game details to Public."
                .to_owned(),
            "Try again",
            Icon::Again,
        ),
        Some(Achievements::Unavailable(problem)) => ("Could not\nload them", problem.clone(), "Try again", Icon::Again),
        Some(Achievements::None) => return,
        Some(Achievements::Known(all)) => {
            let summary = app.summary();
            let icons = summary.icons.len();
            put(items, 0, Item::Number { total: summary.total }, plan.number(), None);
            put(items, 0, Item::Part, plan.bar(), None);
            let date = |at: usize| all[at].when.map(|when| words::day(Date::of(when), today)).unwrap_or_default();
            let rare =
                |at: usize| all[at].share.map(|share| format!("{} have it", words::percent(share))).unwrap_or_default();
            let cards =
                [(summary.latest, "Latest", Spot::Latest, false), (summary.rarest, "Rarest", Spot::Rarest, true)];
            for (at, tag, spot, right) in cards {
                let Some(at) = at else { continue };
                let words = if right { rare(at) } else { date(at) };
                let card = Item::Card { at, tag, name: all[at].name.clone(), words, tight: plan.tight };
                put(items, 1, card, plan.card(right, icons), Some(spot));
            }
            for (order, &at) in summary.icons.iter().enumerate() {
                put(items, 2, Item::Small { at }, plan.icon(order, icons), Some(Spot::Icon(order)));
            }
            put(items, 2, Item::All(summary.total), plan.all(icons), Some(Spot::All));
            put(items, 2, Item::Caption, plan.caption(icons, summary.latest.is_some()), None);
            return;
        }
    };
    // Where these words end is not known before they are drawn, so this is a careful guess.
    let room = plan.heading().width() / 13.5;
    let lines = (about.chars().count() as f32 / room).ceil().max(1.0) as usize;
    let [fan, title_place, words, button_place] = plan.help(lines);
    if answer == Some(&Achievements::NotSetUp) {
        let shots = app.detail(game).map_or(&[][..], |details| &details.screenshots);
        if shots.len() >= 3 {
            put(items, 1, Item::Fan(shots[..3].to_vec()), fan, None);
        }
    }
    put(items, 2, Item::Title(title, if plan.tight { 50.0 } else { 62.0 }), title_place, None);
    put(items, 2, Item::Words(about), words, None);
    put(items, 3, Item::Button(button, icon), button_place, Some(Spot::Help));
}

fn rating(app: &App, plan: &Plan, items: &mut Vec<Wanted>) {
    put(items, 1, Item::Heading("Your rating", String::new()), plan.rating_heading(), None);
    let held = app.page.yours.held.is_some();
    let button = app.halves() == 0 && !held;
    let stars = plan.star_row();
    put(items, 1, Item::Stars(plan.stars), stars, (!button).then_some(Spot::Rating));
    if held {
        let left = Vec2::new(stars.max.x + 26.0, stars.min.y);
        put(items, 0, Item::Score, Rect::from_corners(left, left + Vec2::new(90.0, plan.stars)), None);
    }
    let place = plan.note();
    if app.has_note() {
        put(items, 2, Item::Note { size: if plan.tight { 24.0 } else { 30.0 } }, place, Some(Spot::Note));
    } else {
        put(items, 2, Item::Remark("Not rated yet".into()), place, None);
    }
    // A long note without a rating takes the place of the button, and the stars can still be picked up.
    if button && !app.has_note() {
        put(items, 2, Item::Button("Rate it", Icon::Star), plan.rate(), Some(Spot::Rating));
    } else if button && let Some(stars) = items.iter_mut().find(|wanted| matches!(wanted.item, Item::Stars(_))) {
        stars.spot = Some(Spot::Rating);
    }
}

fn sessions(app: &App, game: &Game, plan: &Plan, today: Date, items: &mut Vec<Wanted>) {
    let sessions = app.played();
    let Some(longest) = sessions.iter().map(|session| session.seconds()).max() else {
        // The store may know more than the history does.
        if let Some(last) = game.last_played.filter(|last| *last > 0) {
            put(items, 2, Item::Heading("Played", String::new()), plan.chart_heading(), None);
            let heading = plan.chart_heading();
            let below = Rect { min: Vec2::new(heading.min.x, heading.max.y + 26.0), max: heading.max + Vec2::Y * 98.0 };
            put(items, 2, Item::Remark(format!("Not played since {}", words::day(Date::of(last), today))), below, None);
        }
        return;
    };
    let all = words::total(app.history.seconds(&game.id), app.history.sessions(&game.id).len());
    put(items, 2, Item::Heading("Played", all), plan.chart_heading(), None);
    let part = |at: usize| sessions[at].seconds() as f32 / longest.max(1) as f32;
    let chosen = lit(app);
    for at in 0..sessions.len() {
        put(items, 3, Item::Session, plan.session(at, part(at)), Some(Spot::Session(at)));
    }
    let bottom = plan.chart().max.y;
    let day = |at: usize| words::day(Date::of(sessions[at].start()), today);
    let below = |at: usize, side: Side| {
        let bar = plan.session(at, 1.0);
        let left = match side {
            Side::Left => bar.min.x,
            Side::Middle => bar.center().x - DAY / 2.0,
            Side::Right => bar.max.x - DAY,
        };
        Rect::new(left, bottom + 15.0, left + DAY, bottom + 38.0)
    };
    let last = sessions.len() - 1;
    let side = |at: usize| match at {
        0 => Side::Left,
        at if at == last && last > 2 => Side::Right,
        _ => Side::Middle,
    };
    let mut ends = vec![0, last];
    ends.dedup();
    let distance = |at: usize| (plan.session(at, 1.0).center().x - plan.session(chosen, 1.0).center().x).abs();
    // The day of the one in focus matters more than those at the ends.
    ends.retain(|&at| at == chosen || distance(at) > DAY);
    if !ends.contains(&chosen) {
        ends.push(chosen);
    }
    for at in ends {
        put(items, 3, Item::Day(day(at), side(at)), below(at, side(at)), None);
    }
    let top = plan.session(chosen, part(chosen));
    let above = Rect::new(top.center().x - 90.0, top.min.y - 36.0, top.center().x + 90.0, top.min.y - 10.0);
    put(items, 3, Item::Length(words::length(sessions[chosen].seconds())), above, None);
}

/// The session that is white: the one in focus, or the longest.
pub fn lit(app: &App) -> usize {
    if let Some(Spot::Session(at)) = app.spot() {
        return at;
    }
    let sessions = app.played();
    sessions.iter().enumerate().max_by_key(|(_, session)| session.seconds()).map_or(0, |(at, _)| at)
}
