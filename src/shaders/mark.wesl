// The onlauncher mark: a switch that slides to on.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0) var<uniform> state: vec4<f32>; // on, opacity

fn pill(p: vec2<f32>, half_width: f32, radius: f32) -> f32 {
    return length(vec2<f32>(max(abs(p.x) - half_width, 0.0), p.y)) - radius;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // One unit is the height of the node.
    let p = (in.uv - 0.5) * in.size / in.size.y;
    let px = 1.2 / in.size.y;
    let on = state.x;
    let body = pill(p, 0.24, 0.30);
    let knob = length(p - vec2<f32>(mix(-0.24, 0.24, on), 0.0)) - 0.205;

    let lamp = vec3<f32>(1.0, 0.64, 0.12);
    let track = mix(vec3<f32>(0.10, 0.14, 0.16), lamp, on);
    let handle = mix(vec3<f32>(0.42, 0.48, 0.50), vec3<f32>(0.012, 0.025, 0.032), on);
    let in_body = 1.0 - smoothstep(-px, px, body);
    let in_knob = 1.0 - smoothstep(-px, px, knob);
    return vec4<f32>(mix(track, handle, in_knob), in_body * state.y);
}
