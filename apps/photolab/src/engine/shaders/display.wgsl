// Viewport pass: working space (linear Rec.2020) to the surface (linear Display P3, premultiplied).
// The compositor applies the transfer function; no OETF here.
@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = view.center + (frag.xy - view.viewport * 0.5) / view.zoom;
    if (any(p < vec2<f32>(0.0)) || any(p >= view.image)) { return view.background; }
    return vec4<f32>(shade(p, 1.0 / view.zoom), 1.0);
}
