// Field math uses encoded components in the selected primaries. Model numbers match Model in model.rs.
struct Parameters {
    model: f32,
    hue: f32,
    saturation: f32,
    value: f32,
    space: f32,
    preview: f32,
    thumb_uv: vec2<f32>, // separate P3 fill
    thumb: vec4<f32>, // combined UV, radius, reserved
    edge: vec4<f32>,
    outline: vec4<f32>,
}

fn spectrum(turn: f32) -> vec3<f32> {
    let wave = abs(fract(vec3(turn) + vec3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    return clamp(wave - 1.0, vec3(0.0), vec3(1.0));
}

fn field_color(input: ShaderInput, p: Parameters, uv: vec2<f32>, is_fill: bool) -> vec4<f32> {
    let size = max(input.size, vec2(1.0));
    let space = u32(p.space);
    let model = u32(p.model);
    let white = vec3(1.0);
    let v = 1.0 - uv.y;
    switch model {
        case 0u: { return vec4(v * mix(white, spectrum(uv.x), p.saturation), 1.0); }
        case 1u, 4u: {
            var alpha = 1.0;
            if model == 4u {
                // TriangleDomain::up has its apex at (.5, 0) and spans the bottom edge.
                let distance = abs(uv.x - 0.5) - uv.y * 0.5;
                let width = length(vec2(1.0, 0.5) / size) / input.scale_factor;
                alpha = clamp(0.5 - distance / width, 0.0, 1.0);
            }
            return vec4(v * mix(white, spectrum(p.hue / 360.0), uv.x), alpha);
        }
        case 2u: { return vec4(p.value * mix(white, spectrum(uv.x), v), 1.0); }
        case 3u: {
            // The SDK reserves six logical pixels for the white and black endpoints.
            if !is_fill && input.position.x >= size.x - 6.0 {
                return vec4(select(vec3(0.0), white, uv.y < 0.5), 1.0);
            }
            return vec4(mix(white, spectrum(uv.x), min(2.0 * uv.y, 1.0)) * min(2.0 * v, 1.0), 1.0);
        }
        default: {}
    }
    let d = (uv - 0.5) * vec2(2.0, -2.0);
    let radius = length(d);
    let alpha = clamp(0.5 + (1.0 - radius) * size.x * 0.5 * input.scale_factor, 0.0, 1.0);
    if alpha == 0.0 { return vec4(0.0); }
    var angle = 0.0;
    if radius > 0.0 { angle = atan2(d.y, d.x); }
    let s = min(radius, 1.0);
    let hue = spectrum(angle / 6.28318530718);
    var rgb = mix(white, hue, s);
    switch model {
        case 5u: { rgb *= p.value; }
        case 6u: {} // White mix in encoded RGB.
        case 7u: { rgb = vec3(p.value) + (hue * 2.0 - 1.0) * s * min(p.value, 1.0 - p.value); }
        case 8u: { rgb = gamut_encode(mix(white, gamut_decode(hue, space), s), space); }
        default: {
            let lightness = mix(1.0, 0.35 + 0.5 * p.value, s);
            let lab = gamut_from_oklch(vec3(lightness, s * 0.33, degrees(angle)));
            // Match OklchWheelModel's fixed-lightness chroma reduction.
            rgb = gamut_encode(gamut_map(gamut_from_oklab(lab, space), space, 1u), space);
        }
    }
    return vec4(rgb, alpha);
}

fn output_color(color: vec4<f32>, p: Parameters) -> vec4<f32> {
    if p.space == 0.0 { return color; }
    let linear = gamut_decode(color.rgb, 1u);
    if p.preview > 0.5 {
        let srgb = clamp(gamut_convert(linear, 1u, 0u), vec3(0.0), vec3(1.0));
        return vec4(gamut_encode(srgb, 0u), color.a);
    }
    return vec4(linear, color.a);
}

fn shade(input: ShaderInput, p: Parameters) -> vec4<f32> {
    if p.thumb_uv.x >= 0.0 {
        let rgb = field_color(input, p, p.thumb_uv, true).rgb;
        let radius = min(input.size.x, input.size.y) * 0.5;
        let inset = radius - length(input.position - input.size * 0.5);
        let alpha = clamp(0.5 + inset * input.scale_factor, 0.0, 1.0);
        return output_color(vec4(rgb, alpha), p);
    }
    let uv = clamp(input.position / max(input.size, vec2(1.0)), vec2(0.0), vec2(1.0));
    var base = output_color(field_color(input, p, uv, false), p);
    let radius = p.thumb.z;
    if radius > 0.0 {
        let wide = p.space == 1.0 && p.preview == 0.0;
        let sides = min(input.position, input.size - input.position);
        var inset = min(sides.x, sides.y);
        if p.model >= 5.0 {
            inset = input.size.x * 0.5 - length(input.position - input.size * 0.5);
        } else if p.model == 4.0 {
            let slope = input.size.x / (2.0 * input.size.y);
            let side = input.position.y * slope - abs(input.position.x - input.size.x * 0.5);
            inset = min(side / length(vec2(1.0, slope)), input.size.y - input.position.y);
        }
        let border = clamp(0.5 + (p.edge.w - inset) * input.scale_factor, 0.0, 1.0);
        if border > 0.0 && p.edge.w > 0.0 {
            base = vec4(mix(base.rgb, stroke_output(p.edge, wide).rgb, border), base.a);
        }
        // InsideField maps the selection into the box inset by one thumb radius.
        let center = input.size * 0.5 + (p.thumb.xy - 0.5) * max(input.size - 2.0 * radius, vec2(0.0));
        let delta = input.position - center;
        if length(delta) < radius + 4.0 {
            let fill = output_color(field_color(input, p, p.thumb.xy, true), p);
            return with_thumb(base, delta, radius, stroke_output(p.outline, wide), fill.rgb, input.scale_factor);
        }
    }
    return base;
}
