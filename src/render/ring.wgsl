// The ring: 32 bars around a circle on a transparent background.
// The CPU sends the 32 smoothed band levels as 128 bytes in one uniform buffer.
// Output colour is premultiplied by alpha, as the transparent surface expects.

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
    let radius = length(in.at);
    // Turns around the circle: 0 at the left, 0.5 at the right.
    let turns = atan2(in.at.y, in.at.x) / TAU + 0.5;
    let sector = turns * f32(BANDS);
    let index = u32(floor(sector)) % BANDS;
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

    let alpha = inside_r * inside_a;
    let t = clamp((radius - inner) / MAX_BAR_LENGTH, 0.0, 1.0);
    let colour = mix(vec3<f32>(0.20, 0.85, 0.95), vec3<f32>(0.70, 0.40, 1.0), t);
    return vec4<f32>(colour * alpha, alpha);
}
