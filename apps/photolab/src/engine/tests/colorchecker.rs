//! Color accuracy on the 24 patches of a ColorChecker Classic.
//!
//! Each patch's published sRGB color is turned back into the camera values that would record it, run
//! through the pipeline at its defaults, and compared with the published color again. This measures
//! the pipeline: the matrices, the demosaic and above all what the base curve does to color. It does
//! not measure how well the camera's matrix fits the real sensor; that needs a photo of a chart.
//!
//! The displayed differences are recorded in `colorchecker_baseline.txt`. A change that moves them
//! fails here; after checking that the new numbers are wanted, record them with
//! `PHOTOLAB_UPDATE_BASELINE=1 cargo test -p luma-photolab colorchecker`.
use super::*;

/// Name and sRGB (8-bit, D65) value, as widely published for the ColorChecker Classic.
const PATCHES: [(&str, [u8; 3]); 24] = [
    ("dark skin", [115, 82, 68]),
    ("light skin", [194, 150, 130]),
    ("blue sky", [98, 122, 157]),
    ("foliage", [87, 108, 67]),
    ("blue flower", [133, 128, 177]),
    ("bluish green", [103, 189, 170]),
    ("orange", [214, 126, 44]),
    ("purplish blue", [80, 91, 166]),
    ("moderate red", [193, 90, 99]),
    ("purple", [94, 60, 108]),
    ("yellow green", [157, 188, 64]),
    ("orange yellow", [224, 163, 46]),
    ("blue", [56, 61, 150]),
    ("green", [70, 148, 73]),
    ("red", [175, 54, 60]),
    ("yellow", [231, 199, 31]),
    ("magenta", [187, 86, 149]),
    ("cyan", [8, 133, 161]),
    ("white", [243, 243, 242]),
    ("neutral 8", [200, 200, 200]),
    ("neutral 6.5", [160, 160, 160]),
    ("neutral 5", [122, 122, 121]),
    ("neutral 3.5", [85, 85, 85]),
    ("black", [52, 52, 52]),
];

const BASELINE: &str = include_str!("colorchecker_baseline.txt");
/// The sample camera of the test frames (see `frame`).
const XYZ_TO_CAM: color::Matrix = [[0.6869, -0.1996, -0.0548], [-0.445, 1.1611, 0.2411], [-0.1223, 0.2018, 0.5204]];
const AS_SHOT: [f64; 3] = [0.4553134727, 1.0, 0.5553145336];

fn matrix(space: xgpui_color::RgbSpace) -> color::Matrix {
    xgpui_color::RgbDefinition::linear_space(space).linear_to_xyz_d65_matrix()
}

fn reference_linear_srgb(patch: [u8; 3]) -> [f64; 3] {
    patch.map(|v| {
        let c = f64::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// The camera values that record a patch: the pipeline's camera-to-working transform, inverted.
fn camera_values(patch: [u8; 3]) -> [f64; 3] {
    let srgb_to_working =
        color::mul(color::invert(matrix(xgpui_color::RgbSpace::Rec2020)).unwrap(), matrix(xgpui_color::RgbSpace::Srgb));
    let working = color::mul_vec(srgb_to_working, reference_linear_srgb(patch));
    let to_camera = color::invert(color::camera_to_working(XYZ_TO_CAM, AS_SHOT).unwrap()).unwrap();
    color::mul_vec(to_camera, working)
}

/// CIELAB (D65) of a linear RGB color in a space.
fn lab(rgb: [f64; 3], space: xgpui_color::RgbSpace) -> [f64; 3] {
    let xyz = color::mul_vec(matrix(space), rgb);
    let white = color::mul_vec(matrix(space), [1.0; 3]);
    let f = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let [x, y, z] = std::array::from_fn(|i| f(xyz[i] / white[i]));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// The CIEDE2000 color difference.
fn delta_e_2000(a: [f64; 3], b: [f64; 3]) -> f64 {
    let chroma = |a: f64, b: f64| a.hypot(b);
    let mean_c = (chroma(a[1], a[2]) + chroma(b[1], b[2])) / 2.0;
    let g = 0.5 * (1.0 - (mean_c.powi(7) / (mean_c.powi(7) + 25f64.powi(7))).sqrt());
    let (a1, a2) = ((1.0 + g) * a[1], (1.0 + g) * b[1]);
    let (c1, c2) = (chroma(a1, a[2]), chroma(a2, b[2]));
    let hue = |a: f64, b: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        }
    };
    let (h1, h2) = (hue(a1, a[2]), hue(a2, b[2]));
    let dh = if c1 * c2 == 0.0 {
        0.0
    } else if (h2 - h1).abs() <= 180.0 {
        h2 - h1
    } else if h2 <= h1 {
        h2 - h1 + 360.0
    } else {
        h2 - h1 - 360.0
    };
    let dl = b[0] - a[0];
    let dc = c2 - c1;
    let dh = 2.0 * (c1 * c2).sqrt() * (dh / 2.0).to_radians().sin();
    let mean_l = (a[0] + b[0]) / 2.0;
    let mean_c = (c1 + c2) / 2.0;
    let mean_h = if c1 * c2 == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else if h1 + h2 < 360.0 {
        (h1 + h2 + 360.0) / 2.0
    } else {
        (h1 + h2 - 360.0) / 2.0
    };
    let cos = |degrees: f64| degrees.to_radians().cos();
    let t = 1.0 - 0.17 * cos(mean_h - 30.0) + 0.24 * cos(2.0 * mean_h) + 0.32 * cos(3.0 * mean_h + 6.0)
        - 0.20 * cos(4.0 * mean_h - 63.0);
    let dtheta = 30.0 * (-((mean_h - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (mean_c.powi(7) / (mean_c.powi(7) + 25f64.powi(7))).sqrt();
    let sl = 1.0 + 0.015 * (mean_l - 50.0).powi(2) / (20.0 + (mean_l - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * mean_c;
    let sh = 1.0 + 0.015 * mean_c * t;
    let rt = -(2.0 * dtheta).to_radians().sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dh / sh).powi(2) + rt * (dc / sc) * (dh / sh)).sqrt()
}

/// The signed hue change in degrees, for patches colored enough to have a hue.
fn hue_shift(reference: [f64; 3], shown: [f64; 3]) -> Option<f64> {
    (reference[1].hypot(reference[2]) > 10.0).then(|| {
        let d = shown[2].atan2(shown[1]).to_degrees() - reference[2].atan2(reference[1]).to_degrees();
        (d + 540.0).rem_euclid(360.0) - 180.0
    })
}

/// What the pipeline shows for a patch at its defaults (linear Display P3): the CPU statement.
fn displayed(patch: [u8; 3]) -> [f64; 3] {
    let working = color::mul_vec(color::camera_to_working(XYZ_TO_CAM, AS_SHOT).unwrap(), camera_values(patch));
    color::mul_vec(color::working_to_display(), working).map(|v| f64::from(tone(v as f32)))
}

fn report() -> String {
    let mut out = String::from("# patch | dE2000 | lightness change | chroma change | hue shift (degrees)\n");
    let mut total = 0.0;
    for (name, patch) in PATCHES {
        let reference = lab(reference_linear_srgb(patch), xgpui_color::RgbSpace::Srgb);
        let shown = lab(displayed(patch), xgpui_color::RgbSpace::DisplayP3);
        let difference = delta_e_2000(reference, shown);
        total += difference;
        let chroma = shown[1].hypot(shown[2]) - reference[1].hypot(reference[2]);
        let hue = hue_shift(reference, shown).map_or("-".into(), |d| format!("{d:+.1}"));
        out.push_str(&format!("{name} | {difference:.1} | {:+.1} | {chroma:+.1} | {hue}\n", shown[0] - reference[0]));
    }
    out.push_str(&format!("mean | {:.1}\n", total / 24.0));
    out
}

#[test]
fn delta_e_2000_matches_published_test_pairs() {
    // From the CIEDE2000 test data of Sharma, Wu and Dalal (2005).
    for (a, b, expected) in [
        ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
        ([50.0, -1.3802, -84.2814], [50.0, 0.0, -82.7485], 1.0000),
        ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
        ([50.0, 2.5, 0.0], [50.0, 0.0, -2.5], 4.3065),
    ] {
        assert!((delta_e_2000(a, b) - expected).abs() < 1e-4, "{a:?} {b:?}: {}", delta_e_2000(a, b));
    }
}

#[test]
fn colorchecker_differences_match_the_recorded_baseline() {
    let now = report();
    if std::env::var_os("PHOTOLAB_UPDATE_BASELINE").is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/engine/tests/colorchecker_baseline.txt");
        std::fs::write(path, &now).unwrap();
        return;
    }
    let rows = |text: &str| -> Vec<Vec<String>> {
        text.lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split(" | ").map(str::to_string).collect())
            .collect()
    };
    let (recorded, current) = (rows(BASELINE), rows(&now));
    assert_eq!(recorded.len(), current.len(), "the baseline has a different set of patches:\n{now}");
    for (was, is) in recorded.iter().zip(&current) {
        assert_eq!(was[0], is[0]);
        for (a, b) in was[1..].iter().zip(&is[1..]) {
            match (a.parse::<f64>(), b.parse::<f64>()) {
                (Ok(a), Ok(b)) => assert!((a - b).abs() <= 0.3, "{}: recorded {a}, now {b}\n{now}", was[0]),
                _ => assert_eq!(a, b, "{}", was[0]),
            }
        }
    }
}

/// A 6 x 4 chart of the patches, each 32 px, as the camera would record it.
fn chart() -> RawFrame {
    let values: Vec<[f64; 3]> = PATCHES.iter().map(|(_, patch)| camera_values(*patch)).collect();
    frame(6 * 32 + 8, 4 * 32 + 8, |x, y, channel| {
        let (column, row) = ((x.saturating_sub(4) / 32).min(5), (y.saturating_sub(4) / 32).min(3));
        values[(row * 6 + column) as usize][channel as usize] as f32
    })
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_gpu_shows_each_patch_as_the_cpu_statement_says() {
    let mut develop = Develop::new().unwrap();
    develop.load(&chart()).unwrap();
    // The scene-referred values survive the demosaic: camera RGB at each patch's center.
    let (width, _, camera) = readback(&develop);
    let adjust = Adjustments::as_shot(develop.as_shot_white());
    let view = View { viewport: [192, 128], center: [96.0, 64.0], zoom: 1.0, adjust };
    let shown = draw(&develop, &view);
    for (index, (name, patch)) in PATCHES.iter().enumerate() {
        let (x, y) = (index % 6 * 32 + 16, index / 6 * 32 + 16);
        let recorded = camera[y * width as usize + x];
        for (value, expected) in recorded.iter().zip(camera_values(*patch)) {
            assert!((f64::from(*value) - expected).abs() < 2e-3, "{name} camera values: {recorded:?}");
        }
        let expected = displayed(*patch);
        for (value, expected) in shown[y * 192 + x].iter().zip(expected) {
            assert!((f64::from(*value) - expected).abs() < 4e-3, "{name}: {:?} != {expected}", shown[y * 192 + x]);
        }
    }
}
