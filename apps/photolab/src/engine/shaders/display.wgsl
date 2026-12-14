// Viewport pass: working space (linear Rec.2020) to the surface (linear Display P3, premultiplied).
// The compositor applies the transfer function; no OETF here.
@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// The shown target's outline: an amber line, in linear Display P3, drawn this many pixels into the
// mask from its edge.
const OUTLINE: vec3<f32> = vec3<f32>(1.0, 0.42, 0.04);
const OUTLINE_PIXELS: f32 = 1.5;

// How much a mask value counts as inside, softened around a half.
fn inside(mask: f32) -> f32 {
    return smoothstep(0.35, 0.65, mask);
}

// How much of the outline covers result position `q`: the pixel is inside the shown mask and a pixel
// that far away in some direction is not.
fn outline(q: vec2<f32>, p: vec2<f32>, footprint: f32) -> f32 {
    let here = inside(shown_mask_at(p, footprint));
    if (here == 0.0) { return 0.0; }
    let reach = OUTLINE_PIXELS * footprint;
    var outside = 0.0;
    let offsets = array<vec2<f32>, 4>(vec2<f32>(reach, 0.0), vec2<f32>(-reach, 0.0), vec2<f32>(0.0, reach), vec2<f32>(0.0, -reach));
    for (var i = 0; i < 4; i++) {
        outside = max(outside, 1.0 - inside(shown_mask_at(image_position(q + offsets[i]), footprint)));
    }
    return here * outside;
}

@fragment
fn fragment(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let q = view.center + (frag.xy - view.viewport * 0.5) / view.zoom;
    if (any(q < vec2<f32>(0.0)) || any(q >= view.frame_offset.zw)) { return view.background; }
    let p = image_position(q);
    // Only the crop editor shows the whole frame, whose corners a turned image leaves empty.
    if (any(p < vec2<f32>(-0.5)) || any(p > view.image + 0.5)) { return view.background; }
    let footprint = 1.0 / view.zoom;
    let color = vignette(shade(p, footprint), q);
    if (view.target_info.y < 0.0) { return vec4<f32>(color, 1.0); }
    return vec4<f32>(mix(color, OUTLINE, outline(q, p, footprint)), 1.0);
}
