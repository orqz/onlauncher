//! Everything about the price of one game: what it costs and whether to buy it now on the left, every place that
//! sells it on the right, and what it has cost so far, or what it is about, at the bottom.
mod chart;
mod film;
mod shops;
mod words;

use super::{LEFT, Look, saving};
use crate::{
    backdrop::{Boot, INSET, Other, Stage},
    state::App,
    views::{Draw, Screen, Slide, unit},
};
use bevy::prelude::*;

/// Width of a card on the right, and its distance from the right edge of the screen.
const CARD: f32 = 410.0;
const ASIDE: f32 = 218.0;
/// How much further the selected card reaches to the left.
const REACH: f32 = 36.0;
/// Heights from the top of the screen.
const HEAD: f32 = 58.0;
const TAG: f32 = 292.0;
const PRICE: f32 = 334.0;
const VERDICT: f32 = 516.0;
const BUTTONS: f32 = 599.0;
const LOWEST: f32 = 722.0;
const BELOW: f32 = 770.0;

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Layout>().add_systems(
        Update,
        (measure, words::update, shops::update, chart::update, film::update, stage)
            .chain()
            .in_set(Draw)
            .after(super::Deals)
            .run_if(ready),
    );
}

/// Also while the page is on its way out.
fn ready(boot: Res<Boot>, app: Res<App>, screens: Query<(&Screen, &Slide)>, mut was: Local<bool>) -> bool {
    let leaving = screens.iter().any(|(screen, slide)| *screen == Screen::Price && slide.seen() > 0.0);
    let now = boot.ready() && (leaving || Screen::of(&app) == Screen::Price);
    // Once more at the end, to let go of everything.
    now || std::mem::replace(&mut *was, now)
}

/// Sizes in layout units.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    screen: Vec2,
    /// Pixels per unit.
    unit: f32,
    /// How visible the page is.
    seen: f32,
}

impl Layout {
    /// Where the cards start.
    fn shops(&self) -> f32 {
        self.screen.x - ASIDE - CARD
    }

    /// Width of what stands on the left.
    fn room(&self) -> f32 {
        (self.shops() - REACH - 40.0 - LEFT).clamp(400.0, 1330.0)
    }
}

fn measure(
    window: Single<&Window>,
    scale: Res<UiScale>,
    screens: Query<(&Screen, &Slide)>,
    mut layout: ResMut<Layout>,
) {
    let seen = screens.iter().find(|(screen, _)| **screen == Screen::Price).map_or(0.0, |(_, slide)| slide.seen());
    layout.set_if_neq(Layout { screen: window.size() / scale.0, unit: unit(&window, &scale), seen });
}

/// The art of the game, as it was where the page was opened.
fn stage(mut app: ResMut<App>, layout: Res<Layout>, screens: Query<(&Screen, &Slide)>, mut stage: ResMut<Stage>) {
    let app = app.bypass_change_detection();
    if let Some(sheet) = &mut app.shop.sheet {
        sheet.tap = false;
    }
    let row = screens.iter().find(|(screen, _)| **screen == Screen::Deals).map_or(0.0, |(_, slide)| slide.seen());
    // One of them comes while the other goes, and the shade stays.
    stage.row = (row + layout.seen).min(1.0);
    // Less of the art fits next to the words there, so more of them stand on it.
    if layout.screen.x < 2200.0 {
        stage.veil = Vec2::new(0.42, 0.16) * layout.seen;
    }
    let Some(sheet) = &app.shop.sheet else { return };
    let (id, picture, soft) = match &sheet.game {
        Some((id, hero)) => (id.clone(), hero.clone(), false),
        None => {
            let id = format!("deal {} {}", app.deal, sheet.title);
            match Look::of(&sheet.deal, app.deal_art(&sheet.deal), sheet.since + app.settle) {
                // What is there stays until it is known what comes next.
                Look::Waiting => return,
                Look::Wide(hero) => (id, Some(hero), false),
                Look::Small { picture, .. } => (id, Some(picture), true),
                Look::Nothing => (id, None, false),
            }
        }
    };
    let origin = Vec2::new(INSET + 600.0, layout.screen.y / 2.0);
    stage.other = Some(Other { id, title: sheet.title.clone(), picture, soft, near: vec![], origin, travel: Vec2::X });
}

/// The node of a page, which goes with it. A new page starts over.
#[derive(Default)]
struct Root {
    number: u64,
    size: Vec2,
    node: Option<Entity>,
}

impl Root {
    /// The number of the page to draw on and its node, and whether that is new. None when nothing is open.
    /// What a closed page showed stays until it has faded out.
    fn keep(&mut self, app: &App, layout: &Layout, screen: Entity, commands: &mut Commands) -> Option<(Entity, bool)> {
        let open = app.shop.sheet.as_ref().map(|sheet| sheet.number);
        let gone = open.is_none() && layout.seen <= 0.0;
        let other = open.is_some_and(|number| number != self.number || self.size != layout.screen);
        if (gone || other)
            && let Some(old) = self.node.take()
        {
            commands.entity(old).despawn();
        }
        let number = open?;
        let new = self.node.is_none();
        (self.number, self.size) = (number, layout.screen);
        let node = *self
            .node
            .get_or_insert_with(|| commands.spawn((crate::parts::filling(), Pickable::IGNORE, ChildOf(screen))).id());
        Some((node, new))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input::Click,
        state::{Action, Tab, prices::News},
        views::parts::tests::{run, stage as headless},
    };
    use onlauncher_core::{
        Deal,
        meta::deals::{Money, Prices, Shops, Wishes, shops::Offer},
    };

    #[test]
    fn draws_every_shop_and_clears_up() {
        let deal = Deal {
            title: "Cake".into(),
            store: "Steam".into(),
            price: 5.0,
            normal_price: 10.0,
            savings_percent: 50,
            currency: "EUR".into(),
            url: "https://a".into(),
            ..default()
        };
        let state = App { tab: Tab::Deals, deals: Some(Ok(vec![deal.clone()])), ..default() };
        let mut app = headless(state, Screen::Price);
        app.init_resource::<Layout>()
            .init_resource::<Stage>()
            .init_resource::<crate::backdrop::Glass>()
            .init_resource::<crate::motion::Still>()
            .init_resource::<crate::trailer::Player>()
            .add_systems(Update, (measure, words::update, shops::update, chart::update, film::update, stage).chain());
        let mut entity = app.world_mut().query_filtered::<Entity, With<Screen>>().single(app.world()).unwrap();
        app.world_mut().entity_mut(entity).insert(Slide::default());
        let worker = crate::worker::Worker::default();
        let prices = Prices { offers: vec![deal.clone(); 6], ..default() };
        let key = |shop: &str| Offer {
            shop: shop.into(),
            price: Money::new(700, "EUR"),
            score: Some(4.0),
            code: Some("CAKE".into()),
            url: "https://b".into(),
            ..default()
        };
        let shops = Shops { keys: vec![key("K4G"), key("G2A")], ..default() };
        {
            let mut state = app.world_mut().resource_mut::<App>();
            state.shop.wishes = Some(Wishes::default());
            state.open_prices(deal, &worker);
            state.hear_shop(News::Prices(1, Ok(Box::new(prices))));
            state.hear_shop(News::Shops(1, Ok(Some(Box::new(shops)))));
        }
        run(&mut app, 1.0);
        let count = |app: &mut bevy::app::App| {
            let world = app.world_mut();
            world.query::<&Click>().iter(world).filter(|click| matches!(click.0, Action::Pick(_))).count()
        };
        let all = app.world().resource::<App>().shop.sheet.as_ref().unwrap().offers().count();
        assert_eq!((count(&mut app), all), (10, 10));
        // A window of another size draws it anew, and closing leaves nothing.
        app.world_mut().query::<&mut Window>().single_mut(app.world_mut()).unwrap().resolution.set(2560.0, 1080.0);
        run(&mut app, 1.0);
        assert_eq!(count(&mut app), 10);
        app.world_mut().resource_mut::<App>().close_prices();
        run(&mut app, 0.5);
        assert_eq!(count(&mut app), 0);
        entity = app.world_mut().query_filtered::<Entity, With<Screen>>().single(app.world()).unwrap();
        assert!(app.world().get::<Children>(entity).is_none_or(|children| children.is_empty()));
    }
}
