// Viewport pass: working space (linear Rec.2020) to the surface (linear Display P3, premultiplied).
// The compositor applies the transfer function; no OETF here.
@group(0) @binding(1) var working: texture_2d<f32>;
@group(0) @binding(2) var working_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn load_plane(p: vec2<f32>, plane: u32) -> f32 {
    let q = clamp(vec2<i32>(floor(p)), vec2<i32>(0), vec2<i32>(view.image) - vec2<i32>(1));
    return textureLoad(working, q, 0)[plane];
}

// One color plane at a working-image position. Magnified and 1:1 views read exact pixels;
// minified views read the mip chain trilinearly, at the level whose texels are about one target
// pixel.
fn sample_plane(p: vec2<f32>, plane: u32) -> f32 {
    let footprint = 1.0 / view.zoom;
    if (footprint <= 1.0) { return load_plane(p, plane); }
    return textureSampleLevel(working, working_sampler, p / view.image, log2(footprint))[plane];
}

// The camera-RGB pixel at `p`. With lens correction each plane reads from its own warped position,
// which also corrects lateral chromatic aberration; without it the three share one.
fn sample_image(p: vec2<f32>) -> vec3<f32> {
    if (view.warp_geometry.w == 0.0) {
        let footprint = 1.0 / view.zoom;
        if (footprint <= 1.0) { return vec3<f32>(load_plane(p, 0u), load_plane(p, 1u), load_plane(p, 2u)); }
        return textureSampleLevel(working, working_sampler, p / view.image, log2(footprint)).rgb;
    }
    return vec3<f32>(
        sample_plane(warp_source(p, 0u), 0u),
        sample_plane(warp_source(p, 1u), 1u),
        sample_plane(warp_source(p, 2u), 2u),
    );
}

@fragment
fn fragment(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = view.center + (frag.xy - view.viewport * 0.5) / view.zoom;
    if (any(p < vec2<f32>(0.0)) || any(p >= view.image)) { return view.background; }
    return vec4<f32>(grade(sample_image(p)), 1.0);
}
