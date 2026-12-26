// Full-screen game art. A new picture spreads out from the selected card, like a light coming on.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0) var<uniform> state: vec4<f32>; // spread, time, dim, power
@group(1) @binding(1) var<uniform> has_art: vec4<f32>; // old, new
@group(1) @binding(2) var<uniform> old_tint: vec4<f32>;
@group(1) @binding(3) var<uniform> new_tint: vec4<f32>;
@group(1) @binding(4) var old_art: texture_2d<f32>;
@group(1) @binding(5) var old_sampler: sampler;
@group(1) @binding(6) var new_art: texture_2d<f32>;
@group(1) @binding(7) var new_sampler: sampler;

const INK: vec3<f32> = vec3<f32>(0.0052, 0.0110, 0.0144);

// Fills the screen without stretching, keeping the top of the picture in view.
fn cover_uv(uv: vec2<f32>, screen: vec2<f32>, art: vec2<f32>, drift: f32) -> vec2<f32> {
    let ratio = (screen.x / screen.y) / (art.x / art.y);
    var scale = vec2<f32>(1.0, 1.0);
    if (ratio > 1.0) { scale.y = 1.0 / ratio; } else { scale.x = ratio; }
    scale = scale * 0.95;
    let slack = vec2<f32>(1.0) - scale;
    return uv * scale + slack * vec2<f32>(0.5 + 0.5 * sin(drift), 0.25);
}

fn ambient(uv: vec2<f32>, time: f32, tint: vec3<f32>) -> vec3<f32> {
    let wave = sin(uv.x * 3.1 + time * 0.21) + sin(uv.y * 4.3 - time * 0.17 + uv.x * 2.0);
    let glow = smoothstep(-1.6, 2.0, wave) * (1.0 - uv.y * 0.6);
    return mix(INK, tint, glow * 0.55);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let drift = state.y * 0.05;
    let old_uv = cover_uv(in.uv, in.size, vec2<f32>(textureDimensions(old_art)), drift);
    let new_uv = cover_uv(in.uv, in.size, vec2<f32>(textureDimensions(new_art)), drift);
    let old_photo = textureSampleLevel(old_art, old_sampler, old_uv, 0.0).rgb;
    let new_photo = textureSampleLevel(new_art, new_sampler, new_uv, 0.0).rgb;
    let old_color = mix(ambient(in.uv, state.y, old_tint.rgb), old_photo, has_art.x);
    let new_color = mix(ambient(in.uv, state.y, new_tint.rgb), new_photo, has_art.y);

    let aspect = in.size.x / in.size.y;
    let from_card = distance(in.uv * vec2<f32>(aspect, 1.0), vec2<f32>(0.22, 0.78));
    let front = state.x * (aspect + 1.4);
    let lit = 1.0 - smoothstep(front - 0.7, front, from_card);
    var color = mix(old_color, new_color, lit);
    // A warm rim travels with the edge of the light.
    color += vec3<f32>(1.0, 0.62, 0.2) * lit * (1.0 - lit) * 0.22;

    let left = smoothstep(0.62, 0.0, in.uv.x) * 0.80;
    let bottom = smoothstep(0.42, 1.0, in.uv.y) * 0.94;
    let top = smoothstep(0.16, 0.0, in.uv.y) * 0.65;
    let shade = max(1.0 - (1.0 - left) * (1.0 - bottom) * (1.0 - top), state.z);
    color = mix(color, INK, shade) * state.w;
    // Fine noise hides banding in the dark gradients.
    let noise = fract(sin(dot(in.position.xy, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
    return vec4<f32>(color + noise * 0.0025, 1.0);
}
