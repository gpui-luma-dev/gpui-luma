// Dehaze's transmission estimate, refined so that it follows edges. It runs at the dark channel's
// first level (an eighth of the image), where each texel holds a block's darkest white-balanced
// channel (r) and mean white-balanced intensity (g).
//
// A sliding minimum over neighboring blocks gives the patch dark channel, and a sliding maximum of
// that (a morphological opening) takes back what the minimum spread across edges: each texel gets the
// highest patch minimum among the patches that cover it, never more than its own value. A guided filter (He, Sun
// and Tang, "Guided image filtering") then fits, around each texel, `dark = a * intensity + b`. The
// viewport evaluates that line with the full-resolution intensity, so the estimate changes where the
// image does and not at block boundaries.
const MIN_RADIUS: i32 = 4;
const GUIDE_RADIUS: i32 = 16;
// Regularization: intensity variance well below this is treated as flat.
const EPSILON: f32 = 0.001;

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba32float, write>;

fn load(p: vec2<i32>) -> vec4<f32> {
    return textureLoad(src, clamp(p, vec2<i32>(0), vec2<i32>(textureDimensions(src)) - vec2<i32>(1)), 0);
}

fn outside(id: vec2<u32>) -> bool {
    let size = textureDimensions(dst);
    return id.x >= size.x || id.y >= size.y;
}

fn min_along(id: vec2<u32>, axis: vec2<i32>) {
    if (outside(id)) { return; }
    let p = vec2<i32>(id);
    var out = load(p);
    for (var k = -MIN_RADIUS; k <= MIN_RADIUS; k++) {
        out.x = min(out.x, load(p + axis * k).x);
    }
    textureStore(dst, id, out);
}

fn max_along(id: vec2<u32>, axis: vec2<i32>) {
    if (outside(id)) { return; }
    let p = vec2<i32>(id);
    var out = load(p);
    for (var k = -MIN_RADIUS; k <= MIN_RADIUS; k++) {
        out.x = max(out.x, load(p + axis * k).x);
    }
    textureStore(dst, id, out);
}

fn box_along(id: vec2<u32>, axis: vec2<i32>) {
    if (outside(id)) { return; }
    let p = vec2<i32>(id);
    var sum = vec4<f32>(0.0);
    for (var k = -GUIDE_RADIUS; k <= GUIDE_RADIUS; k++) {
        sum += load(p + axis * k);
    }
    textureStore(dst, id, sum / f32(2 * GUIDE_RADIUS + 1));
}

@compute @workgroup_size(8, 8)
fn min_h(@builtin(global_invocation_id) id: vec3<u32>) { min_along(id.xy, vec2<i32>(1, 0)); }

@compute @workgroup_size(8, 8)
fn min_v(@builtin(global_invocation_id) id: vec3<u32>) { min_along(id.xy, vec2<i32>(0, 1)); }

@compute @workgroup_size(8, 8)
fn max_h(@builtin(global_invocation_id) id: vec3<u32>) { max_along(id.xy, vec2<i32>(1, 0)); }

@compute @workgroup_size(8, 8)
fn max_v(@builtin(global_invocation_id) id: vec3<u32>) { max_along(id.xy, vec2<i32>(0, 1)); }

// (intensity, dark, intensity^2, intensity * dark), ready to be averaged.
@compute @workgroup_size(8, 8)
fn moments(@builtin(global_invocation_id) id: vec3<u32>) {
    if (outside(id.xy)) { return; }
    let v = load(vec2<i32>(id.xy));
    textureStore(dst, id.xy, vec4<f32>(v.y, v.x, v.y * v.y, v.y * v.x));
}

@compute @workgroup_size(8, 8)
fn box_h(@builtin(global_invocation_id) id: vec3<u32>) { box_along(id.xy, vec2<i32>(1, 0)); }

@compute @workgroup_size(8, 8)
fn box_v(@builtin(global_invocation_id) id: vec3<u32>) { box_along(id.xy, vec2<i32>(0, 1)); }

// The least-squares line of each window, from the averaged moments.
@compute @workgroup_size(8, 8)
fn coefficients(@builtin(global_invocation_id) id: vec3<u32>) {
    if (outside(id.xy)) { return; }
    let m = load(vec2<i32>(id.xy));
    let a = (m.w - m.x * m.y) / (max(m.z - m.x * m.x, 0.0) + EPSILON);
    textureStore(dst, id.xy, vec4<f32>(a, m.y - a * m.x, 0.0, 0.0));
}
