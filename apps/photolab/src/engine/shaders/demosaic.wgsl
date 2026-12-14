// Bayer demosaic with black/white normalization, into camera RGB.
// Two methods: bilinear (0), and Malvar-He-Cutler gradient-corrected linear interpolation (1), the
// 5x5 filters of Malvar, He and Cutler, "High-quality linear interpolation for demosaicing of
// Bayer-patterned color images", ICASSP 2004.
struct Params {
    origin: vec2<u32>,   // crop origin in sensor pixels
    size: vec2<u32>,     // output size
    sensor: vec2<u32>,   // sensor size
    method: u32,
    _pad: u32,
    cfa: vec4<u32>,      // color (0 r, 1 g, 2 b) of sites (row 0, col 0), (0, 1), (1, 0), (1, 1)
    black: vec4<f32>,    // black level per site
    range: vec4<f32>,    // white - black per site
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var mosaic: texture_2d<u32>;
@group(0) @binding(2) var out_image: texture_storage_2d<rgba16float, write>;

fn site_index(s: vec2<i32>) -> u32 {
    return ((u32(s.y) & 1u) << 1u) | (u32(s.x) & 1u);
}

// Mirror at the sensor edge; the reflection keeps the pattern's parity.
fn mirror(i: i32, n: i32) -> i32 {
    if (i < 0) { return -i; }
    if (i >= n) { return 2 * n - 2 - i; }
    return i;
}

fn demosaic_pixel(s: vec2<i32>) -> vec3<f32> {
    let n = vec2<i32>(p.sensor);
    let own = p.cfa[site_index(s)];
    var sum = vec3<f32>(0.0);
    var count = vec3<f32>(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let q = vec2<i32>(mirror(s.x + dx, n.x), mirror(s.y + dy, n.y));
            let site = site_index(q);
            let color = p.cfa[site];
            // The pixel's own color comes from its own site only.
            if (color == own && (dx != 0 || dy != 0)) { continue; }
            let raw = f32(textureLoad(mosaic, vec2<u32>(q), 0).r);
            let value = (raw - p.black[site]) / p.range[site];
            if (color == 0u) { sum.x += value; count.x += 1.0; }
            else if (color == 1u) { sum.y += value; count.y += 1.0; }
            else { sum.z += value; count.z += 1.0; }
        }
    }
    return sum / max(count, vec3<f32>(1.0));
}

// A normalized sample at an offset from `s`, mirrored at the sensor edge.
fn at(s: vec2<i32>, d: vec2<i32>) -> f32 {
    let n = vec2<i32>(p.sensor);
    let q = vec2<i32>(mirror(s.x + d.x, n.x), mirror(s.y + d.y, n.y));
    let site = site_index(q);
    let raw = f32(textureLoad(mosaic, vec2<u32>(q), 0).r);
    return (raw - p.black[site]) / p.range[site];
}

fn mhc_pixel(s: vec2<i32>) -> vec3<f32> {
    let own = p.cfa[site_index(s)];
    let c = at(s, vec2<i32>(0, 0));
    let l = at(s, vec2<i32>(-1, 0));
    let r = at(s, vec2<i32>(1, 0));
    let u = at(s, vec2<i32>(0, -1));
    let d = at(s, vec2<i32>(0, 1));
    let l2 = at(s, vec2<i32>(-2, 0));
    let r2 = at(s, vec2<i32>(2, 0));
    let u2 = at(s, vec2<i32>(0, -2));
    let d2 = at(s, vec2<i32>(0, 2));
    let diagonals = at(s, vec2<i32>(-1, -1)) + at(s, vec2<i32>(1, -1)) + at(s, vec2<i32>(-1, 1)) + at(s, vec2<i32>(1, 1));
    let axis1 = l + r + u + d;
    let axis2 = l2 + r2 + u2 + d2;
    // Green at a red or blue site.
    let green = (4.0 * c + 2.0 * axis1 - axis2) / 8.0;
    // The other chroma at a red or blue site (blue at red, red at blue).
    let opposite = (6.0 * c + 2.0 * diagonals - 1.5 * axis2) / 8.0;
    // Chroma at a green site: the chroma whose samples lie along the row, and along the column.
    let along_row = (5.0 * c + 4.0 * (l + r) - (l2 + r2) - diagonals + 0.5 * (u2 + d2)) / 8.0;
    let along_column = (5.0 * c + 4.0 * (u + d) - (u2 + d2) - diagonals + 0.5 * (l2 + r2)) / 8.0;
    if (own == 1u) {
        // Green: the right-hand neighbor's color says which chroma lies along the row.
        if (p.cfa[site_index(s + vec2<i32>(1, 0))] == 0u) {
            return vec3<f32>(along_row, c, along_column);
        }
        return vec3<f32>(along_column, c, along_row);
    }
    if (own == 0u) { return vec3<f32>(c, green, opposite); }
    return vec3<f32>(opposite, green, c);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.size.x || id.y >= p.size.y) { return; }
    let s = vec2<i32>(p.origin + id.xy);
    var camera: vec3<f32>;
    if (p.method == 1u) { camera = mhc_pixel(s); } else { camera = demosaic_pixel(s); }
    // Camera RGB: the color transform happens at display, after lens correction.
    textureStore(out_image, id.xy, vec4<f32>(camera, 1.0));
}
