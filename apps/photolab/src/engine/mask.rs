//! Color targets: parts of the photo picked by their hue, each with its own tone and color edits.
//!
//! A target takes the pixels whose hue lies within its tolerance and whose lightness lies within its
//! gate, softened at both edges by its feather. Both are measured as the eye sees them: in Oklab, on
//! the displayed color the global edits give (before grading and the black and white points). Grays
//! have no hue, so they never belong to a target. The shader's `target_mask` is stated here as
//! `ColorTarget::weight`, and its `mask_lab` as `oklab_from_display` after the base curve: the tests'
//! statement of what the GPU does.

use super::adjust::{TEMPERATURE_RANGE, TINT_RANGE, WhiteBalance};
use super::color::{self, Matrix};
use super::grading::Tint;
use xgpui_color::{RgbDefinition, RgbSpace};

/// How many color targets a photo can have, besides the full frame.
pub const MAX_TARGETS: usize = 4;
/// The key light's slot in the view uniform, after the color targets'.
pub const KEY_LIGHT_SLOT: usize = MAX_TARGETS;
/// The key light's edits are full within this fraction of its radius and fade out to its edge.
pub const KEY_LIGHT_FULL: f32 = 0.5;
/// How far the key light's white balance shifts from the photo's, in kelvin.
pub const KEY_TEMPERATURE_RANGE: (f32, f32) = (-3000.0, 3000.0);

/// A white balance shifted from the photo's, held in the ranges and pulled to a white some light has.
fn shifted_white(photo: WhiteBalance, temperature: f32, tint: f32) -> WhiteBalance {
    WhiteBalance {
        temperature: (photo.temperature + temperature).clamp(TEMPERATURE_RANGE.0, TEMPERATURE_RANGE.1),
        tint: (photo.tint + tint).clamp(TINT_RANGE.0, TINT_RANGE.1),
    }
    .limited()
}

/// A radial local adjustment: its edits apply within a circle on the photo, full in its inner half and
/// fading out to its edge, and its vignette darkens or lightens what lies outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyLight {
    /// The circle's center, as fractions of the shown photo's width and height.
    pub center: [f32; 2],
    /// Its radius, as a fraction of the shown photo's shorter side.
    pub radius: f32,
    pub exposure: f32,
    /// The white balance within, as a shift from the photo's, in kelvin.
    pub temperature: f32,
    pub contrast: f32,
    pub clarity: f32,
    pub saturation: f32,
    /// -1..1: darken (below 0) or lighten what lies outside the circle.
    pub vignette: f32,
}

impl Default for KeyLight {
    fn default() -> Self {
        Self {
            center: [0.62, 0.34],
            radius: 0.18,
            exposure: 0.0,
            temperature: 0.0,
            contrast: 0.0,
            clarity: 0.0,
            saturation: 0.0,
            vignette: 0.0,
        }
    }
}

impl KeyLight {
    /// Whether it changes nothing, wherever it sits.
    pub fn is_neutral(&self) -> bool {
        [self.exposure, self.temperature, self.contrast, self.clarity, self.saturation, self.vignette]
            .iter()
            .all(|value| *value == 0.0)
    }

    /// The white balance within it, on a photo balanced for `photo`.
    pub fn white(self, photo: WhiteBalance) -> WhiteBalance {
        shifted_white(photo, self.temperature, 0.0)
    }
}
/// Hue tolerance, in degrees each side of the target's hue.
pub const TOLERANCE_RANGE: (f32, f32) = (2.0, 90.0);
pub const DEFAULT_TOLERANCE: f32 = 18.0;
/// The lightness gate, in Oklab lightness (0 black, 1 white).
pub const DEFAULT_LIGHTNESS: (f32, f32) = (0.15, 0.85);
/// 0..1: how soft the hue and lightness edges are.
pub const DEFAULT_FEATHER: f32 = 0.32;
/// Below this Oklab chroma a color is gray and belongs to no target; from twice it, wholly to its hue.
pub const GRAY_CHROMA: f32 = 0.02;
/// How far a lightness edge softens each way at full feather.
pub const LIGHTNESS_FEATHER: f32 = 0.15;
/// The narrowest an edge gets, so a feather of 0 is a hard edge, not a division by zero.
const HARDEST_EDGE: f32 = 1e-4;

/// One color target: what it selects, and what it does there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorTarget {
    /// Oklch hue in degrees, 0..360.
    pub hue: f32,
    /// Degrees each side of `hue` the target takes; the edge is halfway through the feather.
    pub tolerance: f32,
    /// The Oklab lightness range the target takes, low then high.
    pub lightness: (f32, f32),
    pub feather: f32,
    /// 0..1: how much of the target's edits apply.
    pub strength: f32,
    /// Its edits, on the same scales as the global ones of the same name.
    pub exposure: f32,
    pub contrast: f32,
    pub vibrance: f32,
    pub saturation: f32,
    pub texture: f32,
    pub clarity: f32,
    pub dehaze: f32,
    /// The colour wheel's tint and LUM, on the target alone.
    pub grade: Tint,
    /// The target's white balance, as a shift from the photo's: kelvin and tint steps.
    pub temperature: f32,
    pub tint: f32,
}

impl ColorTarget {
    /// A target centered on `hue`, with the default tolerance, gate and feather, at full strength and
    /// with no edits yet.
    pub fn new(hue: f32) -> Self {
        Self {
            hue: hue.rem_euclid(360.0),
            tolerance: DEFAULT_TOLERANCE,
            lightness: DEFAULT_LIGHTNESS,
            feather: DEFAULT_FEATHER,
            strength: 1.0,
            exposure: 0.0,
            contrast: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            grade: Tint::default(),
            temperature: 0.0,
            tint: 0.0,
        }
    }

    /// The white balance the target is shown with, on a photo balanced for `photo`: its shift held in
    /// the ranges and pulled to a white some light has.
    pub fn white(self, photo: WhiteBalance) -> WhiteBalance {
        shifted_white(photo, self.temperature, self.tint)
    }

    /// The half widths of the soft hue and lightness edges.
    pub fn edges(self) -> (f32, f32) {
        let feather = self.feather.clamp(0.0, 1.0);
        ((self.tolerance * feather).max(HARDEST_EDGE), (LIGHTNESS_FEATHER * feather).max(HARDEST_EDGE))
    }

    #[cfg(test)]
    /// How much an Oklab color belongs to this target, 0..1, before its strength.
    pub fn weight(self, lab: [f32; 3]) -> f32 {
        let [lightness, a, b] = lab;
        let colorful = smooth_between(GRAY_CHROMA, 2.0 * GRAY_CHROMA, a.hypot(b));
        if colorful == 0.0 {
            return 0.0;
        }
        let (hue_edge, lightness_edge) = self.edges();
        let by_hue = 1.0 - fade_in(self.tolerance, hue_edge, hue_distance(hue_of(a, b), self.hue));
        let (low, high) = self.lightness;
        let by_lightness = fade_in(low, lightness_edge, lightness) * (1.0 - fade_in(high, lightness_edge, lightness));
        colorful * by_hue * by_lightness
    }

    /// The name of its hue, as a chip shows it.
    pub fn name(self) -> &'static str {
        hue_family(self.hue).0
    }

    /// The Radix color scale nearest its hue, for its swatch.
    pub fn scale(self) -> &'static str {
        hue_family(self.hue).1
    }
}

#[cfg(test)]
/// A smooth step from 0 at `a` to 1 at `b`, as the shader's `smooth_between`.
fn smooth_between(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
/// 0 below `edge - half` to 1 above `edge + half`.
fn fade_in(edge: f32, half: f32, x: f32) -> f32 {
    smooth_between(edge - half, edge + half, x)
}

#[cfg(test)]
/// The Oklch hue of Oklab `a`, `b`, in degrees 0..360.
pub fn hue_of(a: f32, b: f32) -> f32 {
    b.atan2(a).to_degrees().rem_euclid(360.0)
}

#[cfg(test)]
/// How far apart two hues are around the wheel, 0..180 degrees.
pub fn hue_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs().rem_euclid(360.0);
    d.min(360.0 - d)
}

/// A hue's everyday name and the Radix scale that looks it, by where the sRGB primaries and
/// secondaries fall on the Oklch wheel: red 29, orange 56, yellow 110, green 142, cyan 195, blue 264,
/// purple 293 and magenta 328.
fn hue_family(hue: f32) -> (&'static str, &'static str) {
    const FAMILIES: [(f32, &str, &str); 8] = [
        (40.0, "Red", "red"),
        (75.0, "Orange", "orange"),
        (120.0, "Yellow", "yellow"),
        (170.0, "Green", "green"),
        (220.0, "Cyan", "cyan"),
        (280.0, "Blue", "blue"),
        (312.0, "Purple", "purple"),
        (345.0, "Magenta", "pink"),
    ];
    let hue = hue.rem_euclid(360.0);
    FAMILIES
        .iter()
        .find(|(end, ..)| hue < *end)
        .map_or(("Red", "red"), |(_, name, scale)| (*name, *scale))
}

#[cfg(test)]
/// Oklab's M2: the cube roots of LMS to lightness, a and b.
pub const LMS_TO_OKLAB: [[f32; 3]; 3] = [
    [0.210_454_26, 0.793_617_8, -0.004_072_047],
    [1.977_998_5, -2.428_592_2, 0.450_593_7],
    [0.025_904_037, 0.782_771_77, -0.808_675_77],
];

/// Oklab's M1 on XYZ (D65): XYZ to LMS.
const XYZ_TO_LMS: Matrix = [
    [0.818_933_010_1, 0.361_866_742_4, -0.128_859_713_7],
    [0.032_984_543_6, 0.929_311_871_5, 0.036_145_638_7],
    [0.048_200_301_8, 0.264_366_269_1, 0.633_851_707_0],
];

/// Linear Display P3, the displayed color, to Oklab's LMS.
pub fn display_to_lms() -> Matrix {
    color::mul(XYZ_TO_LMS, RgbDefinition::linear_space(RgbSpace::DisplayP3).linear_to_xyz_d65_matrix())
}

#[cfg(test)]
/// A displayed color (linear Display P3) in Oklab: lightness, a, b.
pub fn oklab_from_display(rgb: [f32; 3]) -> [f32; 3] {
    let lms = color::mul_vec(display_to_lms(), rgb.map(f64::from)).map(|x| (x as f32).cbrt());
    LMS_TO_OKLAB.map(|row| row[0] * lms[0] + row[1] * lms[1] + row[2] * lms[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_srgb_primaries_land_where_oklab_puts_them() {
        // (linear sRGB, Oklab), from Björn Ottosson's Oklab reference values.
        let cases = [
            ([1.0, 1.0, 1.0], [1.0, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.627_96, 0.224_86, 0.125_85]),
            ([0.0, 1.0, 0.0], [0.866_44, -0.233_89, 0.179_50]),
            ([0.0, 0.0, 1.0], [0.452_01, -0.032_46, -0.311_53]),
        ];
        let srgb_to_display = RgbDefinition::linear_space(RgbSpace::Srgb)
            .linear_to_linear_matrix(&RgbDefinition::linear_space(RgbSpace::DisplayP3));
        for (srgb, expected) in cases {
            let display = color::mul_vec(srgb_to_display, srgb).map(|x| x as f32);
            let lab = oklab_from_display(display);
            for i in 0..3 {
                assert!((lab[i] - expected[i]).abs() < 2e-3, "{srgb:?}: {lab:?}, not {expected:?}");
            }
        }
    }

    /// An Oklab color from lightness, chroma and hue.
    fn lch(lightness: f32, chroma: f32, hue: f32) -> [f32; 3] {
        let (sin, cos) = hue.to_radians().sin_cos();
        [lightness, chroma * cos, chroma * sin]
    }

    #[test]
    fn a_target_takes_its_hue_wraps_around_red_and_fades_at_its_edges() {
        let near_red = ColorTarget::new(355.0);
        let hard = ColorTarget { feather: 0.0, ..ColorTarget::new(100.0) };
        // (target, color, weight)
        let cases = [
            // Across 0: 355 and 5 are 10 apart, inside the 18 degree tolerance.
            (near_red, lch(0.6, 0.2, 5.0), 1.0),
            (near_red, lch(0.6, 0.2, 345.0), 1.0),
            // At the tolerance the weight is a half; past the feather, none.
            (near_red, lch(0.6, 0.2, 355.0 + DEFAULT_TOLERANCE), 0.5),
            (near_red, lch(0.6, 0.2, 40.0), 0.0),
            (near_red, lch(0.6, 0.2, 180.0), 0.0),
            // No feather: a hard edge at the tolerance.
            (hard, lch(0.6, 0.2, 117.9), 1.0),
            (hard, lch(0.6, 0.2, 118.1), 0.0),
        ];
        for (target, color, weight) in cases {
            let got = target.weight(color);
            assert!((got - weight).abs() < 1e-3, "{target:?} at {color:?}: {got}, not {weight}");
        }
    }

    #[test]
    fn the_lightness_gate_and_gray_bound_a_target() {
        let target = ColorTarget::new(30.0);
        let (_, edge) = target.edges();
        let (low, high) = DEFAULT_LIGHTNESS;
        // (lightness, chroma, weight)
        let cases = [
            (0.5, 0.2, 1.0),
            (low, 0.2, 0.5),
            (high, 0.2, 0.5),
            (low - edge, 0.2, 0.0),
            (high + edge, 0.2, 0.0),
            (low + edge, 0.2, 1.0),
            // Grays have no hue: none of a gray, all of a color from twice the gray chroma.
            (0.5, 0.0, 0.0),
            (0.5, GRAY_CHROMA, 0.0),
            (0.5, 1.5 * GRAY_CHROMA, 0.5),
            (0.5, 2.0 * GRAY_CHROMA, 1.0),
        ];
        for (lightness, chroma, weight) in cases {
            let got = target.weight(lch(lightness, chroma, 30.0));
            assert!((got - weight).abs() < 1e-3, "lightness {lightness}, chroma {chroma}: {got}, not {weight}");
        }
    }

    #[test]
    fn a_target_is_named_for_its_hue() {
        let cases = [
            (29.0, "Red", "red"),
            (350.0, "Red", "red"),
            (56.0, "Orange", "orange"),
            (110.0, "Yellow", "yellow"),
            (142.0, "Green", "green"),
            (195.0, "Cyan", "cyan"),
            (264.0, "Blue", "blue"),
            (293.0, "Purple", "purple"),
            (328.0, "Magenta", "pink"),
        ];
        for (hue, name, scale) in cases {
            let target = ColorTarget::new(hue);
            assert_eq!((target.name(), target.scale()), (name, scale), "hue {hue}");
        }
    }
}
