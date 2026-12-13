// The color at one position of the result, as a color target measures it: Oklab lightness, chroma
// and hue (degrees) of the pixel the global edits give. `center` is the position, in the result's
// pixels, and 1 / `zoom` the image pixels the sample covers.
@group(0) @binding(4) var<storage, read_write> probed: array<vec4<f32>, 1>;

@compute @workgroup_size(1)
fn main() {
    let p = image_position(view.center);
    let lab = mask_lab(global_scene(scene_at(p, 1.0 / view.zoom)));
    probed[0] = vec4<f32>(lab.x, length(lab.yz), degrees(atan2(lab.z, lab.y)), 1.0);
}
