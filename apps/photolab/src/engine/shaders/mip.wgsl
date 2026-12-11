// One level of the working image's mip chain: a 2x2 box average of the level above.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(dst);
    if (id.x >= size.x || id.y >= size.y) { return; }
    let last = vec2<i32>(textureDimensions(src)) - vec2<i32>(1);
    let s = vec2<i32>(id.xy) * 2;
    // An odd source edge repeats its last row or column rather than reading past it.
    let a = textureLoad(src, min(s, last), 0);
    let b = textureLoad(src, min(s + vec2<i32>(1, 0), last), 0);
    let c = textureLoad(src, min(s + vec2<i32>(0, 1), last), 0);
    let d = textureLoad(src, min(s + vec2<i32>(1, 1), last), 0);
    textureStore(dst, id.xy, (a + b + c + d) * 0.25);
}

// The dark channel pyramid starts from the full-resolution working image: each texel is the minimum,
// over a block of source pixels (as many as the source has per texel), of a pixel's three channels.
// Each coarser level is the minimum of the four below it, so a texel holds the minimum over its patch.
// The channels are white balanced first (`balance` is 1 / the as-shot neutral): raw camera channels
// differ by the sensor's sensitivity alone, which would decide the minimum.
@group(0) @binding(2) var<uniform> balance: vec4<f32>;

@compute @workgroup_size(8, 8)
fn dark_init(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(dst);
    if (id.x >= size.x || id.y >= size.y) { return; }
    let source = vec2<i32>(textureDimensions(src));
    let block = max(source / vec2<i32>(size), vec2<i32>(1));
    let origin = vec2<i32>(id.xy) * block;
    var darkest = 1.0e9;
    var total = 0.0;
    for (var y = 0; y < block.y; y++) {
        for (var x = 0; x < block.x; x++) {
            let c = textureLoad(src, min(origin + vec2<i32>(x, y), source - vec2<i32>(1)), 0);
            let b = c.rgb * balance.rgb;
            darkest = min(darkest, min(b.r, min(b.g, b.b)));
            total += (b.r + b.g + b.b) / 3.0;
        }
    }
    textureStore(dst, id.xy, vec4<f32>(darkest, total / f32(block.x * block.y), 0.0, 1.0));
}

@compute @workgroup_size(8, 8)
fn min_down(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(dst);
    if (id.x >= size.x || id.y >= size.y) { return; }
    let last = vec2<i32>(textureDimensions(src)) - vec2<i32>(1);
    let s = vec2<i32>(id.xy) * 2;
    let a = textureLoad(src, min(s, last), 0).r;
    let b = textureLoad(src, min(s + vec2<i32>(1, 0), last), 0).r;
    let c = textureLoad(src, min(s + vec2<i32>(0, 1), last), 0).r;
    let d = textureLoad(src, min(s + vec2<i32>(1, 1), last), 0).r;
    textureStore(dst, id.xy, vec4<f32>(min(min(a, b), min(c, d)), 0.0, 0.0, 1.0));
}
