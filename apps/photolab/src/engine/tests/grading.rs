//! Color grading.
use super::*;

/// The displayed neutral patch of this scene value under a grade.
fn graded(develop: &mut Develop, scene: f32, grading: Grading) -> [f32; 3] {
    neutral_view(develop, scene, |shot| Adjustments { grading, ..Adjustments::as_shot(Some(shot)) })
}

fn display_luminance(color: [f32; 3]) -> f32 {
    let weights = color::display_luma();
    (0..3).map(|i| weights[i] as f32 * color[i]).sum()
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn grading_tints_its_own_range_at_constant_brightness() {
    let mut develop = Develop::new().unwrap();
    let blue = Tint { hue: 240.0, saturation: 1.0, luminance: 0.0 };
    let shadows = Grading { shadows: blue, ..Grading::default() };
    // Deep shadow, midtone and bright, in the working space.
    let [dark, middle, bright] = [0.008_f32, 0.09, 2.0];
    for scene in [dark, middle, bright] {
        let plain = graded(&mut develop, scene, Grading::default());
        let tinted = graded(&mut develop, scene, shadows);
        // Brightness holds, whatever the hue.
        let (a, b) = (display_luminance(plain), display_luminance(tinted));
        assert!((a - b).abs() < 1e-3 + 0.02 * a, "scene {scene}: luminance {a} became {b}");
        let lean = tinted[2] - tinted[0];
        if scene == dark {
            assert!(lean > 0.2 * a, "the shadows turn blue: {tinted:?}");
        } else {
            assert!(lean.abs() < 5e-3, "scene {scene} is not shadow and stays gray: {tinted:?}");
        }
    }
    // The highlights wheel reaches only the bright patch.
    let highlights = Grading { highlights: blue, ..Grading::default() };
    let shown = graded(&mut develop, bright, highlights);
    assert!(shown[2] > shown[0] + 0.05, "{shown:?}");
    let shown = graded(&mut develop, dark, highlights);
    assert!((shown[2] - shown[0]).abs() < 2e-3, "{shown:?}");
    // Black stays black under any tint.
    let black = graded(&mut develop, 0.0, shadows);
    assert!(black.iter().all(|&c| c == 0.0), "{black:?}");
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn grading_luminance_and_balance_move_the_right_tones() {
    let mut develop = Develop::new().unwrap();
    let up = Tint { luminance: 1.0, ..Tint::default() };
    let shadows = Grading { shadows: up, ..Grading::default() };
    let dark = 0.008_f32;
    let expected = tone(dark * crate::engine::grading::LUMINANCE_STOPS.exp2());
    let shown = graded(&mut develop, dark, shadows);
    assert!((shown[1] - expected).abs() < 1e-3 + 0.02 * expected, "{shown:?} != {expected}");
    // Bright tones are not shadows.
    let bright = graded(&mut develop, 2.0, shadows);
    assert!((bright[1] - tone(2.0)).abs() < 4e-3, "{bright:?}");
    // Balance toward the shadows (negative) raises the shadow range up into the midtones.
    let middle = 0.18_f32;
    let before = graded(&mut develop, middle, shadows)[1];
    let after = graded(&mut develop, middle, Grading { balance: -1.0, ..shadows })[1];
    assert!(after > before + 0.02, "{after} vs {before}");
}

#[test]
fn no_grading_luminance_inverts_the_tone_order() {
    let smooth = |a: f64, b: f64, x: f64| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let stops = f64::from(crate::engine::grading::LUMINANCE_STOPS);
    for blending in [0.0, 0.5, 1.0] {
        let (low, high, width) = Grading { blending, ..Grading::default() }.ranges();
        let (low, high, width) = (f64::from(low), f64::from(high), f64::from(width));
        for corner in 0..27 {
            let amount = |k: u32| (f64::from(corner / 3u32.pow(k) % 3) - 1.0) * stops;
            let mut last = f64::MIN;
            for i in 0..=2000 {
                let s = -8.0 + f64::from(i) * 0.008;
                let shadows = 1.0 - smooth(low - width / 2.0, low + width / 2.0, s);
                let highlights = smooth(high - width / 2.0, high + width / 2.0, s);
                let midtones = (1.0 - shadows - highlights).max(0.0);
                let out = s + shadows * amount(0) + midtones * amount(1) + highlights * amount(2);
                assert!(out >= last - 1e-9, "blending {blending} corner {corner} inverts near {s}");
                last = out;
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_global_grade_reaches_every_tone_and_adds_to_the_ranges() {
    let mut develop = Develop::new().unwrap();
    let blue = Tint { hue: 240.0, saturation: 1.0, luminance: 0.0 };
    let global = Grading { global: blue, ..Grading::default() };
    for scene in [0.008_f32, 0.09, 2.0] {
        let plain = graded(&mut develop, scene, Grading::default());
        let tinted = graded(&mut develop, scene, global);
        let (a, b) = (display_luminance(plain), display_luminance(tinted));
        assert!((a - b).abs() < 1e-3 + 0.02 * a, "scene {scene}: luminance {a} became {b}");
        assert!(tinted[2] - tinted[0] > 0.1 * a, "scene {scene} turns blue: {tinted:?}");
    }
    // Global luminance moves every tone by the same number of stops, on top of a range's own.
    let up = Tint { luminance: 1.0, ..Tint::default() };
    let both = Grading { global: up, shadows: up, ..Grading::default() };
    let stops = crate::engine::grading::LUMINANCE_STOPS;
    let dark = graded(&mut develop, 0.008, both)[1];
    assert!((dark - tone(0.008 * (2.0 * stops).exp2())).abs() < 1e-3, "{dark}");
    let bright = graded(&mut develop, 2.0, both)[1];
    assert!((bright - tone(2.0 * stops.exp2())).abs() < 4e-3, "{bright}");
}
