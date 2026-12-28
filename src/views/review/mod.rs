//! The year in review, over the whole window: the game's own art, a few words on it, and a picture to save at the end.
//! The content of the pages comes from `crate::review`.
mod card;
mod dots;
pub mod pages;

use super::{Draw, Screen, Slide};
use crate::{
    backdrop::Stage,
    camera::Camera,
    motion::{Feel, Spring, passed},
    review::Page,
    state::App,
    views::drawn,
    words::name,
};
use bevy::prelude::*;
use onlauncher_core::history::{Date, Year};

/// How far the art swings when a page turns.
const SWING: f32 = 0.16;
/// Darkness behind the text, about as much as on You.
const DARK: f32 = 1.3;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_systems(
        Update,
        (stage, pages::update, dots::update, card::update)
            .chain()
            .in_set(Draw)
            .after(super::switch)
            .run_if(drawn(Screen::Review)),
    );
}

/// The art comes from the side of the direction that was pressed, and is blurred behind the last page.
fn stage(
    time: Res<Time>,
    app: Res<App>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(&Screen, &Slide)>,
    mut stage: ResMut<Stage>,
    mut camera: ResMut<Camera>,
    mut hazy: Local<Spring>,
    mut last: Local<Option<usize>>,
) {
    let seen = screens.iter().find(|(screen, _)| **screen == Screen::Review).map_or(0.0, |(_, slide)| slide.seen());
    let Some(review) = &app.review else {
        *last = None;
        stage.blur = stage.blur.max(seen * hazy.at);
        stage.veil = stage.veil.max(Vec2::new(0.42, 0.3) * hazy.at.min(1.0) * seen.sqrt());
        // You takes over from here, and it must not get lighter behind the text in between.
        stage.shade = stage.shade.max(DARK);
        return;
    };
    let screen = window.size() / scale.0;
    stage.origin = Vec2::new(screen.x * (0.5 + 0.42 * review.way), screen.y / 2.0);
    stage.travel = Vec2::new(review.way, 0.0);
    match last.replace(review.at) {
        Some(at) if at != review.at => camera.push(Vec2::new(review.way * SWING, 0.0)),
        Some(_) => {}
        None => {
            stage.origin = screen / 2.0;
            *hazy = Spring::rest(0.0);
        }
    }
    hazy.follow((review.page() == Page::Picture) as u8 as f32, Feel::NORMAL, passed(&time));
    let hazy = hazy.at.clamp(0.0, 1.0);
    stage.blur = stage.blur.max(seen * hazy);
    stage.veil = stage.veil.max(Vec2::new(0.42, 0.3) * seen * hazy);
    stage.shade = stage.shade.max(DARK * (1.0 - hazy));
}

/// Such as "12 December".
fn day(date: Date) -> String {
    date.text(date)
}

/// The time that the numbers cover, when that is not a whole year.
fn span(year: &Year, today: Date) -> Option<String> {
    match (year.since, year.so_far) {
        (Some(since), true) => Some(format!("{} to {}", day(since), day(today))),
        (Some(since), false) => Some(format!("Since {}", day(since))),
        (None, true) => Some(format!("Until {}", day(today))),
        (None, false) => None,
    }
}

/// The title of a game, also of one that is no longer in the library.
fn title(app: &App, year: &Year, id: &str) -> String {
    let own = app.games.iter().find(|game| game.id == id).map(|game| game.title.as_str());
    let known = own.or_else(|| year.games.iter().find(|total| total.id == id).map(|total| total.title.as_str()));
    name(known.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlauncher_core::{Config, history::History};

    #[test]
    fn it_says_what_it_counted() {
        let date = |year, month, day| Date { year, month, day };
        let mut year = Year::new(&History::default(), &Config::default(), 2026, date(2026, 12, 27));
        assert_eq!(span(&year, date(2026, 12, 27)), Some("Until 27 December".into()));
        year.since = Some(date(2026, 4, 3));
        assert_eq!(span(&year, date(2026, 12, 27)), Some("3 April to 27 December".into()));
        year.so_far = false;
        assert_eq!(span(&year, date(2027, 1, 2)), Some("Since 3 April".into()));
        year.since = None;
        assert_eq!(span(&year, date(2027, 1, 2)), None);
    }
}
