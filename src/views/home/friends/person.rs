//! One person in the panel, and the content around the face.
use super::{
    Now,
    pieces::{self, Around, Face},
    places::{ART, FACE, Kind, Spot},
};
use crate::{
    friends::{Friend, Status},
    input::Click,
    motion::{Feel, Spring},
    parts::Line,
    state::Action,
    theme,
    views::kit::Kit,
};
use bevy::prelude::*;

pub struct Person {
    pub id: String,
    pub looks: Friend,
    pub face: Face,
    pub place: [Spring; 2],
    pub size: Spring,
    /// Online or offline, for the colours of the face.
    pub here: Spring,
    pub dot: Color,
    pub wait: f32,
    pub around: Vec<Surroundings>,
    pub click: Option<usize>,
}

/// The content around a face, or content that is just leaving.
pub struct Surroundings {
    pub spot: Spot,
    /// The text it was built with.
    pub words: [String; 2],
    pub parts: Around,
    pub seen: Spring,
    pub art: Spring,
    /// The face was close once, so this no longer waits for it.
    pub met: bool,
    pub click: Option<usize>,
}

impl Person {
    /// Moves the person. False when nothing of them is left.
    pub fn follow(
        &mut self,
        kit: &mut Kit,
        lines: &mut Query<&mut Line>,
        now: &Now,
        index: Option<usize>,
        held: &mut f32,
    ) -> bool {
        let spot = index.and_then(|index| now.spot(index));
        let leaving = spot.is_none();
        self.wait -= kit.dt();
        if self.wait <= 0.0 || leaving {
            let feel = if leaving { Feel::QUICK } else { Feel::POP };
            self.size.follow(!leaving as u8 as f32, kit.still.feel(feel), kit.dt());
        }
        if let Some(spot) = spot.filter(|_| self.wait <= 0.0 || self.size.at > 0.0) {
            self.place[0].follow(spot.face.x, now.pace, kit.dt());
            self.place[1].follow(spot.face.y, now.pace, kit.dt());
        }
        let place = Vec2::new(self.place[0].at, self.place[1].at);
        let gone = leaving && self.size.at < 0.02
            || !leaving && !now.view.contains(&place.y) && spot.is_some_and(|spot| !now.view.contains(&spot.face.y));
        if gone {
            kit.commands.entity(self.face.root).despawn();
            for around in self.around.drain(..) {
                remove(&mut kit.commands, &around.parts);
            }
            return false;
        }

        let click = index.filter(|_| now.open);
        let selected = now.open && index == Some(now.at);
        let size = self.size.at.max(0.0);
        // How much of the person is on the plate.
        let own = spot.map(|spot| spot.area).unwrap_or_default();
        let covered = own.intersect(now.white);
        let covered =
            now.lit * covered.width().max(0.0) * covered.height().max(0.0) / (own.width() * own.height()).max(1.0);

        let mut press = 1.0;
        let arrived = self.wait <= 0.0;
        let mut newer = self.around.len();
        self.around.retain_mut(|around| {
            newer -= 1;
            let current = newer == 0 && spot.is_some_and(|spot| spot.kind == around.spot.kind);
            let at = PersonState { place, arrived, click, selected };
            around.follow(kit, now, at, current, &mut press, held)
        });

        // The face shrinks together with the content around it, towards the same centre.
        let own_face = spot.is_some_and(|spot| spot.kind == Kind::Face);
        if own_face {
            press = if selected { now.tapped } else { 1.0 };
            *held = if selected { kit.press(self.face.root) } else { *held };
        }
        let click = click.filter(|_| own_face);
        clickable(kit, self.face.root, &mut self.click, click);
        let half = Vec2::splat(FACE / 2.0);
        let middle = own.center();
        let settled = middle + (place + half - middle) * press - half;
        kit.put(self.face.root, settled - Vec2::Y * now.scroll, Vec2::splat(size * press));

        // Colours: grey and faint while offline.
        let status = self.looks.status;
        let is_here = status != Status::Offline;
        self.here.follow(is_here as u8 as f32, Feel::NORMAL, kit.dt());
        let here = self.here.at.clamp(0.0, 1.0);
        kit.paint(self.face.root, pieces::AWAY_FACE.mix(&theme::face(&self.looks.name), here));
        kit.paint(self.face.letter, theme::FAINT.mix(&theme::WHITE, here));
        kit.fade(self.face.shade, 0.45 + 0.55 * here);
        if is_here {
            let part = 1.0 - (-14.0 * kit.dt()).exp();
            let goal = dot(status);
            let near = (self.dot.to_srgba().to_vec4() - goal.to_srgba().to_vec4()).length() < 0.004;
            // Mixing alone never quite reaches the goal, and would keep the screen active.
            self.dot = if near { goal } else { self.dot.mix(&goal, part) };
        }
        kit.paint(self.face.dot, self.dot);
        kit.put(self.face.dot, Vec2::ZERO, Vec2::splat(here));
        if let Ok(mut line) = lines.get_mut(self.face.dot) {
            line.set_if_neq(Line(theme::DARK.mix(&theme::WHITE, covered.clamp(0.0, 1.0))));
        }
        true
    }
}

/// The state of the person that a card or text belongs to.
struct PersonState {
    place: Vec2,
    arrived: bool,
    click: Option<usize>,
    selected: bool,
}

impl Surroundings {
    /// `current` is whether this content is still in use. False when it is gone.
    fn follow(
        &mut self,
        kit: &mut Kit,
        now: &Now,
        at: PersonState,
        current: bool,
        press: &mut f32,
        held: &mut f32,
    ) -> bool {
        let from = at.place - self.spot.face;
        self.met |= current && at.arrived && from.length() < 70.0;
        let shown = current && self.met;
        self.seen.follow(shown as u8 as f32, if shown { Feel::from(13.0) } else { Feel::from(26.0) }, kit.dt());
        if !current && self.seen.at < 0.02 {
            remove(&mut kit.commands, &self.parts);
            return false;
        }
        if self.seen.at > 0.04 {
            self.art.follow(current as u8 as f32, kit.still.feel(Feel::from(9.0)), kit.dt());
        }
        if self.spot.kind != Kind::Row {
            clickable(kit, self.parts.top, &mut self.click, at.click.filter(|_| current));
        }
        let own_press = kit.press(self.parts.top);
        // Cards are as wide as the panel, so they only move up and down.
        let aside = if self.spot.kind == Kind::Card { 0.0 } else { from.x };
        let spot_at = self.spot.area.min + Vec2::new(aside, from.y) - Vec2::Y * now.scroll;
        let on_plate = if at.selected && current { now.tapped } else { 1.0 };
        if current {
            *press = own_press * on_plate;
            *held = if at.selected { own_press } else { *held };
        }
        for part in [self.parts.back, self.parts.light].into_iter().flatten() {
            kit.put(part, spot_at, Vec2::splat(own_press * on_plate));
        }
        kit.put(self.parts.top, spot_at, Vec2::splat(on_plate));
        for part in [self.parts.back, self.parts.light, Some(self.parts.top)].into_iter().flatten() {
            kit.fade(part, self.seen.at);
        }
        if let Some(art) = self.parts.art {
            kit.put(art, Vec2::new(-ART.x * (1.0 - self.art.at), 0.0), Vec2::ONE);
        }
        true
    }
}

/// Gives a part a click action, or removes it.
fn clickable(kit: &mut Kit, part: Entity, old: &mut Option<usize>, new: Option<usize>) {
    if std::mem::replace(old, new) == new {
        return;
    }
    match new {
        Some(index) => kit.commands.entity(part).insert((Click(Action::Friend(index)), Pickable::default())),
        None => kit.commands.entity(part).insert(Pickable::IGNORE).remove::<Click>(),
    };
}

pub fn dot(status: Status) -> Color {
    match status {
        Status::Online | Status::Offline => theme::ONLINE,
        Status::Away => theme::AWAY,
        Status::Busy => theme::BUSY,
    }
}

fn remove(commands: &mut Commands, around: &Around) {
    for part in [around.back, around.light, Some(around.top)].into_iter().flatten() {
        commands.entity(part).despawn();
    }
}
