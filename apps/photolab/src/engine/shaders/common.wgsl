// Shared by the display and histogram passes: the view uniform and the whole grade, so the
// histogram measures exactly the pixels the viewport shows.
struct View {
    viewport: vec2<f32>,   // target size in pixels
    image: vec2<f32>,      // working image size in pixels
    center: vec2<f32>,     // image pixel at the viewport center
    zoom: f32,             // target pixels per image pixel
    exposure: f32,         // linear multiplier
    to_display: mat3x3<f32>,
    background: vec4<f32>,
    camera_to_working: mat3x3<f32>, // camera RGB (as stored in the working image) to Rec.2020
    wb: mat3x3<f32>,       // white balance correction, working to working
    luma_saturation: vec4<f32>, // working-space luma weights; w is the saturation gain
    display_luma: vec4<f32>,    // display-space (linear Display P3) luma weights
    contrast: f32,         // power around mid gray; 1 is no change
    // Lens correction (DNG WarpRectilinear), per color plane. Two vec4 per plane: kr0..kr3, then
    // kt0, kt1. `warp_geometry` is the optical center in active-area pixels, then 1 / the
    // normalizing radius, then 1 when the correction is on. `crop_origin` is the working image's
    // offset inside the active area.
    warp: array<vec4<f32>, 6>,
    warp_geometry: vec4<f32>,
    crop_origin: vec4<f32>,
}

const MID_GRAY: f32 = 0.18;

@group(0) @binding(0) var<uniform> view: View;

// The display transform. Swappable: this one function is the whole transform.
// Extended Reinhard: mid gray stays near 0.15 and scene 4.0 is the white point.
fn tone(x: vec3<f32>) -> vec3<f32> {
    let w2 = 16.0;
    let c = max(x, vec3<f32>(0.0));
    return c * (1.0 + c / w2) / (1.0 + c);
}

// A camera-RGB pixel to the displayed color: linear Display P3, through the working space (linear
// Rec.2020).
// Scene-referred adjustments come first, then the display transform.
fn grade(pixel: vec3<f32>) -> vec3<f32> {
    var scene = view.wb * (view.camera_to_working * pixel) * view.exposure;
    let luma = dot(scene, view.luma_saturation.xyz);
    scene = vec3<f32>(luma) + (scene - vec3<f32>(luma)) * view.luma_saturation.w;
    scene = sign(scene) * MID_GRAY * pow(abs(scene) / MID_GRAY, vec3<f32>(view.contrast));
    return tone(view.to_display * scene);
}

// Where the corrected image takes its pixel from, for one color plane: the DNG WarpRectilinear
// opcode. `p` is a position in the working image (edges at integers); the result is too.
fn warp_source(p: vec2<f32>, plane: u32) -> vec2<f32> {
    if (view.warp_geometry.w == 0.0) { return p; }
    let active_position = p + view.crop_origin.xy;
    let d = (active_position - view.warp_geometry.xy) * view.warp_geometry.z;
    let r2 = dot(d, d);
    let k = view.warp[plane * 2u];
    let t = view.warp[plane * 2u + 1u];
    let f = k.x + r2 * (k.y + r2 * (k.z + r2 * k.w));
    let s = vec2<f32>(
        f * d.x + t.x * 2.0 * d.x * d.y + t.y * (r2 + 2.0 * d.x * d.x),
        f * d.y + t.y * 2.0 * d.x * d.y + t.x * (r2 + 2.0 * d.y * d.y),
    );
    return s / view.warp_geometry.z + view.warp_geometry.xy - view.crop_origin.xy;
}
