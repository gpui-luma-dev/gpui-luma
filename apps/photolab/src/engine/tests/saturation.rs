//! What the Saturation slider promises, as numbers: how much perceived color (CIELAB chroma) is left
//! at each setting, relative to the slider at zero. Change these targets to change its feel.
use super::{draw, frame};
use crate::engine::{
    adjust::Adjustments,
    gpu::{Develop, View},
};

/// (slider, least, most) of the color strength at zero.
const TARGETS: [(f32, f64, f64); 7] = [
    (-1.0, 0.0, 0.02),
    (-0.5, 0.60, 0.80),
    (-0.25, 0.80, 0.92),
    (0.0, 1.0, 1.0),
    (0.25, 1.12, 1.30),
    (0.5, 1.45, 1.80),
    (1.0, 2.30, 3.20),
];

/// Camera-RGB patches, muted enough that even a full boost stays inside the display.
const PATCHES: [[f32; 3]; 4] = [[0.045, 0.07, 0.035], [0.03, 0.08, 0.05], [0.035, 0.07, 0.055], [0.04, 0.08, 0.035]];

/// CIELAB chroma of a linear Display P3 color (D65).
fn chroma(rgb: [f32; 3]) -> f64 {
    let [r, g, b] = rgb.map(f64::from);
    let x = (0.486_570_9 * r + 0.265_667_7 * g + 0.198_217_3 * b) / 0.950_47;
    let y = 0.228_974_6 * r + 0.691_738_5 * g + 0.079_286_9 * b;
    let z = (0.045_113_4 * g + 1.043_944_4 * b) / 1.088_83;
    let f = |t: f64| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (a, b) = (500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z)));
    a.hypot(b)
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn saturation_meets_its_targets() {
    let mut develop = Develop::new().unwrap();
    let mut strength = [0.0; TARGETS.len()];
    for patch in PATCHES {
        develop.load(&frame(32, 32, |_, _, color| patch[color as usize])).unwrap();
        let shot = develop.as_shot_white().unwrap();
        for (total, (saturation, ..)) in strength.iter_mut().zip(TARGETS) {
            let adjust = Adjustments { saturation, ..Adjustments::as_shot(Some(shot)) };
            let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust, overlay: None };
            *total += chroma(draw(&develop, &view)[8 * 16 + 8]);
        }
    }
    let at_zero = strength[TARGETS.iter().position(|t| t.0 == 0.0).unwrap()];
    let relative = strength.map(|s| s / at_zero);
    eprintln!("color strength at {:?}: {relative:.2?}", TARGETS.map(|t| t.0));
    for (value, (saturation, least, most)) in relative.iter().zip(TARGETS) {
        assert!(
            (least - 1e-6..=most + 1e-6).contains(value),
            "saturation {saturation}: {value:.2} not in {least}..{most}"
        );
    }
}
