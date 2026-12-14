//! Texture, clarity, dehaze, vibrance and the vignette.
use super::*;

/// The standard deviation of the displayed green over a view: how much local contrast it holds.
fn spread(develop: &Develop, adjust: Adjustments, zoom: f32) -> f32 {
    let view = View { viewport: [64, 64], center: [64.0, 64.0], zoom, adjust, overlay: None };
    let values: Vec<f32> = draw(develop, &view).iter().map(|p| p[1]).collect();
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt()
}

/// A frame whose luminance is a sine in x of this period (pixels): detail at one scale only.
fn grating(period: f32) -> RawFrame {
    frame(200, 200, |x, _, color| {
        NEUTRAL[color as usize] * (0.2 + 0.1 * (std::f32::consts::TAU * x as f32 / period).sin())
    })
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn texture_and_clarity_act_on_their_own_scales_and_leave_other_scales_alone() {
    let mut develop = Develop::new().unwrap();
    let with = |develop: &Develop, texture: f32, clarity: f32, zoom: f32| {
        let adjust = Adjustments { texture, clarity, ..Adjustments::as_shot(develop.as_shot_white()) };
        spread(develop, adjust, zoom)
    };
    // A 6 px grating is texture-scale detail.
    develop.load(&grating(6.0)).unwrap();
    let base = with(&develop, 0.0, 0.0, 1.0);
    let (more, less) = (with(&develop, 1.0, 0.0, 1.0), with(&develop, -1.0, 0.0, 1.0));
    assert!(more > base * 1.5, "texture +1 must raise fine contrast: {more} vs {base}");
    assert!(less < base * 0.6, "texture -1 must smooth fine detail: {less} vs {base}");
    let (up, down) = (with(&develop, 0.0, 1.0, 1.0), with(&develop, 0.0, -1.0, 1.0));
    assert!(
        (up - base).abs() < base * 0.05 && (down - base).abs() < base * 0.05,
        "clarity must not touch 6 px detail"
    );
    // Zoomed out to a quarter, texture moves up with the display and acts on what is now the finest
    // detail the view can show: a 16 px grating, which is 4 displayed pixels.
    develop.load(&grating(16.0)).unwrap();
    let (base4, more4, less4) =
        (with(&develop, 0.0, 0.0, 0.25), with(&develop, 1.0, 0.0, 0.25), with(&develop, -1.0, 0.0, 0.25));
    assert!(more4 > base4 * 1.15, "texture must still raise fine contrast when zoomed out: {more4} vs {base4}");
    assert!(less4 < base4 * 0.95, "and smooth it: {less4} vs {base4}");

    // A 48 px grating is clarity-scale detail.
    develop.load(&grating(48.0)).unwrap();
    let base = with(&develop, 0.0, 0.0, 1.0);
    let (up, down) = (with(&develop, 0.0, 1.0, 1.0), with(&develop, 0.0, -1.0, 1.0));
    assert!(up > base * 1.4, "clarity +1 must raise local contrast: {up} vs {base}");
    assert!(down < base * 0.5, "clarity -1 must flatten it: {down} vs {base}");
    let (tex_up, tex_down) = (with(&develop, 1.0, 0.0, 1.0), with(&develop, -1.0, 0.0, 1.0));
    assert!(
        (tex_up - base).abs() < base * 0.1 && (tex_down - base).abs() < base * 0.1,
        "texture must not touch 48 px detail"
    );
    // Flat areas are unchanged by either.
    develop.load(&frame(136, 136, |_, _, c| NEUTRAL[c as usize] * 0.2)).unwrap();
    let flat = with(&develop, 0.0, 0.0, 1.0);
    assert!(with(&develop, 1.0, 1.0, 1.0) <= flat + 1e-3, "detail sliders must not invent detail in a flat area");
}

/// The synthetic hazy frame's haze: neutral after white balance (camera values in the as-shot
/// neutral's proportions), at 0.9, and its transmission.
const HAZE_BRIGHTNESS: f32 = 0.9;

const HAZE: [f32; 3] = [NEUTRAL[0] * HAZE_BRIGHTNESS, NEUTRAL[1] * HAZE_BRIGHTNESS, NEUTRAL[2] * HAZE_BRIGHTNESS];

const TRANSMISSION: f32 = 0.6;

/// Whether a sensor pixel lies in the frame's "sky": a corner of fully opaque haze, where the
/// airlight can be seen directly.
fn in_sky(x: u32, y: u32) -> bool {
    x < 136 && y < 136
}

/// Whether a sensor pixel lies inside a black square: each 8 x 8 cell holds a 6 x 6 square, so every
/// patch has a pixel with a near-zero channel and the dark channel prior holds.
fn in_black_square(x: u32, y: u32) -> bool {
    (1..=6).contains(&(x % 8)) && (1..=6).contains(&(y % 8))
}

/// A hazy frame: scene color `J` seen through haze, `I = J t + A (1 - t)`. The sky is pure haze;
/// elsewhere black squares sit inside a 2 px border of mid-gray scene color.
fn hazy_frame() -> RawFrame {
    frame(520, 520, |x, y, color| {
        let haze = HAZE[color as usize];
        if in_sky(x, y) {
            return haze;
        }
        let scene = if in_black_square(x, y) {
            0.0
        } else {
            0.35 * NEUTRAL[color as usize]
        };
        scene * TRANSMISSION + haze * (1.0 - TRANSMISSION)
    })
}

/// The displayed color at the center of a black square away from the sky, for these adjustments.
fn dark_square_color(develop: &Develop, adjust: Adjustments) -> [f32; 3] {
    // Working pixel 327 is sensor pixel 331 = 8 * 41 + 3, inside a square and far enough from the sky
    // that the refinement's window holds only the pattern. The view's pixel (8, 8) is centered at
    // `center` + 0.5, so a center of 327.0 shows that pixel.
    let view = View { viewport: [16, 16], center: [327.0, 327.0], zoom: 1.0, adjust, overlay: None };
    draw(develop, &view)[8 * 16 + 8]
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_inverts_the_haze_model_from_the_estimated_airlight() {
    let mut develop = Develop::new().unwrap();
    let frame = hazy_frame();
    develop.load(&frame).unwrap();
    let airlight = develop.airlight().unwrap();
    // The sky patches are the haziest, so the estimate is the true haze color.
    for channel in 0..3 {
        assert!((airlight[channel] - HAZE[channel]).abs() < 0.02, "airlight {airlight:?} vs {HAZE:?}");
    }
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let hazy = dark_square_color(&develop, shot);
    let cleared = dark_square_color(&develop, Adjustments { dehaze: 1.0, ..shot });
    // The CPU statement of the inversion: the dark channel behind a black square is the smallest haze
    // channel times the veil, the transmission follows from it, and the scene is `(I - A) / t + A`.
    let m = color::camera_to_working(frame.calibration.daylight.matrix, frame.neutral).unwrap();
    let veil_cam = HAZE.map(|a| f64::from(a * (1.0 - TRANSMISSION)));
    // The dark channel the shader evaluates at the pixel: the refined line of the texel under it,
    // at the pixel's own white-balanced intensity (the veil, neutral at 0.36). The pattern repeats
    // every 8 px, so the guided filter sees a flat dark channel there.
    let (width, lines) = develop.refined_lines();
    let line = lines[(40 * width + 40) as usize];
    let intensity = f64::from(HAZE_BRIGHTNESS * (1.0 - TRANSMISSION));
    let dark = f64::from(line[0]) * intensity + f64::from(line[1]);
    assert!(dark > 0.1 && dark <= intensity + 1e-2, "dark channel {dark}");
    let mean = f64::from(airlight[3]);
    let t = (1.0 - f64::from(dehaze_omega()) * (dark / mean).clamp(0.0, 1.0))
        .max(f64::from(crate::engine::dehaze::MIN_TRANSMISSION));
    let veil = color::mul_vec(m, veil_cam);
    // Only the airlight's brightness is used: the veil added back is neutral.
    let light = color::mul_vec(m, [airlight[0], airlight[1], airlight[2]].map(f64::from));
    let weights = color::working_luma();
    let a = [(0..3).map(|i| weights[i] * light[i]).sum::<f64>(); 3];
    let scene: [f64; 3] = std::array::from_fn(|i| (veil[i] - a[i]) / t + a[i]);
    let to_display = color::working_to_display();
    let expected = tone_color(color::mul_vec(to_display, scene)).map(|v| v as f32);
    for channel in 0..3 {
        assert!((cleared[channel] - expected[channel]).abs() < 0.03, "cleared {cleared:?} != expected {expected:?}");
    }
    // And it is a real improvement: the veil over a black square is mostly gone.
    let veiled_only = tone_color(color::mul_vec(to_display, veil)).map(|v| v as f32);
    for channel in 0..3 {
        assert!((hazy[channel] - veiled_only[channel]).abs() < 0.02, "hazy {hazy:?} != {veiled_only:?}");
        assert!(
            cleared[channel] < hazy[channel] * 0.8,
            "dehaze must remove part of the veil: {cleared:?} vs {hazy:?}"
        );
    }
}

fn dehaze_omega() -> f32 {
    crate::engine::dehaze::OMEGA
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn negative_dehaze_adds_haze_by_mixing_toward_the_airlight() {
    let mut develop = Develop::new().unwrap();
    // A clear image: black squares in mid-gray borders, and a bright sky corner to give an airlight.
    develop
        .load(&frame(520, 520, |x, y, color| {
            if in_sky(x, y) {
                0.5 * HAZE[color as usize]
            } else if in_black_square(x, y) {
                0.02 * NEUTRAL[color as usize]
            } else {
                0.3 * NEUTRAL[color as usize]
            }
        }))
        .unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let base = dark_square_color(&develop, shot);
    let more = dark_square_color(&develop, Adjustments { dehaze: -1.0, ..shot });
    assert!(
        more.iter().zip(base).all(|(m, b)| *m > b + 0.05),
        "adding haze must lift the blacks: {more:?} vs {base:?}"
    );
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_does_nothing_when_no_airlight_exists() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(136, 136, |_, _, _| 0.0)).unwrap();
    assert_eq!(develop.airlight().unwrap()[3], 0.0, "a black image has no airlight");
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let view = |adjust| View { viewport: [16, 16], center: [64.0, 64.0], zoom: 1.0, adjust, overlay: None };
    assert_eq!(draw(&develop, &view(shot)), draw(&develop, &view(Adjustments { dehaze: 1.0, ..shot })));
    assert_eq!(draw(&develop, &view(shot)), draw(&develop, &view(Adjustments { dehaze: -1.0, ..shot })));
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn vibrance_moves_muted_colors_more_than_vivid_ones_and_leaves_grays() {
    let mut develop = Develop::new().unwrap();
    // A neutral patch has no chroma to move.
    for vibrance in [-1.0, 1.0] {
        let pixel =
            neutral_view(&mut develop, 0.3, |shot| Adjustments { vibrance, ..Adjustments::as_shot(Some(shot)) });
        for channel in pixel {
            assert!((channel - tone(0.3)).abs() < 4e-3, "vibrance {vibrance}: {pixel:?}");
        }
    }
    // Camera values near the neutral give a muted color; far from it, a vivid one.
    let spread = |develop: &mut Develop, tint: [f32; 3], vibrance: f32| {
        develop.load(&frame(32, 32, |_, _, c| NEUTRAL[c as usize] * 0.2 * tint[c as usize])).unwrap();
        let adjust = Adjustments { vibrance, ..Adjustments::as_shot(develop.as_shot_white()) };
        let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust, overlay: None };
        let p = draw(develop, &view)[8 * 16 + 8];
        p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])
    };
    let gain = |develop: &mut Develop, tint: [f32; 3]| spread(develop, tint, 1.0) / spread(develop, tint, 0.0);
    let (muted, vivid) = (gain(&mut develop, [1.25, 1.0, 0.9]), gain(&mut develop, [2.5, 0.7, 0.2]));
    eprintln!("vibrance gain: muted {muted} vivid {vivid}");
    assert!(muted > 1.4, "muted colors gain chroma: {muted}");
    assert!(vivid < muted - 0.2, "vivid colors gain less: {vivid} vs {muted}");
    // Negative vibrance mutes the muted color.
    let base = spread(&mut develop, [1.25, 1.0, 0.9], 0.0);
    assert!(spread(&mut develop, [1.25, 1.0, 0.9], -1.0) < base * 0.7);
}

/// A frame with no haze in it: a bright yellow corner, like an umbrella, which is what the airlight
/// estimate picks up, and neutral gray everywhere else.
#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_never_tints_a_gray_even_when_the_airlight_is_a_colored_object() {
    let mut develop = Develop::new().unwrap();
    let yellow = [1.6, 1.5, 0.7];
    develop
        .load(&frame(520, 520, |x, y, color| {
            let neutral = NEUTRAL[color as usize];
            if in_sky(x, y) {
                0.6 * neutral * yellow[color as usize]
            } else {
                0.25 * neutral
            }
        }))
        .unwrap();
    let airlight = develop.airlight().unwrap();
    // The estimate really is colored: after white balance its blue is far below its red.
    assert!(airlight[2] / NEUTRAL[2] < 0.5 * airlight[0] / NEUTRAL[0], "{airlight:?}");
    let shot = Adjustments::as_shot(develop.as_shot_white());
    for dehaze in [-1.0, -0.5, 0.5, 1.0] {
        let pixel = dark_square_color(&develop, Adjustments { dehaze, ..shot });
        let high = pixel.iter().cloned().fold(f32::MIN, f32::max);
        let low = pixel.iter().cloned().fold(f32::MAX, f32::min);
        assert!(high - low < 5e-3, "dehaze {dehaze} tinted a gray: {pixel:?}");
    }
}

/// A hard edge between a bright flat area and a dark one: a patch-based estimate takes the dark
/// side's minimum for bright pixels near the edge and leaves a halo along it. The refined estimate
/// follows the edge.
#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_leaves_no_halo_along_a_hard_edge() {
    let mut develop = Develop::new().unwrap();
    // Sky corner for the airlight; below it, bright on the left of x = 260 and dark on the right.
    develop
        .load(&frame(520, 520, |x, y, color| {
            let value = if in_sky(x, y) {
                0.8
            } else if x < 260 {
                0.5
            } else {
                0.15
            };
            value * NEUTRAL[color as usize]
        }))
        .unwrap();
    let adjust = Adjustments { dehaze: 0.8, ..Adjustments::as_shot(develop.as_shot_white()) };
    // A row well away from the sky: working x = sensor x - 4, so the edge is at working x = 256.
    let view = View { viewport: [512, 8], center: [256.0, 400.0], zoom: 1.0, adjust, overlay: None };
    let pixels = draw(&develop, &view);
    let at = |x: usize| pixels[4 * 512 + x][1];
    // Pixels a few texels from the edge match those far from it, on both sides.
    for (near, far) in [(250, 120), (230, 120), (262, 400), (282, 400)] {
        assert!(
            (at(near) - at(far)).abs() < 0.03,
            "halo at x = {near}: {} vs {} far from the edge",
            at(near),
            at(far)
        );
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_vignette_darkens_or_lightens_toward_the_frames_edges_and_leaves_its_center() {
    let mut develop = Develop::new().unwrap();
    // The developed frame is a few pixels smaller than the raw one: sample inside it.
    develop.load(&frame(96, 64, |_, _, color| NEUTRAL[color as usize] * 0.25)).unwrap();
    let shown = |vignette: f32| {
        let adjust = Adjustments { vignette, ..Adjustments::as_shot(develop.as_shot_white()) };
        let view = View { viewport: [96, 64], center: [48.0, 32.0], zoom: 1.0, adjust, overlay: None };
        let pixels = draw(&develop, &view);
        let green = |x: usize, y: usize| pixels[y * 96 + x][1];
        (green(44, 30), green(4, 4), green(80, 30))
    };
    let (center, corner, side) = shown(0.0);
    assert!(
        (corner - center).abs() < 0.01 && (side - center).abs() < 0.01,
        "a flat frame: {center} {corner} {side}"
    );
    let (dark_center, dark_corner, dark_side) = shown(-1.0);
    assert_eq!(dark_center, center, "the center is untouched");
    assert!(dark_corner < center * 0.4, "a corner darkens most: {dark_corner} vs {center}");
    assert!(dark_side < center && dark_side > dark_corner, "an edge's middle darkens less: {dark_side}");
    let (light_center, light_corner, _) = shown(1.0);
    assert_eq!(light_center, center);
    assert!(light_corner > center + 0.2, "a corner lightens: {light_corner} vs {center}");
}
