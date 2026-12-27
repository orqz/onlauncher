//! What is on sale. The selected deal fills the window with its art, and the others travel past in a row below.
mod bar;
mod covers;
mod panel;
mod price;
mod row;
mod words;

use super::{Draw, Screen, Slide, unit};
use crate::{
    backdrop::{Boot, INSET, Other, Stage},
    motion::{Feel, Spring},
    state::App,
};
use bevy::prelude::*;
use onlauncher_core::{Deal, meta::SharpArt};
use std::path::PathBuf;

/// Where the words and the first card start.
const LEFT: f32 = INSET + 196.0;
/// Between the cards and the bottom of the screen.
const BOTTOM: f32 = INSET + 62.0;
/// Seconds to wait for large art before a small picture has to do, and before it is shown sharp as well.
const PATIENCE: f32 = 0.6;
const GIVE_UP: f32 = 3.0;

/// Draws the deals, before the page that opens on top of them.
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
            .run_if(ready),
    );
}

/// Also while the screen is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>, mut was: Local<bool>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Deals && slide.seen() > 0.0);
    let now = boot.ready() && (leaving || Screen::of(&app) == Screen::Deals);
    // Once more at the end, to give the window back to the selected game.
    now || std::mem::replace(&mut *was, now)
}

/// Sizes in layout units.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    /// The middle of the selected card, measured from the top left of the screen.
    middle: Vec2,
    travel: f32,
}

fn measure(window: Single<&Window>, scale: Res<UiScale>, mut layout: ResMut<Layout>) {
    let now = Layout { screen: window.size() / scale.0, unit: unit(&window, &scale), ..*layout };
    layout.set_if_neq(now);
}

/// The best there is to show for a deal at the moment.
#[derive(Clone, PartialEq, Debug)]
enum Look {
    /// The answer may still come.
    Waiting,
    /// Large art, made for this.
    Wide(PathBuf),
    /// Blurred, with the picture itself on it once that is `sure` to be the best.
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

/// Fills the window with the selected deal.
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
    // Words stand all over the art while there are covers.
    veil.follow(app.market.covers() as u8 as f32, Feel::NORMAL, time.delta_secs().min(0.05));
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
        // What is there stays until it is known what comes next.
        Look::Waiting => return,
        // Behind covers it only gives colour.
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

/// "−75%", with a real minus.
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
            views::parts::tests::{run, stage as headless},
        };
        let deal = Deal { title: "Cake".into(), normal_price: 9.99, savings_percent: 50, ..default() };
        let state = App { tab: Tab::Deals, deals: Some(Ok(vec![deal; 58])), ..default() };
        let mut app = headless(state, Screen::Deals);
        app.init_resource::<Layout>()
            .init_resource::<Stage>()
            .init_resource::<crate::backdrop::Glass>()
            .init_resource::<crate::motion::Still>()
            .add_systems(Update, (measure, row::update, words::update, stage).chain());
        // Which cards there are, by what a click on them does.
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
