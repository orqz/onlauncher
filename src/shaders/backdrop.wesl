// Full-screen game art. A new picture spreads out from the selected card, like a light coming on.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0) var<uniform> state: vec4<f32>; // spread, time, dim, power
@group(1) @binding(1) var<uniform> has_art: vec4<f32>; // old, new, closeness
@group(1) @binding(2) var<uniform> old_tint: vec4<f32>;
@group(1) @binding(3) var<uniform> new_tint: vec4<f32>;
@group(1) @binding(4) var old_art: texture_2d<f32>;
@group(1) @binding(5) var old_sampler: sampler;
@group(1) @binding(6) var new_art: texture_2d<f32>;
@group(1) @binding(7) var new_sampler: sampler;

const INK: vec3<f32> = vec3<f32>(0.0052, 0.0110, 0.0144);


// Wide art is drawn over the upper part of the screen only, which keeps it sharp and shows more of it.
const MIN_HEIGHT: f32 = 0.84;

struct Frame {
    uv: vec2<f32>,
    // Part of the screen height that the picture covers.
    height: f32,
}

fn frame(uv: vec2<f32>, aspect: f32, art: vec2<f32>, drift: f32) -> Frame {
    // Moves closer together with the game page.
    let zoom = 1.03 + 0.1 * has_art.z;
    let ratio = aspect / (art.x / art.y);
    let height = max(ratio, MIN_HEIGHT) * zoom;
    let width = height / ratio;
    let spare = vec2<f32>(1.0 - 1.0 / width, max(1.0 - 1.0 / height, 0.0));
    let start = spare * vec2<f32>(0.5 + 0.5 * sin(drift) * min(0.02 / max(spare.x, 0.001), 1.0), 0.25);
    return Frame(uv / vec2<f32>(width, height) + start, height);
}

// Catmull-Rom filtering in nine reads. Enlarged art stays crisp where plain filtering turns soft.
fn sharp(art: texture_2d<f32>, art_sampler: sampler, uv: vec2<f32>) -> vec3<f32> {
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
    var sum = textureSampleLevel(art, art_sampler, vec2<f32>(a.x, a.y), 0.0).rgb * w0.x * w0.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(b.x, a.y), 0.0).rgb * w12.x * w0.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(c.x, a.y), 0.0).rgb * w3.x * w0.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(a.x, b.y), 0.0).rgb * w0.x * w12.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(b.x, b.y), 0.0).rgb * w12.x * w12.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(c.x, b.y), 0.0).rgb * w3.x * w12.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(a.x, c.y), 0.0).rgb * w0.x * w3.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(b.x, c.y), 0.0).rgb * w12.x * w3.y;
    sum += textureSampleLevel(art, art_sampler, vec2<f32>(c.x, c.y), 0.0).rgb * w3.x * w3.y;
    return max(sum, vec3<f32>(0.0));
}

fn ambient(uv: vec2<f32>, time: f32, tint: vec3<f32>) -> vec3<f32> {
    let wave = sin(uv.x * 3.1 + time * 0.21) + sin(uv.y * 4.3 - time * 0.17 + uv.x * 2.0);
    let light = smoothstep(-1.6, 2.0, wave) * (1.0 - uv.y * 0.6);
    return mix(INK, tint, light * 0.55);
}

fn picture(art: texture_2d<f32>, art_sampler: sampler, uv: vec2<f32>, aspect: f32, drift: f32) -> vec3<f32> {
    let place = frame(uv, aspect, vec2<f32>(textureDimensions(art)), drift);
    let end = min(place.height, 1.0);
    if (uv.y >= end) { return INK; }
    return mix(sharp(art, art_sampler, place.uv), INK, smoothstep(end - 0.40, end - 0.02, uv.y));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let aspect = in.size.x / in.size.y;
    let drift = state.y * 0.05;

    // The middle of the selected cover.
    let from_card = distance(in.uv * vec2<f32>(aspect, 1.0), vec2<f32>(0.22, 0.71));
    let spread = 1.0 - (1.0 - state.x) * (1.0 - state.x);
    let front = spread * (aspect + 1.0);
    let lit = 1.0 - smoothstep(front - 0.7, front, from_card);

    var color = INK;
    if (lit > 0.0) {
        if (has_art.y > 0.5) { color = picture(new_art, new_sampler, in.uv, aspect, drift); }
        else { color = ambient(in.uv, state.y, new_tint.rgb); }
    }
    if (lit < 1.0) {
        var old = INK;
        if (has_art.x > 0.5) { old = picture(old_art, old_sampler, in.uv, aspect, drift); }
        else { old = ambient(in.uv, state.y, old_tint.rgb); }
        color = mix(old, color, lit);
    }
    // A warm rim travels with the edge of the light.
    color += vec3<f32>(1.0, 0.62, 0.2) * lit * (1.0 - lit) * 0.12;

    // Behind words, bright art is held down and dark art is left as it is.
    let side = (1.0 - smoothstep(0.75, 1.55, in.uv.x * aspect)) * smoothstep(0.10, 0.32, in.uv.y);
    let top = 1.0 - smoothstep(0.08, 0.24, in.uv.y);
    let words = max(side, top);
    let light = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = color / (1.0 + words * light / 0.075);
    color = mix(color, INK, max(words * 0.30, state.z)) * state.w;

    // Fine noise hides banding in the dark parts.
    let noise = fract(sin(dot(in.position.xy, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
    return vec4<f32>(color + noise * 0.0025, 1.0);
}
