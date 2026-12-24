struct Parameters {
    band: vec4<f32>, // thickness, start and sweep in turns, edge width
    color: vec4<f32>, // channel, fixed hue, P3 source, wide output
    thumb: vec4<f32>, // raw track position, radius, reserved, reserved
    edge: vec4<f32>,
    outline: vec4<f32>,
}

fn spectrum(turn: f32) -> vec3<f32> {
    let wave = abs(fract(vec3(turn) + vec3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    return clamp(wave - 1.0, vec3(0.0), vec3(1.0));
}

fn track_color(t: f32, p: Parameters) -> vec3<f32> {
    let sweep = p.band.z;
    var rgb = spectrum(t);
    let fixed = spectrum(p.color.y);
    let mirrored = abs(2.0 * t - 1.0);
    if p.color.x == 1.0 {
        let s = select(t, 1.0 - mirrored, sweep == 1.0);
        rgb = mix(vec3(1.0), fixed, s);
    } else if p.color.x == 2.0 {
        let l = select(t, mirrored, sweep == 1.0);
        rgb = vec3(l) + (fixed * 2.0 - 1.0) * min(l, 1.0-l);
    }
    return rgb;
}

fn output_color(rgb: vec3<f32>, alpha: f32, p: Parameters) -> vec4<f32> {
    if p.color.z == 0.0 { return vec4(rgb, alpha); }
    let linear = gamut_decode(rgb, 1u);
    if p.color.w > 0.0 { return vec4(linear, alpha); }
    let srgb = clamp(gamut_convert(linear, 1u, 0u), vec3(0.0), vec3(1.0));
    return vec4(gamut_encode(srgb, 0u), alpha);
}

fn shade(input: ShaderInput, p: Parameters) -> vec4<f32> {
    let tau = 6.28318530718;
    let d = input.position - input.size * 0.5;
    let half_width = p.band.x * 0.5;
    let radius = input.size.x * 0.5 - half_width;
    let start = p.band.y;
    let sweep = p.band.z;
    var dist = abs(length(d) - radius);
    if dist > half_width + p.edge.w + 1.0 { return vec4(0.0); }
    let turn = fract(atan2(d.x, -d.y) / tau - start);
    var t = turn / sweep;
    if turn > sweep {
        t = select(1.0, 0.0, turn > (1.0 + sweep) * 0.5);
        let end = (start + t * sweep) * tau;
        dist = length(d - radius * vec2(sin(end), -cos(end)));
    }
    let inset = half_width - dist;
    let alpha = clamp(0.5 + inset * input.scale_factor, 0.0, 1.0);
    var rgb = track_color(t, p);
    if p.band.w > 0.0 && inset < p.band.w { rgb = vec3(0.5); }
    var base = output_color(rgb, alpha, p);
    if p.thumb.y > 0.0 {
        let wide = p.color.w > 0.0;
        if sweep == 1.0 && p.edge.w > 0.0 {
            // The inner edge sits just inside the hole, the outer one inside the band.
            let inner = length(d) < radius;
            let edge_inset = select(inset, inset + p.edge.w, inner);
            let cover = clamp(0.5 + (p.edge.w - edge_inset) * input.scale_factor, 0.0, 1.0);
            if cover > 0.0 {
                let opacity = clamp(0.5 + edge_inset * input.scale_factor, 0.0, 1.0);
                base = vec4(mix(base.rgb, stroke_output(p.edge, wide).rgb, cover), opacity);
            }
        }
        let angle = (start + p.thumb.x * sweep) * tau;
        let delta = d - radius * vec2(sin(angle), -cos(angle));
        if length(delta) < p.thumb.y + 4.0 {
            let fill = output_color(track_color(p.thumb.x, p), 1.0, p);
            return with_thumb(base, delta, p.thumb.y, stroke_output(p.outline, wide), fill.rgb, input.scale_factor);
        }
    }
    return base;
}
