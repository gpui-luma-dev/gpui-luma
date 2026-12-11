// Profiled wavelet noise reduction on the raw mosaic, before demosaic. Sensor data in, sensor data
// out, so another denoiser can take its place.
//
// 1. `forward`: each sample goes through a variance-stabilizing transform from the file's noise
//    model, after which its noise has unit variance whatever the brightness. Each 2 x 2 quad (R, G1,
//    G2, B) is then rotated into brightness, two color differences and the green difference, which
//    keeps the noise unit in all four.
// 2. `decompose`: an undecimated (a trous) B3-spline wavelet. Each level's detail is shrunk where it
//    is no larger than noise would make it, and added up.
// 3. `reconstruct`: the sum plus the last smooth level, rotated and transformed back to sensor
//    values.
struct Params {
    black: vec4<f32>,      // per CFA site (row 0: 0, 1; row 1: 2, 3)
    range: vec4<f32>,      // white - black per site
    order: vec4<u32>,      // the CFA site of R, G1, G2, B
    sensor: vec2<u32>,
    step: u32,             // wavelet hole size for this level
    _pad: u32,
    threshold: vec4<f32>,  // per channel (brightness, color, color, green difference), this level
    noise: vec2<f32>,      // variance = noise.x * signal + noise.y
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var mosaic: texture_2d<u32>;
@group(0) @binding(2) var smooth_in: texture_2d<f32>;
@group(0) @binding(3) var sum_in: texture_2d<f32>;
@group(0) @binding(4) var smooth_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var sum_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var mosaic_out: texture_storage_2d<r32uint, write>;

// The generalized Anscombe transform and its algebraic inverse.
fn stabilize(x: f32) -> f32 {
    return 2.0 * sqrt(max(p.noise.x * x + p.noise.y + 0.375 * p.noise.x * p.noise.x, 0.0)) / p.noise.x;
}

fn unstabilize(f: f32) -> f32 {
    let half = 0.5 * f * p.noise.x;
    return (half * half - 0.375 * p.noise.x * p.noise.x - p.noise.y) / p.noise.x;
}

fn site_position(quad: vec2<u32>, site: u32) -> vec2<u32> {
    // The last quad of an odd-sized sensor repeats its edge.
    return min(quad * 2u + vec2<u32>(site % 2u, site / 2u), p.sensor - vec2<u32>(1u));
}

fn quad_count() -> vec2<u32> {
    return (p.sensor + vec2<u32>(1u)) / 2u;
}

@compute @workgroup_size(8, 8)
fn forward(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = quad_count();
    if (id.x >= size.x || id.y >= size.y) { return; }
    var v = vec4<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let site = p.order[i];
        let raw = f32(textureLoad(mosaic, site_position(id.xy, site), 0).r);
        v[i] = stabilize((raw - p.black[site]) / p.range[site]);
    }
    // v = (R, G1, G2, B), rotated by an orthonormal matrix.
    let rotated = vec4<f32>(
        0.5 * (v.x + v.y + v.z + v.w),
        0.70710678 * (v.x - v.w),
        0.5 * (v.x - v.y - v.z + v.w),
        0.70710678 * (v.y - v.z),
    );
    textureStore(smooth_out, id.xy, rotated);
    textureStore(sum_out, id.xy, vec4<f32>(0.0));
}

// Shrink a detail coefficient toward zero unless it stands above the threshold (non-negative
// garrote: large values, which are picture, are left nearly whole).
fn shrink(detail: vec4<f32>, threshold: vec4<f32>) -> vec4<f32> {
    let keep = max(vec4<f32>(1.0) - threshold * threshold / max(detail * detail, vec4<f32>(1e-12)), vec4<f32>(0.0));
    return detail * keep;
}

@compute @workgroup_size(8, 8)
fn decompose(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = quad_count();
    if (id.x >= size.x || id.y >= size.y) { return; }
    var weights = array<f32, 5>(0.0625, 0.25, 0.375, 0.25, 0.0625);
    let center = vec2<i32>(id.xy);
    let last = vec2<i32>(size) - vec2<i32>(1);
    var smoothed = vec4<f32>(0.0);
    for (var j = 0; j < 5; j++) {
        for (var i = 0; i < 5; i++) {
            let at = clamp(center + vec2<i32>(i - 2, j - 2) * i32(p.step), vec2<i32>(0), last);
            smoothed += textureLoad(smooth_in, at, 0) * (weights[i] * weights[j]);
        }
    }
    let detail = textureLoad(smooth_in, center, 0) - smoothed;
    textureStore(smooth_out, id.xy, smoothed);
    textureStore(sum_out, id.xy, textureLoad(sum_in, center, 0) + shrink(detail, p.threshold));
}

@compute @workgroup_size(8, 8)
fn reconstruct(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = quad_count();
    if (id.x >= size.x || id.y >= size.y) { return; }
    let t = textureLoad(smooth_in, vec2<i32>(id.xy), 0) + textureLoad(sum_in, vec2<i32>(id.xy), 0);
    // The inverse of an orthonormal matrix is its transpose.
    let v = vec4<f32>(
        0.5 * t.x + 0.70710678 * t.y + 0.5 * t.z,
        0.5 * t.x - 0.5 * t.z + 0.70710678 * t.w,
        0.5 * t.x - 0.5 * t.z - 0.70710678 * t.w,
        0.5 * t.x - 0.70710678 * t.y + 0.5 * t.z,
    );
    for (var i = 0u; i < 4u; i++) {
        let site = p.order[i];
        let value = unstabilize(v[i]) * p.range[site] + p.black[site];
        let position = site_position(id.xy, site);
        textureStore(mosaic_out, position, vec4<u32>(u32(clamp(round(value), 0.0, 65535.0)), 0u, 0u, 0u));
    }
}
