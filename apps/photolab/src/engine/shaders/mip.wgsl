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
