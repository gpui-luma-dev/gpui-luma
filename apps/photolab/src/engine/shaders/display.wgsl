// Viewport pass: working space (linear Rec.2020) to the surface (linear Display P3, premultiplied).
// The compositor applies the transfer function; no OETF here.
struct View {
    viewport: vec2<f32>,   // target size in pixels
    image: vec2<f32>,      // working image size in pixels
    center: vec2<f32>,     // image pixel at the viewport center
    zoom: f32,             // target pixels per image pixel
    exposure: f32,         // linear multiplier
    to_display: mat3x3<f32>,
    background: vec4<f32>,
    wb: mat3x3<f32>,       // white balance correction, working to working
    contrast: f32,         // power around mid gray; 1 is no change
}

const MID_GRAY: f32 = 0.18;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var working: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// The display transform. Swappable: this one function is the whole transform.
// Extended Reinhard: mid gray stays near 0.15 and scene 4.0 is the white point.
fn tone(x: vec3<f32>) -> vec3<f32> {
    let w2 = 16.0;
    let c = max(x, vec3<f32>(0.0));
    return c * (1.0 + c / w2) / (1.0 + c);
}

fn load_image(p: vec2<f32>) -> vec3<f32> {
    let q = clamp(vec2<i32>(floor(p)), vec2<i32>(0), vec2<i32>(view.image) - vec2<i32>(1));
    return textureLoad(working, q, 0).rgb;
}

// Minification by supersampling the pixel's footprint. Spike: replace with mips.
fn sample_image(p: vec2<f32>) -> vec3<f32> {
    let footprint = 1.0 / view.zoom;
    if (footprint <= 1.0) { return load_image(p); }
    let n = i32(clamp(ceil(footprint), 1.0, 8.0));
    var sum = vec3<f32>(0.0);
    for (var j = 0; j < n; j++) {
        for (var i = 0; i < n; i++) {
            let offset = (vec2<f32>(f32(i), f32(j)) + 0.5) / f32(n) - 0.5;
            sum += load_image(p + offset * footprint);
        }
    }
    return sum / f32(n * n);
}

@fragment
fn fragment(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = view.center + (frag.xy - view.viewport * 0.5) / view.zoom;
    if (any(p < vec2<f32>(0.0)) || any(p >= view.image)) { return view.background; }
    // Scene-referred adjustments in the working space, before the display transform.
    var scene = view.wb * sample_image(p) * view.exposure;
    scene = sign(scene) * MID_GRAY * pow(abs(scene) / MID_GRAY, vec3<f32>(view.contrast));
    return vec4<f32>(tone(view.to_display * scene), 1.0);
}
