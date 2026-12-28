//! The deals. The art of the selected one fills the window, and the others are in a row below.
mod bar;
mod covers;
mod panel;
mod price;
mod row;
mod words;

use super::{Draw, Screen, Slide, unit};
use crate::{
    backdrop::{INSET, Other, Stage},
    motion::{Feel, Spring, passed},
    parts::Icon,
    state::{App, market::WayOut},
    views::drawn,
    words::say,
};
use bevy::prelude::*;
use onlauncher_core::{
    Deal,
    meta::{SharpArt, money},
};
use std::path::PathBuf;

/// Left edge of the text and of the first card.
const LEFT: f32 = INSET + 196.0;
/// Between the cards and the bottom of the screen.
const BOTTOM: f32 = INSET + 62.0;
/// Seconds to wait for large art before a small picture is used, and before that one is also shown sharp.
const PATIENCE: f32 = 0.6;
const GIVE_UP: f32 = 3.0;

/// The systems that draw the deals, before those of the page on top of them.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
struct Deals;

pub fn plugin(app: &mut bevy::app::App) {
    app.add_plugins(price::plugin).init_resource::<Layout>().add_systems(
        Update,
        (measure, bar::update, panel::update, covers::update, row::update, words::update, stage)
            .chain()
            .in_set(Deals)
            .in_set(Draw)
            .after(super::switch)
            .run_if(drawn(Screen::Deals)),
    );
}

/// Sizes in layout units.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    /// The centre of the selected card, from the top left of the screen.
    middle: Vec2,
    travel: f32,
}

fn measure(window: Single<&Window>, scale: Res<UiScale>, mut layout: ResMut<Layout>) {
    let now = Layout { screen: window.size() / scale.0, unit: unit(&window, &scale), ..*layout };
    layout.set_if_neq(now);
}

/// The best available picture for a deal.
#[derive(Clone, PartialEq, Debug)]
enum Look {
    /// The result may still come.
    Waiting,
    /// Large art, made for this size.
    Wide(PathBuf),
    /// Blurred, with the picture itself on top once it is `sure` that there is no better one.
    Small {
        picture: PathBuf,
        cover: bool,
        sure: bool,
    },
    Nothing,
}

impl Look {
    fn of(deal: &Deal, art: Option<&SharpArt>, settle: f32) -> Self {
        if let Some(hero) = art.and_then(|art| art.hero.clone()) {
            return Look::Wide(hero);
        }
        let expected = deal.steam_appid.is_some() && art.is_none();
        if expected && settle < PATIENCE {
            return Look::Waiting;
        }
        let sure = !expected || settle > GIVE_UP;
        if let Some(cover) = art.and_then(|art| art.cover.clone()) {
            return Look::Small { picture: cover, cover: true, sure };
        }
        match deal.image.clone() {
            Some(picture) => Look::Small { picture, cover: false, sure },
            None => Look::Nothing,
        }
    }
}

/// For the button that is offered when there is nothing to show.
fn way_icon(way: WayOut) -> Icon {
    match way {
        WayOut::Search | WayOut::Further => Icon::Search,
        WayOut::Again => Icon::Again,
        WayOut::Clear => Icon::Close,
    }
}

/// The text of a price while it counts. Whole prices count without cents.
fn counted(at: f32, to: f32, currency: &str) -> String {
    let now = if to.fract() == 0.0 { at.round() } else { (at * 100.0).round() / 100.0 };
    // "Free" only at the very end.
    say(&money(now.max(if to >= 0.005 { 0.01 } else { 0.0 }), currency))
}

/// Shows the selected deal in the background.
fn stage(
    mut app: ResMut<App>,
    layout: Res<Layout>,
    screens: Query<(&Screen, &Slide)>,
    mut stage: ResMut<Stage>,
    time: Res<Time>,
    mut veil: Local<Spring>,
) {
    let app = app.bypass_change_detection();
    app.deal_tap = false;
    let slide = screens.iter().find(|(screen, _)| **screen == Screen::Deals).map(|(_, slide)| slide);
    let seen = slide.map_or(0.0, Slide::seen);
    stage.row = seen;
    // With covers there is text all over the art.
    veil.follow(app.market.covers() as u8 as f32, Feel::NORMAL, passed(&time));
    if app.shop.sheet.is_none() {
        stage.veil = Vec2::new(0.42, 0.16) * veil.at * seen;
    }
    let Some(deal) = app.sale().get(app.deal).filter(|_| Screen::of(app) == Screen::Deals) else {
        if Screen::of(app) == Screen::Deals {
            stage.other = None;
        }
        return;
    };
    let (picture, soft) = match Look::of(deal, app.deal_art(deal), app.settle) {
        // The current art stays until the next one is known.
        Look::Waiting => return,
        // Behind covers the art is only used for its colours.
        Look::Wide(hero) => (Some(hero), app.market.covers()),
        Look::Small { picture, .. } => (Some(picture), true),
        Look::Nothing => (None, false),
    };
    let near = [app.deal + 1, app.deal.wrapping_sub(1)].into_iter().filter(|_| app.settle > 0.3);
    let near = near.filter_map(|at| app.deal_art(app.sale().get(at)?)?.hero.clone()).collect();
    stage.other = Some(Other {
        id: format!("deal {} {}", app.deal, deal.title),
        title: deal.title.clone(),
        picture,
        soft,
        near,
        origin: layout.middle,
        travel: Vec2::new(layout.travel, 0.0),
    });
}

/// Such as "−75%", with a real minus.
fn saving(deal: &Deal) -> Option<String> {
    (deal.savings_percent > 0).then(|| format!("−{}%", deal.savings_percent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_art_wins_and_small_art_waits_its_turn() {
        let mut deal = Deal { image: Some("small".into()), steam_appid: Some(7), ..default() };
        let small = |sure| Look::Small { picture: "small".into(), cover: false, sure };
        assert_eq!(Look::of(&deal, None, 0.1), Look::Waiting);
        assert_eq!(Look::of(&deal, None, 1.0), small(false));
        assert_eq!(Look::of(&deal, None, 9.0), small(true));
        let mut art = SharpArt { hero: Some("wide".into()), cover: Some("tall".into()), logo: None };
        assert_eq!(Look::of(&deal, Some(&art), 0.1), Look::Wide("wide".into()));
        art.hero = None;
        assert_eq!(Look::of(&deal, Some(&art), 0.1), Look::Small { picture: "tall".into(), cover: true, sure: true });
        // Not on Steam, so there is nothing to wait for.
        deal.steam_appid = None;
        assert_eq!(Look::of(&deal, None, 0.0), small(true));
        deal.image = None;
        assert_eq!(Look::of(&deal, None, 0.0), Look::Nothing);
    }

    #[test]
    fn draws_only_what_is_near() {
        use crate::{
            input::Click,
            state::{Action, Tab},
            views::testing::{run, stage as headless},
        };
        let deal = Deal { title: "Cake".into(), normal_price: 9.99, savings_percent: 50, ..default() };
        let state = App { tab: Tab::Deals, deals: Some(Ok(vec![deal; 58])), ..default() };
        let mut app = headless(state, Screen::Deals);
        app.init_resource::<Layout>()
            .init_resource::<Stage>()
            .init_resource::<crate::backdrop::Glass>()
            .init_resource::<crate::motion::Still>()
            .add_systems(Update, (measure, row::update, words::update, stage).chain());
        // The visible cards, by the action of a click on them.
        let cards = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            let mut cards: Vec<usize> = world
                .query::<&Click>()
                .iter(world)
                .filter_map(|click| if let Action::Pick(index) = &click.0 { Some(*index) } else { None })
                .collect();
            cards.sort();
            cards
        };
        run(&mut app, 1.0);
        let first = cards(&mut app);
        assert!(first.first() == Some(&0) && first.len() < 12, "{first:?}");
        app.world_mut().resource_mut::<App>().deal = 57;
        run(&mut app, 2.0);
        let last = cards(&mut app);
        assert!(last.contains(&57) && last.len() < 12, "{last:?}");
        assert!(app.world().resource::<Stage>().other.is_some());

        app.world_mut().resource_mut::<App>().deals = Some(Err(String::new()));
        run(&mut app, 0.1);
        assert!(cards(&mut app).is_empty());
    }
}
