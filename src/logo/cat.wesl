// The cat with its controller. The distances come from assets/logo/make.py, and the positions from story.rs.
//
// The gap around its paws is transparent, so it works on any background.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

// In the units of the drawing, whose centre is at 200, 222.
struct Look {
    body: vec4<f32>,   // turn, squash, how much is seen, how large the circle around it is
    head: vec4<f32>,   // how far it is down behind the controller, turn, how open the eyes are, where they look
    paws: vec4<f32>,   // how far each is there, how far the right one is up or on the button,
                       // how far the controller is away and only the head is left
}

@group(1) @binding(0) var<uniform> look: Look;
@group(1) @binding(1) var shapes: texture_2d<f32>;
@group(1) @binding(2) var smooth_sampler: sampler;

const CANVAS: f32 = 560.0;
const FROM: f32 = -10.0;
const SPAN: f32 = 420.0;
const REACH: f32 = 8.0;

const MIDDLE: vec2<f32> = vec2<f32>(200.0, 222.0);
const FEET: vec2<f32> = vec2<f32>(200.0, 398.0);
const FUR: vec3<f32> = vec3<f32>(1.0, 0.922, 0.823);
const ORANGE: vec3<f32> = vec3<f32>(1.0, 0.144, 0.047);
const DARK: vec3<f32> = vec3<f32>(0.042, 0.007, 0.014);
const CIRCLE: vec3<f32> = vec3<f32>(0.00368, 0.00368, 0.00478);
// Centre and radius of the circle.
const AROUND: vec3<f32> = vec3<f32>(200.0, 262.0, 186.0);
// The head alone, large enough to be recognised at small sizes.
const FACE: vec2<f32> = vec2<f32>(200.0, 160.0);
const ALONE: vec2<f32> = vec2<f32>(200.0, 233.0);
const GROWN: f32 = 1.47;
// Below this the head is hidden by the controller.
const HIDDEN: f32 = 310.0;

fn turned(p: vec2<f32>, by: f32) -> vec2<f32> {
    let s = sin(by);
    let c = cos(by);
    return vec2<f32>(p.x * c + p.y * s, p.y * c - p.x * s);
}

// Four distances to an edge, positive inside.
fn shape(p: vec2<f32>, tile: f32) -> vec4<f32> {
    let uv = clamp((p - FROM) / SPAN, vec2<f32>(0.002), vec2<f32>(0.998));
    return (textureSampleLevel(shapes, smooth_sampler, vec2<f32>((uv.x + tile) * 0.5, uv.y), 0.0) * 2.0 - 1.0) * REACH;
}

fn oval(p: vec2<f32>, size: vec2<f32>) -> f32 {
    let a = length(p / size);
    let b = length(p / (size * size));
    return a * (1.0 - a) / max(b, 0.0001);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let p = (in.uv - 0.5) * CANVAS + MIDDLE;
    let pixel = max(fwidth(p.y), 0.0001);
    // It is squashed towards its feet and turns around its centre.
    let squash = look.body.y;
    var q = turned(p - MIDDLE, look.body.x) + MIDDLE;
    q = (q - FEET) / vec2<f32>(1.0 + squash * 0.6, 1.0 - squash) + FEET;
    let alone = look.paws.w;
    let grown = mix(1.0, GROWN, alone);
    let spot = (q - mix(FACE, ALONE, alone)) / grown + FACE;
    let h = turned(spot - vec2<f32>(200.0, 236.0 + look.head.x), look.head.y) + vec2<f32>(200.0, 236.0);

    // Lines get thicker in the small version.
    let head = shape(h, 0.0) + vec4<f32>(0.0, 0.0, 1.9, 1.5) * alone;
    let around = AROUND.z - length(p - AROUND.xy);
    var pad = shape(q - vec2<f32>(0.0, 270.0 * max(alone, 0.0)), 1.0);
    // The controller falls out of the circle.
    if (alone > 0.0) { pad.x = min(pad.x, around); pad.y = min(pad.y, around); }
    // The chin must not show below the controller.
    let furry = min(head.x, mix(236.0, 290.0, clamp(alone, 0.0, 1.0)) - h.y);
    let open = look.head.z;
    let eye = vec2<f32>(abs(h.x - look.head.w - 200.0) - 54.0, h.y - 143.0);
    let white = vec2<f32>(h.x - look.head.w - select(146.0, 254.0, h.x > 200.0) - 5.0, h.y - 136.0);
    let ball = min(oval(eye, vec2<f32>(15.0, max(19.0 * open, 1.0))), open * 40.0 - 12.0);
    let glint = min(oval(white, vec2<f32>(5.5)), open * 40.0 - 30.0);
    let lids = min(head.z, 12.0 - open * 40.0);

    var paw = array<f32, 2>(-100.0, -100.0);
    for (var i = 0; i < 2; i++) {
        let there = look.paws[i];
        if (there > 0.02) {
            // The paws come over the edge from behind.
            var at = vec2<f32>(select(84.0, 316.0, i == 1), 206.0) + vec2<f32>(0.0, -44.0 * (1.0 - there));
            if (i == 1) { at += select(vec2<f32>(32.0, -46.0), vec2<f32>(6.0, -66.0), look.paws.z > 0.0) * look.paws.z; }
            paw[i] = oval(q - at, vec2<f32>(35.0, 28.0) * min(there * 1.4, there * 0.4 + 0.6));
        }
    }
    let nearest = max(paw[0], paw[1]);

    let sure = vec4<f32>(0.5);
    let fur = clamp(sure.x + min(furry * grown, HIDDEN - q.y + 1000.0 * max(alone, 0.0)) / pixel, 0.0, 1.0);
    let face = clamp(sure + vec4<f32>(head.y, max(lids, ball), glint, head.w) * grown / pixel, vec4<f32>(0.0), vec4<f32>(1.0));
    let plate = clamp(sure.xy + pad.xy / pixel, vec2<f32>(0.0), vec2<f32>(1.0));
    let paws = clamp(sure.xy + vec2<f32>(nearest - 5.0, nearest + 5.0) / pixel, vec2<f32>(0.0), vec2<f32>(1.0));

    var color = mix(FUR, ORANGE, face.x);
    color = mix(color, DARK, max(face.y, face.w));
    color = mix(color, FUR, face.z) * fur;
    var seen = fur;
    color = mix(color, mix(ORANGE, FUR, plate.y), plate.x);
    seen = mix(seen, 1.0, plate.x);
    color *= 1.0 - paws.y;
    seen *= 1.0 - paws.y;
    color = mix(color, FUR, paws.x);
    seen = mix(seen, 1.0, paws.x);

    let circle = clamp(0.5 + (around - AROUND.z * (1.0 - look.body.w)) / pixel, 0.0, 1.0) * step(0.001, look.body.w);
    color += CIRCLE * circle * (1.0 - seen);
    seen += circle * (1.0 - seen);
    return vec4<f32>(color / max(seen, 0.0001), seen * look.body.z);
}
