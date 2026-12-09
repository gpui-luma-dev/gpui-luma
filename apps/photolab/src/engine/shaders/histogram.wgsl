// 256-bin histograms of the displayed image: red, green, blue, then luma, 256 bins each. Bins hold
// the sRGB-encoded displayed value, so the axis matches what the eye sees, not linear light.
@group(0) @binding(1) var working: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> bins: array<atomic<u32>, 1024>;

fn srgb_encode(x: f32) -> f32 {
    let c = clamp(x, 0.0, 1.0);
    if (c <= 0.0031308) { return 12.92 * c; }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn bin_of(x: f32) -> u32 {
    return u32(round(srgb_encode(x) * 255.0));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(working);
    if (id.x >= size.x || id.y >= size.y) { return; }
    let color = grade(textureLoad(working, id.xy, 0).rgb);
    atomicAdd(&bins[bin_of(color.x)], 1u);
    atomicAdd(&bins[256u + bin_of(color.y)], 1u);
    atomicAdd(&bins[512u + bin_of(color.z)], 1u);
    atomicAdd(&bins[768u + bin_of(dot(color, view.display_luma.xyz))], 1u);
}
