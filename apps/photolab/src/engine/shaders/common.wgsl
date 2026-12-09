// Shared by the display and histogram passes: the view uniform, the sampling of the working image
// and the whole grade, so the histogram measures exactly the pixels the viewport shows.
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
    tone_zones: vec4<f32>,      // blacks, shadows, highlights, whites; each -1..1
    presence: vec4<f32>,        // texture, clarity; each -1..1 (zw unused)
    camera_luma: vec4<f32>,     // luma of a camera-RGB pixel: weights for camera RGB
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
// Stops of gain at a full tone-zone slider. Fixed by the zone spacing below: with these anchors a
// gain this size cannot invert the tone order (see the monotonicity test).
const ZONE_STOPS: f32 = 1.0;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var working: texture_2d<f32>;
@group(0) @binding(2) var working_sampler: sampler;

// The display transform. Swappable: this one function is the whole transform.
// Extended Reinhard: mid gray stays near 0.15 and scene 4.0 is the white point.
fn tone(x: vec3<f32>) -> vec3<f32> {
    let w2 = 16.0;
    let c = max(x, vec3<f32>(0.0));
    return c * (1.0 + c / w2) / (1.0 + c);
}

fn smooth_between(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// The gain, in stops, the tone zones give a scene luminance `y`. The four sliders are amounts at
// four anchor luminances (in stops from mid gray), with none at mid gray itself, joined by smooth
// steps. Adjacent anchors are far enough apart that the gain's slope never falls below -1 stop per
// stop, so the curve stays monotonic: no tone is ever inverted.
fn zone_gain_stops(y: f32) -> f32 {
    let s = log2(max(y, 1e-6) / MID_GRAY);
    var anchor = array<f32, 5>(-7.0, -4.0, 0.0, 2.0, 5.0);
    var amount = array<f32, 5>(view.tone_zones.x, view.tone_zones.y, 0.0, view.tone_zones.z, view.tone_zones.w);
    if (s <= anchor[0]) { return ZONE_STOPS * amount[0]; }
    for (var i = 0; i < 4; i++) {
        if (s <= anchor[i + 1]) {
            return ZONE_STOPS * mix(amount[i], amount[i + 1], smooth_between(anchor[i], anchor[i + 1], s));
        }
    }
    return ZONE_STOPS * amount[4];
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

fn load_plane(p: vec2<f32>, plane: u32) -> f32 {
    let q = clamp(vec2<i32>(floor(p)), vec2<i32>(0), vec2<i32>(textureDimensions(working)) - vec2<i32>(1));
    return textureLoad(working, q, 0)[plane];
}

// The working image at `p`, trilinear at mip `level`.
fn sample_level(p: vec2<f32>, level: f32) -> vec3<f32> {
    return textureSampleLevel(working, working_sampler, p / view.image, level).rgb;
}

// One color plane at a working-image position, for a pixel covering `footprint` image pixels:
// magnified and 1:1 views read exact pixels, minified views read the mip chain trilinearly at the
// level whose texels are about one pixel.
fn sample_plane(p: vec2<f32>, plane: u32, footprint: f32) -> f32 {
    if (footprint <= 1.0) { return load_plane(p, plane); }
    return sample_level(p, log2(footprint))[plane];
}

// The camera-RGB pixel at `p`. With lens correction each plane reads from its own warped position,
// which also corrects lateral chromatic aberration; without it the three share one.
fn sample_camera(p: vec2<f32>, footprint: f32) -> vec3<f32> {
    if (view.warp_geometry.w == 0.0) {
        if (footprint <= 1.0) {
            return vec3<f32>(load_plane(p, 0u), load_plane(p, 1u), load_plane(p, 2u));
        }
        return sample_level(p, log2(footprint));
    }
    return vec3<f32>(
        sample_plane(warp_source(p, 0u), 0u, footprint),
        sample_plane(warp_source(p, 1u), 1u, footprint),
        sample_plane(warp_source(p, 2u), 2u, footprint),
    );
}

// A floor under the luma that detail ratios divide by. Deep shadows (and chroma errors that make a
// camera-RGB luma tiny or negative) would otherwise turn a small difference into a huge ratio.
const DETAIL_FLOOR: f32 = 0.004;

// Luma of the working image at `p` and mip `level`, lifted by the detail floor.
fn luma_at(p: vec2<f32>, level: f32) -> f32 {
    return max(dot(view.camera_luma.xyz, sample_level(p, level)), 0.0) + DETAIL_FLOOR;
}

// Local contrast at two scales: the gain that scales a pixel by (fine / coarse)^amount, where fine and
// coarse are the luma at two mip levels, so the amount multiplies the band between them. Levels are
// in source pixels (level k is 2^k pixels), so the scale of a band does not change with zoom; a
// band finer than the displayed pixel does not exist at that zoom, and fades out as its levels
// meet the display's own level.
fn detail_gain(p: vec2<f32>, footprint: f32) -> f32 {
    let display = log2(max(footprint, 1.0));
    var gain = 1.0;
    // Texture: 1 to 4 pixel detail. Clarity: 8 to 64 pixel detail.
    for (var band = 0; band < 2; band++) {
        let amount = view.presence[band];
        if (amount == 0.0) { continue; }
        let fine = select(3.0, 0.0, band == 0);
        let coarse = select(6.0, 2.0, band == 0);
        let ratio = luma_at(p, max(fine, display)) / luma_at(p, max(coarse, display));
        gain *= pow(clamp(ratio, 0.25, 4.0), amount);
    }
    return gain;
}

// A scene-referred working-space pixel to the displayed color (linear Display P3): the tone zones,
// then saturation, contrast and the display transform.
fn finish(pixel: vec3<f32>) -> vec3<f32> {
    var scene = pixel;
    let y = dot(scene, view.luma_saturation.xyz);
    if (y > 1e-6 && any(view.tone_zones != vec4<f32>(0.0))) {
        scene *= exp2(zone_gain_stops(y));
    }
    let luma = dot(scene, view.luma_saturation.xyz);
    scene = vec3<f32>(luma) + (scene - vec3<f32>(luma)) * view.luma_saturation.w;
    scene = sign(scene) * MID_GRAY * pow(abs(scene) / MID_GRAY, vec3<f32>(view.contrast));
    return tone(view.to_display * scene);
}

// The displayed color at working-image position `p`, for a pixel covering `footprint` image pixels.
fn shade(p: vec2<f32>, footprint: f32) -> vec3<f32> {
    let camera = sample_camera(p, footprint);
    var scene = view.wb * (view.camera_to_working * camera) * view.exposure;
    if (view.presence.x != 0.0 || view.presence.y != 0.0) {
        scene *= detail_gain(warp_source(p, 1u), footprint);
    }
    return finish(scene);
}
