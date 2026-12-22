// The ring: up to 32 bars around a circle on a transparent background.
// The CPU sends a 160-byte uniform: 128 bytes of smoothed band levels, then
// 32 bytes of settings (bar count, opacity, colour). Output colour is
// premultiplied by alpha, as the transparent surface expects.

const BANDS: u32 = 32u;
const TAU: f32 = 6.2831853;
// Radii are in clip-space units: 1.0 is the edge of the square window.
const INNER_RADIUS: f32 = 0.36;
// How far the circle grows with the mean level.
const BREATH: f32 = 0.08;
const MAX_BAR_LENGTH: f32 = 0.46;
// Half width of a bar as a fraction of its sector: 0.5 touches the neighbours.
const BAR_HALF_WIDTH: f32 = 0.30;

// WGSL uniform arrays need a 16-byte stride, so the 32 floats are 8 vec4s.
// The bytes are the same as a plain [f32; 32]: band n is component n % 4 of vec4 n / 4.
struct Levels {
    bands: array<vec4<f32>, 8>,
    // x: number of bars to draw, y: opacity. z and w are unused.
    params: vec4<f32>,
    // Linear RGB base colour of the bars. w is unused.
    colour: vec4<f32>,
};

@group(0) @binding(0) var<uniform> levels: Levels;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    // One triangle that covers the clip square: (-1,-1), (3,-1), (-1,3).
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let corner = corners[index];
    var out: VertexOut;
    out.position = vec4<f32>(corner, 0.0, 1.0);
    out.at = corner;
    return out;
}

// Mean of the 32 band levels: the circle grows and shrinks with the overall level.
fn mean_level() -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < 8u; i += 1u) {
        let v = levels.bands[i];
        sum += v.x + v.y + v.z + v.w;
    }
    return clamp(sum / f32(BANDS), 0.0, 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let bars = clamp(u32(levels.params.x), 1u, BANDS);
    let radius = length(in.at);
    // Turns around the circle: 0 at the left, 0.5 at the right.
    let turns = atan2(in.at.y, in.at.x) / TAU + 0.5;
    let sector = turns * f32(bars);
    let bar = u32(floor(sector)) % bars;
    // Each display bar takes the analyzer band at its centre, so fewer bars
    // sample the spectrum at even places.
    let index = min(BANDS - 1u, u32((f32(bar) + 0.5) * f32(BANDS) / f32(bars)));
    // 0 at the centre of a bar, 0.5 at the border between two bars.
    let edge = abs(fract(sector) - 0.5);

    let band = levels.bands[index / 4u][index % 4u];
    let level = clamp(band, 0.0, 1.0);
    let inner = INNER_RADIUS + mean_level() * BREATH;
    let outer = inner + level * MAX_BAR_LENGTH;

    // Soft edges one pixel wide, so the bars are smooth at any DPI.
    let soft_r = max(fwidth(radius), 0.001);
    let inside_r = smoothstep(inner - soft_r, inner + soft_r, radius)
        * (1.0 - smoothstep(outer - soft_r, outer + soft_r, radius));
    let soft_a = max(fwidth(edge), 0.001);
    let inside_a = 1.0 - smoothstep(BAR_HALF_WIDTH - soft_a, BAR_HALF_WIDTH + soft_a, edge);

    let alpha = inside_r * inside_a * levels.params.y;
    let t = clamp((radius - inner) / MAX_BAR_LENGTH, 0.0, 1.0);
    // From the configured colour at the centre to a lighter tip.
    let base = levels.colour.rgb;
    let tip = mix(base, vec3<f32>(1.0, 1.0, 1.0), 0.35);
    let colour = mix(base, tip, t);
    return vec4<f32>(colour * alpha, alpha);
}
