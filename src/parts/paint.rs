//! Puts places, sizes and see-through-ness together, so that several movements can act on one node.
use super::Exit;
use bevy::{platform::collections::HashSet, prelude::*, ui::UiSystems};

pub fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Contrast>().add_systems(PostUpdate, (pose, paint).before(UiSystems::Prepare));
}

/// Where a node is drawn, compared to where the layout puts it. This is the only thing that writes `UiTransform`,
/// so moving something never costs a new layout.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
#[require(UiTransform)]
pub struct Pose {
    /// Set by the screen that owns the node.
    pub at: Vec2,
    pub scale: Vec2,
    /// Turned by so many radians.
    pub tilt: f32,
    /// Set by `Flow` while something arrives or leaves.
    pub drift: Vec2,
    /// Set by `Exit` while a game takes over.
    pub away: Vec2,
    /// Set by `Press`.
    pub press: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self { at: Vec2::ZERO, scale: Vec2::ONE, tilt: 0.0, drift: Vec2::ZERO, away: Vec2::ZERO, press: 1.0 }
    }
}

impl Pose {
    pub fn at(x: f32, y: f32) -> Self {
        Self { at: Vec2::new(x, y), ..default() }
    }
}

fn pose(mut nodes: Query<(&Pose, &mut UiTransform), Changed<Pose>>) {
    for (pose, mut transform) in &mut nodes {
        let place = pose.at + pose.drift + pose.away;
        transform.set_if_neq(UiTransform {
            translation: Val2::px(place.x, place.y),
            scale: pose.scale * pose.press,
            rotation: Rot2::radians(pose.tilt),
        });
    }
}

/// How visible a node and everything in it is, from 0 to 1.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Fade(pub f32);

impl Default for Fade {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The colour of a text, picture or shape before it is faded.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Paint(pub Color);

/// The colour of an outline, or of a border when there is no outline, before it is faded.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Line(pub Color);

/// How dark the `BoxShadow` below a node is before it is faded.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Shade(pub f32);

/// Whether grey words and thin lines stand out more.
#[derive(Resource, Clone, Copy, Default, PartialEq)]
pub struct Contrast(pub bool);

/// Greys go most of the way to the end they are closer to. Colours that say something keep their hue.
fn stronger(color: Color) -> Color {
    let Srgba { red, green, blue, alpha } = color.to_srgba();
    let alpha = if alpha > 0.0 { alpha.powf(0.45) } else { 0.0 };
    let grey = red.max(green).max(blue) - red.min(green).min(blue) < 0.08;
    let end = if red > 0.5 { 1.0 } else { 0.0 };
    let by = if grey { 0.65 } else { 0.0 };
    let part = |part: f32| part + (end - part) * by;
    Color::srgba(part(red), part(green), part(blue), alpha)
}

fn paint(
    contrast: Res<Contrast>,
    faded: Query<Entity, Or<(Changed<Fade>, Changed<Exit>)>>,
    painted: Query<Entity, Or<(Changed<Paint>, Changed<Line>, Changed<Shade>)>>,
    all: Query<Entity, Or<(With<Paint>, With<Line>)>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    fades: Query<&Fade>,
    exits: Query<&Exit>,
    mut nodes: Query<(
        Option<&Paint>,
        Option<&Line>,
        Option<(&mut TextColor, Option<&mut TextShadow>)>,
        Option<&mut ImageNode>,
        Option<&mut BackgroundColor>,
        Option<&mut BorderColor>,
        Option<&mut Outline>,
        Option<(&Shade, &mut BoxShadow)>,
    )>,
    mut dirty: Local<HashSet<Entity>>,
) {
    dirty.clear();
    if contrast.is_changed() {
        dirty.extend(&all);
    }
    dirty.extend(&painted);
    for entity in &faded {
        dirty.insert(entity);
        dirty.extend(children.iter_descendants(entity));
    }
    for &entity in &*dirty {
        let Ok((paint, line, text, image, fill, border, outline, shadow)) = nodes.get_mut(entity) else { continue };
        if paint.is_none() && line.is_none() && shadow.is_none() {
            continue;
        }
        let around = std::iter::once(entity).chain(parents.iter_ancestors(entity));
        let seen: f32 = around
            .map(|e| fades.get(e).map_or(1.0, |fade| fade.0.clamp(0.0, 1.0)) * exits.get(e).map_or(1.0, Exit::seen))
            .product();
        let shown = |color: Color| color.with_alpha(color.alpha() * seen);
        let clear = |color: Color| if contrast.0 { stronger(color) } else { color };
        if let Some(&Paint(color)) = paint {
            let color = if text.is_some() || image.is_some() { clear(color) } else { color };
            if let Some((mut text, shadow)) = text {
                text.set_if_neq(TextColor(shown(color)));
                if let Some(mut shadow) = shadow {
                    shadow.color = shown(color);
                }
            } else if let Some(mut image) = image {
                if image.color != shown(color) {
                    image.color = shown(color);
                }
            } else if let Some(mut fill) = fill {
                fill.set_if_neq(BackgroundColor(shown(color)));
            }
        }
        if let Some((&Shade(dark), mut shadow)) = shadow {
            shadow.0.iter_mut().for_each(|style| style.color = Color::BLACK.with_alpha(dark * seen));
        }
        let Some(color) = line.map(|line| clear(line.0)) else { continue };
        // Every node has a border colour, so the outline has to be asked first.
        if let Some(mut outline) = outline {
            if outline.color != shown(color) {
                outline.color = shown(color);
            }
        } else if let Some(mut border) = border {
            border.set_if_neq(BorderColor::all(shown(color)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_multiply_on_the_way_down() {
        let mut app = App::new();
        app.init_resource::<Contrast>().add_systems(Update, paint);
        let leaf = app.world_mut().spawn((Paint(Color::WHITE), BackgroundColor(Color::NONE), Fade(0.5))).id();
        let middle = app.world_mut().spawn(Node::default()).add_child(leaf).id();
        let root = app.world_mut().spawn(Fade(0.5)).add_child(middle).id();
        app.update();
        assert_eq!(app.world().get::<BackgroundColor>(leaf), Some(&BackgroundColor(Color::WHITE.with_alpha(0.25))));
        app.world_mut().entity_mut(root).insert(Fade(1.0));
        app.update();
        assert_eq!(app.world().get::<BackgroundColor>(leaf), Some(&BackgroundColor(Color::WHITE.with_alpha(0.5))));
    }
}
