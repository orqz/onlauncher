// A cover that is smeared sideways as far as it moves while one picture is taken, with its shadow.
//
// The node is larger than the cover, so that there is room for both.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Look {
    cover: vec4<f32>,  // size of the cover compared to the node, its corners in cover widths, the smear in cover widths
    light: vec4<f32>,  // how much is seen, shadow, whether there is a picture, brightness
    card: vec4<f32>,   // colour without a picture
}

@group(1) @binding(0) var<uniform> look: Look;
@group(1) @binding(1) var art: texture_2d<f32>;
@group(1) @binding(2) var smooth_sampler: sampler;

const STEPS: i32 = 24;

// In cover widths, from the middle of the cover.
fn outside(p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - half_size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let shape = in.size.y * look.cover.y / (in.size.x * look.cover.x);
    let half_size = vec2<f32>(0.5, 0.5 * shape);
    let p = (in.uv - 0.5) / look.cover.xy * vec2<f32>(1.0, shape);
    let radius = look.cover.z;
    let smear = look.cover.w;
    let pixel = fwidth(p.y);

    let size = vec2<f32>(textureDimensions(art));
    // The largest part from the middle that has the shape of a cover.
    let part = vec2<f32>(min(size.x, size.y / shape), min(size.y, size.x * shape)) / size;

    // A little noise in place of steps that could be told apart.
    let noise = fract(52.9829189 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    var color = vec3<f32>(0.0);
    var seen = 0.0;
    let steps = select(STEPS, 1, smear * look.cover.x * in.size.x < 0.75);
    for (var i = 0; i < steps; i++) {
        let along = select((f32(i) + 0.5 + noise) / f32(steps) - 0.5, 0.0, steps == 1);
        let at = vec2<f32>(p.x + along * smear, p.y);
        let inside = clamp(0.5 - outside(at, half_size, radius) / pixel, 0.0, 1.0);
        let uv = (at / vec2<f32>(1.0, shape)) * part + 0.5;
        color += textureSampleLevel(art, smooth_sampler, uv, 0.0).rgb * inside;
        seen += inside;
    }
    color = mix(look.card.rgb, color / max(seen, 0.0001), look.light.z) * look.light.w;
    let cover = seen / f32(steps);
    let below = outside(p - vec2<f32>(0.0, 0.03), half_size, radius);
    let shadow = look.light.y * 0.55 * pow(1.0 - clamp((below + 0.02) / 0.14, 0.0, 1.0), 2.0);
    let alpha = cover + shadow * (1.0 - cover);
    return vec4<f32>(color * cover / max(alpha, 0.0001), alpha * look.light.x);
}
