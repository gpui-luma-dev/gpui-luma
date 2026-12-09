// Bilinear Bayer demosaic with black/white normalization and the camera-to-working transform.
// Spike: bilinear only; the pipeline's later demosaic methods replace `demosaic_pixel`.
struct Params {
    origin: vec2<u32>,   // crop origin in sensor pixels
    size: vec2<u32>,     // output size
    sensor: vec2<u32>,   // sensor size
    _pad: vec2<u32>,
    cfa: vec4<u32>,      // color (0 r, 1 g, 2 b) of sites (row 0, col 0), (0, 1), (1, 0), (1, 1)
    black: vec4<f32>,    // black level per site
    range: vec4<f32>,    // white - black per site
    to_working: mat3x3<f32>,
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

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.size.x || id.y >= p.size.y) { return; }
    let camera = demosaic_pixel(vec2<i32>(p.origin + id.xy));
    textureStore(out_image, id.xy, vec4<f32>(p.to_working * camera, 1.0));
}
