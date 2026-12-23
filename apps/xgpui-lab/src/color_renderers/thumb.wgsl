fn stroke_output(stroke: vec4<f32>, wide: bool) -> vec4<f32> {
    if wide {
        return vec4(gamut_convert(gamut_decode(stroke.rgb, 0u), 0u, 1u), stroke.w);
    }
    return stroke;
}

// Composite in the program's output space. The base can be transparent
// where the thumb overlaps a triangle edge.
fn with_thumb(base: vec4<f32>, delta: vec2<f32>, radius: f32, outline: vec4<f32>,
              fill: vec3<f32>, scale: f32) -> vec4<f32> {
    let inset = radius - length(delta);
    let cover = clamp(vec3(0.5) + (vec3(inset) - vec3(0.0, 1.0, 2.0) * outline.w) * scale, vec3(0.0), vec3(1.0));
    let outer = outline.rgb;
    let ink = outer * (cover.x - cover.y) + vec3(cover.y - cover.z) + fill * cover.z;
    let shadow = 0.24 * (1.0 - smoothstep(radius - 1.0, radius + 3.0, length(delta - vec2(0.0, 1.0))));
    let visible = (1.0 - cover.x) * (1.0 - shadow) * base.a;
    let alpha = cover.x + (1.0 - cover.x) * shadow + visible;
    return vec4((ink + base.rgb * visible) / max(alpha, 0.00001), alpha);
}
