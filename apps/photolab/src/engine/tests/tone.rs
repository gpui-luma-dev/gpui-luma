//! Exposure, contrast, white balance, tone zones, levels, the base curve and profiles.
use super::*;

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn exposure_and_contrast_follow_their_formulas() {
    let mut develop = Develop::new().unwrap();
    for (exposure, contrast, scene) in
        [(1.0_f32, 0.0_f32, 0.3_f32), (-2.0, 0.0, 0.5), (0.0, 1.0, 0.36), (0.0, -1.0, 0.09), (1.0, 0.5, 0.2)]
    {
        let gained: f32 = scene * exposure.exp2();
        let expected = tone(0.18 * (gained / 0.18).powf(1.0 + 0.5 * contrast));
        let pixel = neutral_view(&mut develop, scene, |shot| Adjustments {
            exposure,
            contrast,
            ..Adjustments::as_shot(Some(shot))
        });
        for channel in pixel {
            assert!((channel - expected).abs() < 4e-3, "ev {exposure} contrast {contrast}: {pixel:?} != {expected}");
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn white_balance_warms_cools_and_leaves_the_as_shot_alone() {
    let mut develop = Develop::new().unwrap();
    let base = neutral_view(&mut develop, 0.3, |shot| Adjustments::as_shot(Some(shot)));
    for channel in base {
        assert!((channel - tone(0.3)).abs() < 4e-3, "as shot stays neutral: {base:?}");
    }
    let warm = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        temperature: shot.temperature + 2000.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(warm[0] > base[0] && warm[2] < base[2], "warmer: {warm:?} vs {base:?}");
    let cool = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        temperature: shot.temperature - 1000.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(cool[0] < base[0] && cool[2] > base[2], "cooler: {cool:?} vs {base:?}");
    let magenta = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        tint: shot.tint + 60.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(magenta[1] < base[1] && magenta[0] > base[1], "more tint is more magenta: {magenta:?} vs {base:?}");
    let green = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        tint: shot.tint - 60.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(green[1] > base[1], "less tint is greener: {green:?} vs {base:?}");
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn display_pass_draws_the_image_and_a_dark_surround() {
    let mut develop = Develop::new().unwrap();
    // Camera values proportional to the as-shot neutral are a neutral patch of scene value 0.3.
    let neutral = [0.4553134727_f32, 1.0, 0.5553145336];
    let frame = frame(32, 32, |_, _, color| neutral[color as usize] * 0.3);
    develop.load(&frame).unwrap();
    let texture = develop.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d { width: 64, height: 32, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    // The 24x24 image at 1:1 centered in a 64x32 target: surround at the left, image in the middle.
    let adjust = Adjustments::as_shot(develop.as_shot_white());
    let view = View { viewport: [64, 32], center: [12.0, 12.0], zoom: 1.0, adjust, overlay: None };
    let command = develop.encode(&texture, &view).unwrap();
    let row = (64 * 8_u32).div_ceil(256) * 256;
    let buffer = develop.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(row * 32),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = develop.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(32) },
        },
        texture.size(),
    );
    let submission = develop.queue().submit([command, encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    develop
        .device()
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(Duration::from_secs(30)) })
        .unwrap();
    receiver.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    let pixel = |x: u32, y: u32| -> [f32; 3] {
        let offset = (y * row + x * 8) as usize;
        std::array::from_fn(|i| half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]])))
    };
    // The surround is the background, flat and dark.
    for channel in pixel(2, 16) {
        assert!((channel - 0.012).abs() < 1e-3);
    }
    // The image center: scene value 0.3 through the display transform, neutral in P3.
    let center = pixel(32, 16);
    for channel in center {
        assert!((channel - tone(0.3)).abs() < 3e-3, "{center:?}");
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn saturation_scales_chroma_around_luma_and_keeps_neutrals() {
    let mut develop = Develop::new().unwrap();
    // A neutral patch is unchanged by any saturation.
    for saturation in [-1.0, 0.5, 1.0] {
        let pixel =
            neutral_view(&mut develop, 0.3, |shot| Adjustments { saturation, ..Adjustments::as_shot(Some(shot)) });
        for channel in pixel {
            assert!((channel - tone(0.3)).abs() < 4e-3, "saturation {saturation}: {pixel:?}");
        }
    }
    // A colored patch: more saturation moves channels away from the luma, less moves them toward it.
    let colored = |develop: &mut Develop, scale: f32, saturation: f32| {
        develop.load(&frame(32, 32, |_, _, color| [0.30, 0.18, 0.10][color as usize] * scale)).unwrap();
        let shot = develop.as_shot_white().unwrap();
        let adjust = Adjustments { saturation, ..Adjustments::as_shot(Some(shot)) };
        let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust, overlay: None };
        draw(develop, &view)[8 * 16 + 8]
    };
    // A patch dim enough that its saturated version still fits in the display.
    let (base, more, none) = (
        colored(&mut develop, 0.25, 0.0),
        colored(&mut develop, 0.25, 1.0),
        colored(&mut develop, 0.25, -1.0),
    );
    let spread = |p: [f32; 3]| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
    assert!(spread(more) > spread(base) && spread(base) > spread(none), "{more:?} {base:?} {none:?}");
    assert!(spread(none) < 4e-3, "saturation -1 is monochrome: {none:?}");
    // A bright patch already at the display's edge cannot gain, but more saturation never loses.
    let (base, more) = (colored(&mut develop, 1.0, 0.0), colored(&mut develop, 1.0, 1.0));
    assert!(spread(more) >= spread(base) - 4e-3, "saturation reversed at the gamut edge: {more:?} vs {base:?}");
}

/// Stops of gain at a full shadows or highlights slider: `ZONE_STOPS` in the shader.
const ZONE_STOPS: f64 = 1.3;

/// The CPU statement of the shadows and highlights gain, in stops, for scene luminance `y`: amounts
/// at three anchors (stops from mid gray), none at mid gray, joined by smooth steps and held outside.
fn zone_gain(y: f64, shadows: f64, highlights: f64) -> f64 {
    let s = (y.max(1e-6) / 0.18).log2();
    let anchors = [-4.0, 0.0, 2.0];
    let amounts = [shadows, 0.0, highlights];
    if s <= anchors[0] {
        return ZONE_STOPS * amounts[0];
    }
    for i in 0..2 {
        if s <= anchors[i + 1] {
            let t = ((s - anchors[i]) / (anchors[i + 1] - anchors[i])).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            return ZONE_STOPS * (amounts[i] + (amounts[i + 1] - amounts[i]) * t);
        }
    }
    ZONE_STOPS * amounts[2]
}

#[test]
fn no_combination_of_shadows_and_highlights_inverts_the_tone_order() {
    // Output luminance y * 2^gain must rise with y for every combination of the two sliders, so that
    // brighter scene tones are never made darker than dimmer ones.
    let levels: Vec<f64> = (-10..=10).map(|i| f64::from(i) / 10.0).collect();
    for &shadows in &levels {
        for &highlights in &levels {
            let mut last = f64::MIN;
            for i in 0..=4000 {
                let y = 0.18 * (-12.0 + f64::from(i) * 0.005).exp2();
                let out = (y * zone_gain(y, shadows, highlights).exp2()).log2();
                assert!(out >= last - 1e-9, "shadows {shadows} highlights {highlights} invert the order near y = {y}");
                last = out;
            }
        }
    }
}

#[test]
fn zones_leave_mid_gray_alone_and_each_slider_owns_its_side() {
    for (shadows, highlights) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 1.0)] {
        assert_eq!(zone_gain(0.18, shadows, highlights), 0.0, "mid gray must not move");
    }
    // The full effect is reached at each slider's own end, and held beyond it.
    assert!((zone_gain(0.18 * (-4.0_f64).exp2(), 1.0, 0.0) - ZONE_STOPS).abs() < 1e-9);
    assert!((zone_gain(0.18 * (-9.0_f64).exp2(), 1.0, 0.0) - ZONE_STOPS).abs() < 1e-9);
    assert!((zone_gain(0.18 * 2.0_f64.exp2(), 0.0, 1.0) - ZONE_STOPS).abs() < 1e-9);
    assert!((zone_gain(0.18 * 8.0_f64.exp2(), 0.0, 1.0) - ZONE_STOPS).abs() < 1e-9);
    assert_eq!(zone_gain(0.18 * 2.0_f64.exp2(), 1.0, 0.0), 0.0, "shadows do not reach the highlights");
    assert_eq!(zone_gain(0.18 * (-4.0_f64).exp2(), 0.0, 1.0), 0.0, "highlights do not reach the shadows");
}

/// The CPU statement of the black and white points on one displayed (linear) value: sRGB-encode,
/// stretch `[black, white]` to `[0, 1]`, clip, and decode.
fn levels(linear: f32, black: f32, white: f32) -> f32 {
    let encode = |x: f32| {
        let c = x.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let decode = |e: f32| {
        let c = e.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    decode((encode(linear) - black) / (white - black))
}

#[test]
fn black_and_white_points_are_levels_that_stay_ordered_and_invertible() {
    use crate::engine::adjust::Adjustments;
    let neutral = Adjustments::default();
    assert_eq!((neutral.black_point(), neutral.white_point()), (0.0, 1.0), "defaults change nothing");
    let (lift, crush) = (Adjustments { blacks: 1.0, ..neutral }, Adjustments { blacks: -1.0, ..neutral });
    assert!(lift.black_point() < 0.0 && crush.black_point() > 0.0, "positive blacks lift, negative crush");
    let (clip, relax) = (Adjustments { whites: 1.0, ..neutral }, Adjustments { whites: -1.0, ..neutral });
    assert!(
        clip.white_point() < 1.0 && relax.white_point() > 1.0,
        "positive whites push to clip, negative pull back"
    );
    // The span between the points never collapses, so the stretch is always defined and ordered.
    for blacks in [-1.0, 0.0, 1.0] {
        for whites in [-1.0, 0.0, 1.0] {
            let a = Adjustments { blacks, whites, ..neutral };
            assert!(a.white_point() - a.black_point() > 0.7);
            let mut last = -1.0;
            for i in 0..=1000 {
                let out = levels(i as f32 / 1000.0, a.black_point(), a.white_point());
                assert!(out >= last, "levels must not invert order");
                last = out;
            }
        }
    }
    // Where the points land: the black point maps to 0 and the white point to 1.
    assert!(levels(0.0, 0.1, 0.9) == 0.0 && (levels(1.0, 0.0, 0.8) - 1.0).abs() < 1e-6);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn shadows_and_highlights_match_the_cpu_curve_on_neutral_patches() {
    let mut develop = Develop::new().unwrap();
    for (shadows, highlights) in [(1.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (0.6, -0.7)] {
        for scene in [0.002_f32, 0.01, 0.05, 0.18, 0.5, 1.2, 3.0] {
            let pixel = neutral_view(&mut develop, scene, |shot| Adjustments {
                shadows: shadows as f32,
                highlights: highlights as f32,
                ..Adjustments::as_shot(Some(shot))
            });
            let expected = tone(scene * zone_gain(f64::from(scene), shadows, highlights).exp2() as f32);
            for channel in pixel {
                // Half-float storage: about 3 significant digits, so allow a relative error.
                assert!(
                    (channel - expected).abs() < 1e-3 + 0.02 * expected,
                    "shadows {shadows} highlights {highlights} scene {scene}: {pixel:?} != {expected}"
                );
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn black_and_white_points_match_levels_on_neutral_patches() {
    let mut develop = Develop::new().unwrap();
    for (blacks, whites) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (-0.5, 0.5)] {
        for scene in [0.003_f32, 0.02, 0.18, 1.0, 3.5] {
            let adjust = |shot| Adjustments { blacks, whites, ..Adjustments::as_shot(Some(shot)) };
            let pixel = neutral_view(&mut develop, scene, adjust);
            let a = Adjustments { blacks, whites, ..Adjustments::default() };
            let expected = levels(tone(scene), a.black_point(), a.white_point());
            for channel in pixel {
                assert!(
                    (channel - expected).abs() < 1e-3 + 0.02 * expected,
                    "blacks {blacks} whites {whites} scene {scene}: {pixel:?} != {expected}"
                );
            }
        }
    }
    // The ends really clip: a dark patch crushed to 0, a bright one pushed to 1.
    let dark =
        neutral_view(&mut develop, 0.01, |shot| Adjustments { blacks: -1.0, ..Adjustments::as_shot(Some(shot)) });
    assert!(dark.iter().all(|&c| c == 0.0), "{dark:?}");
    let bright =
        neutral_view(&mut develop, 3.8, |shot| Adjustments { whites: 1.0, ..Adjustments::as_shot(Some(shot)) });
    assert!(bright.iter().all(|&c| (c - 1.0).abs() < 2e-3), "{bright:?}");
    // And lifting the blacks lifts black itself: a black patch becomes visibly grey.
    let black = neutral_view(&mut develop, 0.0, |shot| Adjustments { blacks: 1.0, ..Adjustments::as_shot(Some(shot)) });
    assert!(black.iter().all(|&c| c > 0.005), "{black:?}");
}

#[test]
fn the_base_curve_keeps_chromaticity_and_stays_inside_the_display() {
    // Linear ratios between channels are the chromaticity: unchanged while nothing exceeds white.
    for color in [[0.2, 0.1, 0.02], [0.01, 0.2, 0.3], [0.5, 0.05, 0.4], [0.9, 0.9, 0.9]] {
        let out = tone_color(color);
        for i in 1..3 {
            assert!((out[i] / out[0] - color[i] / color[0]).abs() < 1e-6, "{color:?} -> {out:?}");
        }
    }
    // Grays follow the scalar curve exactly.
    for gray in [0.01_f32, 0.18, 0.5, 2.0] {
        let out = tone_color([f64::from(gray); 3]);
        for channel in out {
            assert!((channel - f64::from(tone(gray))).abs() < 1e-5, "{gray}: {out:?}");
        }
    }
    // A color with a negative channel comes inside without gaining light or reordering.
    let out = tone_color([0.5, 0.2, -0.1]);
    assert!(out[2].abs() < 1e-9 && out[0] > out[1] && out[1] > 0.0, "{out:?}");
    // Very bright saturated colors fit in the display and keep their channel order.
    for color in [[8.0, 0.1, 0.1], [0.1, 6.0, 5.0], [3.0, 2.5, 0.0], [50.0, 0.0, 0.0]] {
        let out = tone_color(color);
        assert!(out.iter().all(|&v| (-1e-9..=1.0 + 1e-9).contains(&v)), "{color:?} -> {out:?}");
        for (i, j) in [(0, 1), (1, 2), (0, 2)] {
            assert!((color[i] - color[j]) * (out[i] - out[j]) >= -1e-9, "{color:?} -> {out:?} reorders channels");
        }
    }
}

/// The direction of a displayed color away from the gray of its own luminance: its hue. Scaling a
/// color or adding neutral light leaves it unchanged.
fn hue_direction(color: [f32; 3]) -> [f32; 3] {
    let weights = color::display_luma();
    let y: f32 = (0..3).map(|i| weights[i] as f32 * color[i]).sum();
    let away = color.map(|c| c - y);
    let length = away.iter().map(|v| v * v).sum::<f32>().sqrt();
    away.map(|v| v / length)
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn contrast_whites_and_blacks_keep_the_hue() {
    let mut develop = Develop::new().unwrap();
    // Orange, cyan and purple, dim enough that nothing but Whites reaches the display's edge.
    for tint in [[1.9, 1.0, 0.35], [0.4, 1.1, 1.5], [1.4, 0.6, 1.5]] {
        develop.load(&frame(32, 32, |_, _, c| NEUTRAL[c as usize] * 0.12 * tint[c as usize])).unwrap();
        let shot = Adjustments::as_shot(develop.as_shot_white());
        let show = |develop: &Develop, adjust| {
            let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust, overlay: None };
            draw(develop, &view)[8 * 16 + 8]
        };
        let base = hue_direction(show(&develop, shot));
        for (name, adjust) in [
            ("contrast +1", Adjustments { contrast: 1.0, ..shot }),
            ("contrast -1", Adjustments { contrast: -1.0, ..shot }),
            ("whites +1", Adjustments { whites: 1.0, ..shot }),
            ("whites -1", Adjustments { whites: -1.0, ..shot }),
            ("blacks +1", Adjustments { blacks: 1.0, ..shot }),
            ("blacks -0.3", Adjustments { blacks: -0.3, ..shot }),
        ] {
            let shown = show(&develop, adjust);
            let hue = hue_direction(shown);
            let cos: f32 = (0..3).map(|i| hue[i] * base[i]).sum();
            let degrees = cos.clamp(-1.0, 1.0).acos().to_degrees();
            assert!(degrees < 2.0, "{name} moved the hue of {tint:?} by {degrees:.1} degrees: {shown:?}");
        }
    }
}

/// The CPU statement of a profile's extra curve on the base curve, in encoded values.
fn profile_curve(profile: Profile, encoded: f32) -> f32 {
    let [gamma, contrast] = profile.curve();
    let shifted = encoded.powf(gamma);
    shifted.powf(contrast) / (shifted.powf(contrast) + (1.0 - shifted).powf(contrast))
}

#[test]
fn each_profile_curve_keeps_black_and_white_and_never_inverts() {
    for profile in [Profile::Standard, Profile::HighContrast] {
        let values: Vec<f32> = (0..=100).map(|i| profile_curve(profile, i as f32 / 100.0)).collect();
        assert!(values[0] == 0.0 && (values[100] - 1.0).abs() < 1e-6, "{profile:?}");
        assert!(values.windows(2).all(|pair| pair[1] > pair[0]), "{profile:?}");
    }
    assert!(profile_curve(Profile::HighContrast, 0.2) < 0.17);
    assert!(profile_curve(Profile::HighContrast, 0.8) > 0.82);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_high_contrast_profile_follows_its_curve() {
    let mut develop = Develop::new().unwrap();
    let srgb = |v: f32| {
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    for scene in [0.01_f32, 0.05, 0.18, 0.6] {
        let drawn = |profile, develop: &mut Develop| {
            neutral_view(develop, scene, |white| Adjustments { profile, ..Adjustments::as_shot(Some(white)) })
        };
        // The as-shot color noise reduction is not applied here, and a flat patch has none to remove.
        let standard = drawn(Profile::Standard, &mut develop)[1];
        let strong = drawn(Profile::HighContrast, &mut develop)[1];
        let expected = profile_curve(Profile::HighContrast, srgb(standard));
        assert!((srgb(strong) - expected).abs() < 3e-3, "at {scene}: {} != {expected}", srgb(strong));
    }
}
