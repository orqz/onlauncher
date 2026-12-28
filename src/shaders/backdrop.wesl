// The rounded window with the game's art, and the glass cards on it.
//
// Both use this one shader with the same values, so the glass always shows the part of the art that is behind it, even
// while new art spreads out.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Scene {
    screen: vec4<f32>,   // width and height in pixels, pixels per layout unit, seconds
    wave: vec4<f32>,     // where new art starts to spread in pixels, how far it has spread, reduced motion
    moves: vec4<f32>,    // direction of travel, closeness, dim
    shape: vec4<f32>,    // how far the window has opened, how white it still is, shade behind words, glass
    list: vec4<f32>,     // top and bottom of the list in pixels, distance over which cards fade out, shade behind friends
    has: vec4<f32>,      // whether there is old art and new art, whether both are of the same game, blur
    old_tint: vec4<f32>,
    new_tint: vec4<f32>,
    row: vec4<f32>,      // deeper shade behind a row of cards, whether this draws the row itself, shade over blurred art at the left and from the middle on
    rest: vec4<f32>,     // how far the window has opened beyond the edges of the screen, how much of all this is gone, less work for a slow card
    look: vec4<f32>,     // where the art has moved, how much closer it is for that, how far the window has grown over its frame
    card: vec4<f32>,     // half the size and the corners of the card where new art starts, how far the light is out
    ring: vec4<f32>,     // middle of a wave through the art, how far it got, how strong it is
    portal: vec4<f32>,   // middle and half the size of a game that opens
    glimpse: vec4<f32>,  // its corners, how much of the cover is seen, how much of all of it, whether this draws it
    door: vec4<f32>,     // where the window opens from compared to the middle, and the size of it there
}

@group(1) @binding(0) var<uniform> scene: Scene;
@group(1) @binding(1) var old_art: texture_2d<f32>;
@group(1) @binding(2) var smooth_sampler: sampler;
@group(1) @binding(3) var new_art: texture_2d<f32>;
@group(1) @binding(4) var old_soft: texture_2d<f32>;
@group(1) @binding(5) var new_soft: texture_2d<f32>;
@group(1) @binding(6) var cover: texture_2d<f32>;

// Layout units.
const INSET: f32 = 18.0;
const RADIUS: f32 = 44.0;

// Colours of the button that opens.
const LIGHT: vec3<f32> = vec3<f32>(1.0, 0.922, 0.823);

const GROUND: vec3<f32> = vec3<f32>(0.00303, 0.00303, 0.00368);
const INK: vec3<f32> = vec3<f32>(0.00368, 0.00368, 0.00478);
// These two are mixed like in design tools, so they are not linear.
const SHADE: vec3<f32> = vec3<f32>(0.0275, 0.0275, 0.0392);
const GLASS: vec3<f32> = vec3<f32>(0.0627, 0.0627, 0.0784);

fn box_distance(p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - half_size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

struct Place {
    uv: vec2<f32>,
    // Screen pixels per picture pixel.
    enlarged: f32,
}

// Fills the window with the picture. `shift` never uncovers an edge.
fn place(uv: vec2<f32>, window: vec2<f32>, art: vec2<f32>, zoom: f32, shift: vec2<f32>) -> Place {
    let scale = max(window.x / art.x, window.y / art.y) * zoom;
    let usual = window / (art * scale);
    // The zoom for the camera movement is centred, so that there is the same room on all sides.
    let seen = usual / (1.0 + scene.look.z);
    let spare = 1.0 - seen;
    let anchor = (1.0 - usual) * vec2<f32>(0.5, mix(0.25, 0.6, scene.has.w)) + (usual - seen) * 0.5;
    let start = clamp(anchor + scene.look.xy + shift, vec2<f32>(0.0), max(spare, vec2<f32>(0.0)));
    return Place(start + uv * seen, scale);
}

// Catmull-Rom filtering in five reads: the corners add almost nothing and are left out. Enlarged art stays sharper than
// with plain filtering.
fn sharp(art: texture_2d<f32>, uv: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(art));
    let position = uv * size;
    let middle = floor(position - 0.5) + 0.5;
    let f = position - middle;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let a = (middle - 1.0) / size;
    let b = (middle + w2 / w12) / size;
    let c = (middle + 2.0) / size;
    var sum = textureSampleLevel(art, smooth_sampler, vec2<f32>(b.x, a.y), 0.0).rgb * w12.x * w0.y;
    sum += textureSampleLevel(art, smooth_sampler, vec2<f32>(a.x, b.y), 0.0).rgb * w0.x * w12.y;
    sum += textureSampleLevel(art, smooth_sampler, vec2<f32>(b.x, b.y), 0.0).rgb * w12.x * w12.y;
    sum += textureSampleLevel(art, smooth_sampler, vec2<f32>(c.x, b.y), 0.0).rgb * w3.x * w12.y;
    sum += textureSampleLevel(art, smooth_sampler, vec2<f32>(b.x, c.y), 0.0).rgb * w12.x * w3.y;
    let weight = w12.x * (w0.y + w12.y + w3.y) + w12.y * (w0.x + w3.x);
    return max(sum / weight, vec3<f32>(0.0));
}

// For games without art.
fn ambient(uv: vec2<f32>, tint: vec3<f32>) -> vec3<f32> {
    let time = scene.screen.w;
    let wave = sin(uv.x * 3.1 + time * 0.21) + sin(uv.y * 4.3 - time * 0.17 + uv.x * 2.0);
    let light = smoothstep(-1.6, 2.0, wave) * (1.0 - uv.y * 0.6);
    return mix(INK, tint, light * 0.55);
}

fn picture(art: texture_2d<f32>, soft: texture_2d<f32>, at: Place, glass: bool) -> vec3<f32> {
    if (glass) { return textureSampleLevel(soft, smooth_sampler, at.uv, 0.0).rgb; }
    let blur = scene.has.w;
    if (blur <= 0.0) { return crisp(art, at); }
    let blurred = textureSampleLevel(soft, smooth_sampler, at.uv, 0.0).rgb;
    if (blur >= 1.0) { return blurred; }
    return mix(crisp(art, at), blurred, blur);
}

fn crisp(art: texture_2d<f32>, at: Place) -> vec3<f32> {
    // Art with enough pixels is sharp already, and behind a dark screen the difference is invisible.
    if (at.enlarged > 1.08 && scene.moves.w < 0.7 && scene.rest.z < 0.5) { return sharp(art, at.uv); }
    return textureSampleLevel(art, smooth_sampler, at.uv, 0.0).rgb;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let unit = scene.screen.z;
    let time = scene.screen.w;
    let still = scene.wave.w;
    // Better art for the same game fades in without spreading.
    let calm = max(still, scene.has.z);
    let glass = in.border_radius_x.x > 0.0;
    let from_middle = in.position.xy - scene.screen.xy * 0.5;
    let window = scene.screen.xy - 2.0 * INSET * unit;
    let uv = from_middle / window + 0.5;

    // The page of a game opens as a window of its own, which grows from its cover to the full size.
    let opens = scene.glimpse.w > 0.5;
    var frame = window;
    var inside = uv;
    var edge_of_it = 1.0;
    if (scene.portal.z > 0.0) {
        let from_it = in.position.xy - scene.portal.xy;
        edge_of_it = box_distance(from_it, scene.portal.zw, scene.glimpse.x);
        if (opens) {
            let reach = 46.0 * unit;
            if (edge_of_it > reach) { discard; }
            if (edge_of_it > 0.5) {
                // It is on top of everything, so there is a shadow around it.
                let depth = 1.0 - edge_of_it / reach;
                return vec4<f32>(0.0, 0.0, 0.0, 0.42 * depth * depth * scene.glimpse.z);
            }
            frame = 2.0 * scene.portal.zw;
            inside = from_it / frame + 0.5;
        } else if (!glass && scene.row.y < 0.5 && scene.glimpse.z >= 1.0 && edge_of_it < -2.0) {
            // Nothing below it is visible.
            return vec4<f32>(INK, 1.0);
        }
    }

    // New art spreads from the selected card with a soft edge that distorts the old art.
    let spread = scene.wave.z;
    var lit = 1.0;
    var bend = vec2<f32>(0.0);
    var glint = 0.0;
    if (spread < 1.0) {
        let aside = (in.position.xy - scene.wave.xy) / window.y;
        // From the edge of the card, so that the card itself seems to open.
        let away = max(box_distance(in.position.xy - scene.wave.xy, scene.card.xy, scene.card.z) / window.y, 0.0);
        let edge = 0.24;
        let front = spread * (length(vec2<f32>(window.x / window.y, 1.0)) + edge);
        lit = mix(1.0 - smoothstep(front - edge, front, away), spread, calm);
        let crest = front - edge * 0.45 - away;
        // Ripples behind the edge calm down slowly.
        let calming = (1.0 - spread) * min(spread * 7.0, 1.0) * (1.0 - calm);
        let swell = sin(crest * 15.0) * exp(-6.0 * abs(crest)) * calming;
        bend = aside / max(length(aside), 0.001) * swell * -0.075;
        glint = swell * 0.75;
    }
    let rim = lit * (1.0 - lit) * 4.0 * (1.0 - calm);
    if (scene.ring.w > 0.0) {
        let from_ring = (in.position.xy - scene.ring.xy) / window.y;
        let gone = scene.ring.z - length(from_ring);
        let ripple = sin(gone * 22.0) * exp(-7.0 * abs(gone)) * scene.ring.w;
        bend += from_ring / max(length(from_ring), 0.001) * ripple * -0.05;
        glint += ripple * 0.75;
    }

    // A slow drift, so that the art is never completely still.
    let breath = (1.0 - still) * vec3<f32>(0.006 * sin(time * 0.11), 0.003 * sin(time * 0.083), 0.008 * sin(time * 0.071));
    let zoom = 1.045 + breath.z + 0.07 * scene.moves.z;
    let travel = scene.moves.xy * (1.0 - calm);

    var color = INK;
    if (lit > 0.0) {
        if (scene.has.y > 0.5) {
            let size = vec2<f32>(textureDimensions(new_art));
            let closer = 0.09 * (1.0 - spread) * (1.0 - calm);
            let at = place(inside + bend, frame, size, zoom + closer, breath.xy + travel * 0.03 * (1.0 - spread));
            color = picture(new_art, new_soft, at, glass);
        } else {
            color = ambient(inside, scene.new_tint.rgb);
        }
    }
    if (opens && scene.glimpse.y > 0.0) {
        let size = vec2<f32>(textureDimensions(cover));
        let shape = max(frame.x / size.x, frame.y / size.y);
        let part = frame / (size * shape);
        color = mix(color, textureSampleLevel(cover, smooth_sampler, 0.5 + (inside - 0.5) * part, 0.0).rgb, scene.glimpse.y);
    }
    if (lit < 1.0) {
        var old = INK;
        if (scene.has.x > 0.5) {
            let size = vec2<f32>(textureDimensions(old_art));
            let closer = 0.05 * spread * (1.0 - calm);
            let at = place(uv + bend, window, size, zoom + closer, breath.xy - travel * 0.04 * spread);
            old = picture(old_art, old_soft, at, glass);
        } else {
            old = ambient(uv, scene.old_tint.rgb);
        }
        color = mix(old, color, lit);
    }
    color *= 1.0 + 0.1 * rim + glint;

    // Darker behind the text on the left and at the bottom, so that it stays readable on bright art.
    var left = mix(0.722, 0.349, clamp(uv.x / 0.24, 0.0, 1.0));
    left *= 1.0 - clamp((uv.x - 0.24) / 0.22, 0.0, 1.0);
    let below = 0.659 * clamp(1.0 - (1.0 - uv.y) / 0.36, 0.0, 1.0);
    var seen = pow(color, vec3<f32>(1.0 / 2.2));
    var deep = mix(0.88, 0.69, clamp(uv.x / 0.22, 0.0, 1.0));
    deep = mix(deep, 0.40, clamp((uv.x - 0.22) / 0.14, 0.0, 1.0));
    deep *= 1.0 - clamp((uv.x - 0.36) / 0.18, 0.0, 1.0);
    let deep_below = 0.8 * clamp(1.0 - (1.0 - uv.y) / 0.46, 0.0, 1.0);
    seen = mix(seen, SHADE, max(left * scene.shape.z, deep * scene.row.x));
    seen = mix(seen, SHADE, max(below * scene.shape.z, deep_below * scene.row.x));
    seen = mix(seen, SHADE, 0.8 * clamp(1.0 - (1.0 - uv.x) / 0.6, 0.0, 1.0) * scene.list.w);
    // Blurring reduces the colour, so some of it is added back.
    seen = max(mix(vec3<f32>(dot(seen, vec3<f32>(0.213, 0.715, 0.072))), seen, 1.0 + 0.35 * scene.has.w), vec3<f32>(0.0));
    seen = mix(seen, SHADE, mix(scene.row.z, scene.row.w, clamp(uv.x / 0.6, 0.0, 1.0)));
    if (glass) { seen = mix(seen, GLASS, 0.65); }
    // Fine noise hides banding in the dark parts.
    let noise = fract(sin(dot(in.position.xy, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
    color = pow(max(seen + noise * 0.004, vec3<f32>(0.0)), vec3<f32>(2.2));
    color = mix(color, INK, scene.moves.w);
    if (scene.card.w > 0.0) {
        // The window gets dark from the edges to the centre.
        let far = length(from_middle + vec2<f32>(0.0, 36.0 * unit)) / window.y;
        let light = (1.0 - scene.card.w) * 2.0;
        color = mix(GROUND, color, 1.0 - smoothstep(light - 0.7, light, far));
    }
    if (opens) { return vec4<f32>(color, clamp(0.5 - edge_of_it, 0.0, 1.0) * scene.glimpse.z); }

    if (glass) {
        let corner = box_distance((in.uv - 0.5) * in.size, in.size * 0.5, in.border_radius_x.x);
        let beyond = max(scene.list.x - in.position.y, in.position.y - scene.list.y);
        let faded = 1.0 - clamp(beyond / max(scene.list.z, 1.0), 0.0, 1.0) * (1.0 - scene.row.y);
        return vec4<f32>(color, clamp(0.5 - corner, 0.0, 1.0) * faded * scene.shape.w);
    }

    // Draws the art once more over the cards that leave the row, so that they fade out towards the menu.
    if (scene.row.y > 0.5) { return vec4<f32>(color, 1.0 - smoothstep(0.62, 1.0, in.uv.x)); }

    // A round button opens into the window.
    let open = scene.shape.x;
    let half_size = mix(vec2<f32>(scene.door.z), window * 0.5, clamp(open, 0.0, 1.0)) + (scene.look.w * INSET + scene.rest.x * (INSET + RADIUS)) * unit;
    let least = min(half_size.x, half_size.y);
    let round = mix(least, RADIUS * unit * (1.0 - scene.look.w), smoothstep(0.1, 0.9, open));
    let from_door = from_middle - scene.door.xy * (1.0 - clamp(open, 0.0, 1.0));
    let outside = box_distance(from_door, half_size, min(round, least));
    color = mix(color, LIGHT, scene.shape.y);
    let shown = clamp(0.5 - outside, 0.0, 1.0) * step(0.0001, open);
    return vec4<f32>(mix(GROUND, color, shown), 1.0 - scene.rest.y);
}
