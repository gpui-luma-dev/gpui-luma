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
    // Shadows and highlights (-1..1 gain amounts), then the black and white points as displayed
    // (sRGB-encoded) values: 0 and 1 leave the image alone.
    tone_zones: vec4<f32>,
    presence: vec4<f32>,        // texture, clarity, dehaze (each -1..1); w unused
    camera_luma: vec4<f32>,     // luma of a camera-RGB pixel: weights for camera RGB
    // The haziest patches' color in camera RGB (only its brightness is used); w is its white-balanced
    // mean, the dark channel's unit, and 0 when there is none.
    airlight: vec4<f32>,
    balance: vec4<f32>,         // 1 / the as-shot neutral: camera RGB to white balanced
    contrast: f32,         // power around mid gray; 1 is no change
    vibrance: f32,         // -1..1; chroma gain weighted toward muted colors
    profile: vec2<f32>,    // gamma and S-curve exponent on the base curve; (1, 1) is no change
    // Lens correction (DNG WarpRectilinear), per color plane. Two vec4 per plane: kr0..kr3, then
    // kt0, kt1. `warp_geometry` is the optical center in active-area pixels, then 1 / the
    // normalizing radius, then 1 when the correction is on. `crop_origin` is the working image's
    // offset inside the active area. `center` and `zoom` are in the result's pixels.
    warp: array<vec4<f32>, 6>,
    warp_geometry: vec4<f32>,
    crop_origin: vec4<f32>,     // xy as above; z is 1 when the image is turned off its pixel grid
    // The crop and rotation: a position `q` in the result comes from the image at `matrix * q +
    // offset` (`frame_matrix` is row major, `frame_offset.xy` the offset); `frame_offset.zw` is the
    // result's size.
    frame_matrix: vec4<f32>,
    frame_offset: vec4<f32>,
    // Color grading: per range (shadows, midtones, highlights, global) the filter in rgb and the
    // luminance change in stops in w; then the two crossovers, their width (in stops) and 1 when any
    // is set.
    grade: array<vec4<f32>, 4>,
    grade_edges: vec4<f32>,
}

const MID_GRAY: f32 = 0.18;
// Stops of gain at a full tone-zone slider. Tied to the zone spacing below: with these anchors a
// gain this size cannot invert the tone order (see the monotonicity test).
const ZONE_STOPS: f32 = 1.3;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var working: texture_2d<f32>;
@group(0) @binding(2) var working_sampler: sampler;
// The refined dark channel: per eighth-resolution texel the line (a, b) in `dark = a * intensity + b`.
@group(0) @binding(3) var refined: texture_2d<f32>;

// The display transform: the base curve. Swappable: this one function is the whole transform.
// A baseline lift of one stop, an extended Reinhard shoulder (scene white at 4.0), then a gentle
// S-curve on the encoded value that keeps black, mid and white where they are and steepens between.
// Together they put mid gray near the middle of the display range, as a raw converter's default does.
const BASE_EXPOSURE: f32 = 2.0;
const BASE_WHITE_SQ: f32 = 64.0;  // (4.0 scene white * BASE_EXPOSURE) squared
const BASE_CONTRAST: f32 = 1.2;

fn tone(x: vec3<f32>) -> vec3<f32> {
    let y = max(x, vec3<f32>(0.0)) * BASE_EXPOSURE;
    let r = y * (1.0 + y / BASE_WHITE_SQ) / (1.0 + y);
    let e = vec3<f32>(srgb_encode(r.x), srgb_encode(r.y), srgb_encode(r.z));
    let up = pow(e, vec3<f32>(BASE_CONTRAST));
    let down = pow(vec3<f32>(1.0) - e, vec3<f32>(BASE_CONTRAST));
    var curved = up / (up + down);
    if (view.profile.x != 1.0 || view.profile.y != 1.0) {
        let shifted = pow(curved, vec3<f32>(view.profile.x));
        let rise = pow(shifted, vec3<f32>(view.profile.y));
        let fall = pow(vec3<f32>(1.0) - shifted, vec3<f32>(view.profile.y));
        curved = rise / (rise + fall);
    }
    return vec3<f32>(srgb_decode(curved.x), srgb_decode(curved.y), srgb_decode(curved.z));
}

// A color whose luminance is `y`, eased toward the gray of that luminance until no channel exceeds
// display white. This keeps the hue and gives up saturation, where clipping would bend the hue.
fn fit_to_white(color: vec3<f32>, y: f32) -> vec3<f32> {
    let peak = max(color.r, max(color.g, color.b));
    if (peak <= 1.0) { return color; }
    let gray = min(y, 1.0);
    return vec3<f32>(gray) + (color - vec3<f32>(y)) * clamp((1.0 - gray) / (peak - y), 0.0, 1.0);
}

// The base curve applied to brightness only. Running it on each channel bends hues (orange toward
// yellow, cyan toward blue); scaling the color by what the curve does to its luminance keeps the
// chromaticity. A negative channel (a color outside Display P3) is first brought to zero by easing
// toward gray: clipping it alone would add light and bend the hue.
fn tone_color(color: vec3<f32>) -> vec3<f32> {
    let y = dot(color, view.display_luma.xyz);
    if (y <= 0.0) { return vec3<f32>(0.0); }
    let low = min(color.r, min(color.g, color.b));
    var c = color;
    if (low < 0.0) { c = vec3<f32>(y) + (color - vec3<f32>(y)) * (y / (y - low)); }
    let out_y = min(tone(vec3<f32>(y)).x, 1.0);
    return fit_to_white(c * (out_y / y), out_y);
}

fn smooth_between(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// The gain, in stops, the shadows and highlights sliders give a scene luminance `y`. Each is an
// amount at an anchor luminance (in stops from mid gray), with none at mid gray itself, joined by
// smooth steps and held beyond the outer anchors. Adjacent anchors are far enough apart that the
// gain's slope never falls below -1 stop per stop, so the curve stays monotonic: no tone is ever
// inverted.
fn zone_gain_stops(y: f32) -> f32 {
    let s = log2(max(y, 1e-6) / MID_GRAY);
    var anchor = array<f32, 3>(-4.0, 0.0, 2.0);
    var amount = array<f32, 3>(view.tone_zones.x, 0.0, view.tone_zones.y);
    if (s <= anchor[0]) { return ZONE_STOPS * amount[0]; }
    for (var i = 0; i < 2; i++) {
        if (s <= anchor[i + 1]) {
            return ZONE_STOPS * mix(amount[i], amount[i + 1], smooth_between(anchor[i], anchor[i + 1], s));
        }
    }
    return ZONE_STOPS * amount[2];
}

fn srgb_encode(x: f32) -> f32 {
    let c = clamp(x, 0.0, 1.0);
    if (c <= 0.0031308) { return 12.92 * c; }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn srgb_decode(e: f32) -> f32 {
    let c = clamp(e, 0.0, 1.0);
    if (c <= 0.04045) { return c / 12.92; }
    return pow((c + 0.055) / 1.055, 2.4);
}

// Levels on the displayed image: the black point is where pure black lands and the white point
// where pure white lands, in sRGB-encoded values. A black point below 0 lifts the blacks; above 0
// it crushes them. A white point below 1 pushes the top to clip; above 1 pulls it back. The levels
// act on luminance so hue holds: the color is scaled to its new luminance, except that lifted
// blacks are added as neutral light, since scaling cannot lift black.
fn apply_points(color: vec3<f32>) -> vec3<f32> {
    let black = view.tone_zones.z;
    let white = view.tone_zones.w;
    if (black == 0.0 && white == 1.0) { return color; }
    let y = dot(color, view.display_luma.xyz);
    let encoded = srgb_encode(y);
    let new_y = srgb_decode((encoded - black) / (white - black));
    var scaled_y = new_y;
    if (black < 0.0) { scaled_y = srgb_decode(encoded / white); }
    var out = vec3<f32>(new_y);
    if (y > 1e-6) { out = color * (scaled_y / y) + vec3<f32>(new_y - scaled_y); }
    return fit_to_white(out, new_y);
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
    if (footprint <= 1.0 && view.crop_origin.z == 0.0) { return load_plane(p, plane); }
    return sample_level(p, log2(max(footprint, 1.0)))[plane];
}

// The camera-RGB pixel at `p`. With lens correction each plane reads from its own warped position,
// which also corrects lateral chromatic aberration; without it the three share one.
fn sample_camera(p: vec2<f32>, footprint: f32) -> vec3<f32> {
    if (view.warp_geometry.w == 0.0) {
        if (footprint <= 1.0 && view.crop_origin.z == 0.0) {
            return vec3<f32>(load_plane(p, 0u), load_plane(p, 1u), load_plane(p, 2u));
        }
        return sample_level(p, log2(max(footprint, 1.0)));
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
// coarse are the luma at two mip levels, so the amount multiplies the band between them. At 1:1 the
// bands are fixed in source pixels (level k is 2^k pixels): texture 1 to 4 pixel detail, clarity 8 to
// 64. Zoomed out, a band that would sit below the displayed pixel moves up with it, keeping its
// width, so each slider always acts on the finest detail of its kind that the view can show.
fn detail_gain(p: vec2<f32>, footprint: f32) -> f32 {
    let display = log2(max(footprint, 1.0));
    var gain = 1.0;
    for (var band = 0; band < 2; band++) {
        let amount = view.presence[band];
        if (amount == 0.0) { continue; }
        let fine = select(3.0, 0.0, band == 0);
        let coarse = select(6.0, 2.0, band == 0);
        let fine_level = max(fine, display);
        let coarse_level = max(coarse, fine_level + (coarse - fine));
        let ratio = luma_at(p, fine_level) / luma_at(p, coarse_level);
        gain *= pow(clamp(ratio, 0.25, 4.0), amount);
    }
    return gain;
}

// Dehaze. Haze is modeled as I = J t + A (1 - t). Positive amounts estimate the transmission t from
// the dark channel around the pixel and invert the model; negative amounts add haze by mixing toward
// the airlight. The dark channel is a patch minimum refined by a guided filter (see refine.wgsl), so
// it follows the image's edges.
const DEHAZE_OMEGA: f32 = 0.95;
const DEHAZE_T0: f32 = 0.15;

// The dark channel at working-image position `p`, for a pixel of this camera RGB: the fitted line,
// interpolated between its four nearest texels and evaluated at the pixel's own intensity.
fn dark_at(p: vec2<f32>, camera: vec3<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(refined));
    let q = p / view.image * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(q));
    let f = q - floor(q);
    var line = vec2<f32>(0.0);
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let weight = select(1.0 - f.x, f.x, i == 1) * select(1.0 - f.y, f.y, j == 1);
            let at = clamp(base + vec2<i32>(i, j), vec2<i32>(0), size - vec2<i32>(1));
            line += textureLoad(refined, at, 0).xy * weight;
        }
    }
    let intensity = dot(camera * view.balance.xyz, vec3<f32>(1.0 / 3.0));
    return line.x * intensity + line.y;
}

fn dehaze_scene(scene: vec3<f32>, p: vec2<f32>, camera: vec3<f32>) -> vec3<f32> {
    let amount = view.presence.z;
    if (amount == 0.0 || view.airlight.w <= 0.0) { return scene; }
    // The veil is neutral: only the airlight's brightness is used. The estimate's color is whatever
    // the haziest-looking patches happen to be, which on a photo without haze is a bright object, and
    // using it would tint the whole image.
    let light = view.wb * (view.camera_to_working * view.airlight.xyz) * view.exposure;
    let a = vec3<f32>(dot(light, view.luma_saturation.xyz));
    if (amount < 0.0) {
        let t = 1.0 + 0.6 * amount;
        return scene * t + a * (1.0 - t);
    }
    let d = dark_at(p, camera) / view.airlight.w;
    let t = max(1.0 - DEHAZE_OMEGA * amount * clamp(d, 0.0, 1.0), DEHAZE_T0);
    return (scene - a) / t + a;
}

// Vibrance: a chroma gain that is full for gray-ish colors and fades to none for fully saturated
// ones, so muted colors move most and vivid ones are protected from clipping. A pixel's saturation
// is its channel spread relative to its largest channel. Grays have no chroma and do not change.
fn apply_vibrance(color: vec3<f32>) -> vec3<f32> {
    if (view.vibrance == 0.0) { return color; }
    let high = max(color.r, max(color.g, color.b));
    let low = min(color.r, min(color.g, color.b));
    let saturation = clamp((high - low) / max(high, 1e-6), 0.0, 1.0);
    let luma = dot(color, view.luma_saturation.xyz);
    return vec3<f32>(luma) + (color - vec3<f32>(luma)) * (1.0 + view.vibrance * (1.0 - saturation));
}

// Color grading, on scene light. The ranges are weighted by stops from mid gray, and the global
// grade applies everywhere; each filters toward its hue with luminance restored, then brightens or
// darkens.
fn grade_tones(scene: vec3<f32>) -> vec3<f32> {
    if (view.grade_edges.w == 0.0) { return scene; }
    let y = dot(scene, view.luma_saturation.xyz);
    if (y <= 0.0) { return scene; }
    let s = log2(y / MID_GRAY);
    let half_width = 0.5 * view.grade_edges.z;
    let shadows = 1.0 - smooth_between(view.grade_edges.x - half_width, view.grade_edges.x + half_width, s);
    let highlights = smooth_between(view.grade_edges.y - half_width, view.grade_edges.y + half_width, s);
    let midtones = max(1.0 - shadows - highlights, 0.0);
    let low = view.grade[0];
    let mid = view.grade[1];
    let high = view.grade[2];
    let everywhere = view.grade[3];
    let one = vec3<f32>(1.0);
    let gain = one + shadows * (low.rgb - one) + midtones * (mid.rgb - one) + highlights * (high.rgb - one);
    let tinted = scene * gain * everywhere.rgb;
    let tinted_y = dot(tinted, view.luma_saturation.xyz);
    if (tinted_y <= 0.0) { return scene; }
    let stops = shadows * low.w + midtones * mid.w + highlights * high.w + everywhere.w;
    return tinted * (y / tinted_y) * exp2(stops);
}

// A scene-referred working-space pixel to the displayed color (linear Display P3): shadows and
// highlights, then saturation, contrast, the display transform and the black and white points.
fn finish(pixel: vec3<f32>) -> vec3<f32> {
    var scene = pixel;
    let y = dot(scene, view.luma_saturation.xyz);
    if (y > 1e-6 && (view.tone_zones.x != 0.0 || view.tone_zones.y != 0.0)) {
        scene *= exp2(zone_gain_stops(y));
    }
    let luma = dot(scene, view.luma_saturation.xyz);
    scene = vec3<f32>(luma) + (scene - vec3<f32>(luma)) * view.luma_saturation.w;
    scene = apply_vibrance(scene);
    // Contrast is a power around mid gray on luminance, so it spreads tones without moving hues.
    let y_scene = dot(scene, view.luma_saturation.xyz);
    if (view.contrast != 1.0 && y_scene > 0.0) {
        scene *= MID_GRAY * pow(y_scene / MID_GRAY, view.contrast) / y_scene;
    }
    scene = grade_tones(scene);
    return apply_points(tone_color(view.to_display * scene));
}

// The image position shown at position `q` of the result.
fn image_position(q: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(dot(view.frame_matrix.xy, q), dot(view.frame_matrix.zw, q)) + view.frame_offset.xy;
}

// The displayed color at working-image position `p`, for a pixel covering `footprint` image pixels.
fn shade(p: vec2<f32>, footprint: f32) -> vec3<f32> {
    let camera = sample_camera(p, footprint);
    var scene = view.wb * (view.camera_to_working * camera) * view.exposure;
    scene = dehaze_scene(scene, p, camera);
    if (view.presence.x != 0.0 || view.presence.y != 0.0) {
        scene *= detail_gain(warp_source(p, 1u), footprint);
    }
    return finish(scene);
}
