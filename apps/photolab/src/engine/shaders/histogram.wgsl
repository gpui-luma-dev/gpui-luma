// 256-bin histograms of the displayed image: red, green, blue, then luma, 256 bins each. Bins hold
// the sRGB-encoded displayed value, so the axis matches what the eye sees, not linear light. The
// image is counted as the viewport would draw it at the zoom where one counted pixel covers a
// block of image pixels, so every adjustment, local ones included, is in the counts.
@group(0) @binding(3) var<storage, read_write> bins: array<atomic<u32>, 1024>;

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
    // `viewport` is the size of the grid to count and 1 / `zoom` the image pixels each cell covers.
    if (f32(id.x) >= view.viewport.x || f32(id.y) >= view.viewport.y) { return; }
    let scale = 1.0 / view.zoom;
    let p = (vec2<f32>(id.xy) + 0.5) * scale;
    let color = shade(p, scale);
    atomicAdd(&bins[bin_of(color.x)], 1u);
    atomicAdd(&bins[256u + bin_of(color.y)], 1u);
    atomicAdd(&bins[512u + bin_of(color.z)], 1u);
    atomicAdd(&bins[768u + bin_of(dot(color, view.display_luma.xyz))], 1u);
}
