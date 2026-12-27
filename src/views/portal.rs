//! Opening a game: its cover opens up into the window, and everything around it is pushed aside by its edges. Going back
//! closes it again, back to the cover it came from. It can turn around at any point of the way.
use super::Screen;
use crate::{
    motion::{Feel, Spring, Still},
    state::App,
};
use bevy::prelude::*;
use std::path::PathBuf;

/// How much of the way the cover itself is still seen in it, before the art of the game has taken over.
const COVER: (f32, f32) = (0.03, 0.30);
/// How far apart its edges and what they push are.
const ROOM: f32 = 10.0;

/// The cover of the selected game on the screen that it opens from, in layout units.
#[derive(Clone, Default)]
pub struct Slot {
    pub place: Rect,
    pub radius: f32,
    /// The picture, and the width it is loaded at.
    pub cover: Option<(PathBuf, u32)>,
}

#[derive(Resource, Default)]
pub struct Portal {
    /// Where the open page came from. None when it did not open like this.
    from: Option<Screen>,
    /// Something else took over half way, so it just fades.
    fading: bool,
    seen: f32,
    way: Spring,
    slot: Slot,
    window: Rect,
    /// What the window looked like before: how blurred, and how dark.
    blur: f32,
    dim: f32,
}

/// What has to be drawn of it.
pub struct Opening {
    pub place: Rect,
    pub radius: f32,
    /// How much of the cover is seen, and of everything.
    pub cover: f32,
    pub seen: f32,
}

impl Portal {
    /// It is on its way, in one direction or the other.
    pub fn is_moving(&self) -> bool {
        self.fading || self.from.is_some() && self.way.at > 0.0 && self.way.at < 1.0
    }

    /// The screen that makes way for it, and how much is seen of that.
    pub fn around(&self) -> Option<(Screen, f32)> {
        let at = self.way.at;
        self.from.filter(|_| !self.fading).map(|screen| (screen, 1.0 - ((at - 0.35) / 0.35).clamp(0.0, 1.0)))
    }

    /// How blurred and how dark the window is around it. Everything but the game goes out of focus.
    pub fn behind(&self) -> (f32, f32) {
        let far = smooth(self.way.at * 3.2) * self.seen;
        (self.blur.max(far), self.dim.max(0.45 * far))
    }

    /// How much is seen of what comes with the page.
    pub fn inside(&self) -> f32 {
        ((self.way.at - 0.5) / 0.4).clamp(0.0, 1.0)
    }

    /// Screens call this in every frame while they are seen.
    pub fn starts_at(&mut self, slot: Slot) {
        self.slot = slot;
    }

    pub fn cover(&self) -> Option<&(PathBuf, u32)> {
        self.slot.cover.as_ref()
    }

    pub fn opening(&self) -> Option<Opening> {
        let at = self.way.at.clamp(0.0, 1.0);
        self.is_moving().then(|| Opening {
            place: self.place(),
            radius: self.slot.radius + (44.0 - self.slot.radius) * (at * 3.0).min(1.0),
            cover: 1.0 - smooth((at - COVER.0) / (COVER.1 - COVER.0)),
            seen: self.seen,
        })
    }

    fn place(&self) -> Rect {
        let (slot, window, at) = (self.slot.place, self.window, self.way.at.clamp(0.0, 1.0));
        Rect { min: slot.min.lerp(window.min, at), max: slot.max.lerp(window.max, at) }
    }

    /// How far something at this place, compared to the cover, is pushed: -1 is before it, 0 in line with it, 1 after it.
    pub fn push(&self, screen: Screen, side: IVec2) -> Vec2 {
        if self.from != Some(screen) || self.way.at <= 0.0 {
            return Vec2::ZERO;
        }
        let (place, slot) = (self.place(), self.slot.place);
        let room = ROOM * (self.way.at * 8.0).min(1.0);
        let by = |side: i32, before: f32, after: f32| match side {
            ..=-1 => before - room,
            0 => 0.0,
            1.. => after + room,
        };
        Vec2::new(
            by(side.x, place.min.x - slot.min.x, place.max.x - slot.max.x),
            by(side.y, place.min.y - slot.min.y, place.max.y - slot.max.y),
        )
    }
}

fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

/// Runs before the screens move, so it knows the cover from the frame before.
pub fn advance(
    time: Res<Time>,
    still: Res<Still>,
    app: Res<App>,
    window: Single<&Window>,
    scale: Res<UiScale>,
    mut portal: ResMut<Portal>,
    mut last: Local<Option<Screen>>,
) {
    let dt = time.delta_secs().min(0.05);
    let portal = &mut *portal;
    portal.window = Rect::from_corners(Vec2::ZERO, window.size() / scale.0).inflate(-crate::backdrop::INSET);
    let current = Screen::of(&app);
    let before = last.replace(current).unwrap_or(current);
    if portal.fading {
        portal.seen -= dt / 0.12;
        if portal.seen <= 0.0 || still.0 {
            (portal.fading, portal.way, portal.from) = (false, Spring::rest(0.0), None);
        }
    }
    // What opens on top of the page and goes back to it leaves the way as it is.
    let over = |screen| matches!(screen, Screen::Options | Screen::Price);
    let kept = portal.from.is_some() && (before == Screen::Page || over(before));
    let page = current == Screen::Page || over(current) && kept;
    let opened = current == Screen::Page && before != Screen::Page && !(over(before) && kept);
    if opened && portal.from.is_some() && portal.way.at >= 1.0 {
        // Back from a game, which always ends at home.
        portal.from = Some(before);
    }
    if opened && (portal.fading || portal.from != Some(before)) {
        (portal.from, portal.fading, portal.way) = (None, false, Spring::rest(0.0));
        if matches!(before, Screen::Library | Screen::Search) && !still.0 && portal.slot.place.width() > 1.0 {
            let calm = before == Screen::Search && !app.grid.is_row();
            (portal.blur, portal.dim) = if calm { (1.0, 0.7) } else { (0.0, 0.0) };
            (portal.from, portal.way) = (Some(before), Spring::rest(0.0));
            (portal.fading, portal.seen) = (false, 1.0);
        }
    }
    let Some(from) = portal.from.filter(|_| !portal.fading) else { return };
    // On the way into a game the page stays as it was, and is back afterwards.
    if app.launching && portal.way.at >= 1.0 {
        return;
    }
    // What it closes towards flies away when a game starts, so it doesn't stay behind.
    if app.launching {
        portal.seen = (portal.seen - dt / 0.08).max(0.0);
    }
    if !page && (current != from || still.0) {
        portal.fading = portal.is_moving() && portal.way.at > 0.05 && !still.0;
        if !portal.fading {
            (portal.way, portal.from) = (Spring::rest(0.0), None);
        }
        return;
    }
    let feel = if page { Feel::from(10.5) } else { Feel::from(13.5) };
    portal.way.follow(page as u8 as f32, still.feel(feel), dt);
    if !page && portal.way.at < 0.0015 {
        portal.way = Spring::rest(0.0);
        portal.from = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn half_way(at: f32) -> Portal {
        Portal {
            from: Some(Screen::Library),
            seen: 1.0,
            way: Spring::rest(at),
            slot: Slot { place: Rect::new(1700.0, 250.0, 1776.0, 342.0), radius: 16.0, cover: None },
            window: Rect::new(18.0, 18.0, 2562.0, 1062.0),
            ..default()
        }
    }

    #[test]
    fn it_goes_from_the_cover_to_the_window() {
        assert_eq!(half_way(0.0).place(), half_way(0.0).slot.place);
        assert_eq!(half_way(1.0).place(), half_way(1.0).window);
        assert!(!half_way(0.0).is_moving() && half_way(0.5).is_moving() && !half_way(1.0).is_moving());
    }

    #[test]
    fn the_way_back_outlives_the_options() {
        let mut state = crate::options::tests::own();
        let mut kept = state.options.take();
        state.tab = crate::state::Tab::Library;
        let mut app = bevy::app::App::new();
        app.insert_resource(state).init_resource::<Time>().init_resource::<UiScale>().init_resource::<Still>();
        app.insert_resource(half_way(0.0)).add_systems(Update, advance);
        app.world_mut().resource_mut::<Portal>().from = None;
        app.world_mut().spawn(Window::default());
        let mut show = |page: bool, options: bool| {
            let mut state = app.world_mut().resource_mut::<App>();
            state.page_open = page;
            if state.options.is_some() != options {
                std::mem::swap(&mut state.options, &mut kept);
            }
            for _ in 0..200 {
                app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 180.0));
                app.update();
            }
            let portal = app.world().resource::<Portal>();
            (portal.from, portal.way.at)
        };
        assert_eq!(show(false, false), (None, 0.0));
        assert_eq!(show(true, false), (Some(Screen::Library), 1.0));
        assert_eq!(show(true, true), (Some(Screen::Library), 1.0));
        assert_eq!(show(true, false), (Some(Screen::Library), 1.0));
        assert_eq!(show(false, false), (None, 0.0));
        // Options that were opened from home have no page to go back to.
        assert_eq!(show(false, true), (None, 0.0));
    }

    #[test]
    fn its_edges_never_catch_up_with_what_they_push() {
        for step in 1..100 {
            let portal = half_way(step as f32 / 100.0);
            let (place, slot) = (portal.place(), portal.slot.place);
            let above = slot.min.y - 14.0 + portal.push(Screen::Library, IVec2::NEG_Y).y;
            let after = slot.max.x + 14.0 + portal.push(Screen::Library, IVec2::X).x;
            assert!(above < place.min.y && after > place.max.x);
            assert_eq!(portal.push(Screen::Search, IVec2::ONE), Vec2::ZERO);
        }
    }
}
