//! The user's develop adjustments: plain data the display pass reads.
//!
//! Every mapping from a slider to a shader value is spelled out here, in one place. The ranges and
//! scales are this app's own choices, not a published convention.

use xgpui_color::cct::Cct;

use super::denoise::Strength;
use super::geometry::Geometry;
use super::grading::Grading;
use super::mask::{ColorTarget, KeyLight, MAX_TARGETS};

/// Duv per unit of tint. Tint 150 is Duv 0.03, inside the locus code's +-0.05 limit. Like the
/// temperature, the tint is the illuminant the image is balanced for, so a greener illuminant
/// (above the Planckian locus, positive Duv) makes the image more magenta: positive tint is magenta.
pub const DUV_PER_TINT: f64 = 0.0002;
pub const TEMPERATURE_RANGE: (f32, f32) = (2000.0, 12000.0);
pub const TINT_RANGE: (f32, f32) = (-150.0, 150.0);
pub const EXPOSURE_RANGE: (f32, f32) = (-5.0, 5.0);
pub const CONTRAST_RANGE: (f32, f32) = (-1.0, 1.0);
pub const SATURATION_RANGE: (f32, f32) = (-1.0, 1.0);
/// How far a full Blacks or Whites slider moves its point, in displayed (encoded) value: 0.12 is
/// about 30 of 255 levels, and 0.15 about 38.
pub const BLACK_POINT_SPAN: f32 = 0.12;
pub const WHITE_POINT_SPAN: f32 = 0.15;
/// The tone zones, texture and clarity all run -1..1.
pub const UNIT_RANGE: (f32, f32) = (-1.0, 1.0);

/// Color noise reduction applied to every opened file, as raw converters do.
pub const DEFAULT_COLOR_NOISE_REDUCTION: f32 = 0.25;

/// A white balance as the user sees it: the scene illuminant's color temperature (K) and tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhiteBalance {
    pub temperature: f32,
    pub tint: f32,
}

impl WhiteBalance {
    pub fn duv(self) -> f64 {
        f64::from(self.tint) * DUV_PER_TINT
    }

    /// Whether this is a white the engine can balance for. Not every pair in the ranges is: warm
    /// whites with a strong positive tint lie outside the spectral locus, so no light has that color.
    pub fn is_real(self) -> bool {
        Cct::new(f64::from(self.temperature), f64::from(self.tint) * DUV_PER_TINT)
            .and_then(Cct::white_point)
            .is_ok()
    }

    /// The nearest white the engine can balance for: the same temperature, with the tint pulled
    /// toward neutral to the last whole step that is still a real white. Neutral lies on the
    /// Planckian locus, so it always is at a supported temperature.
    pub fn limited(self) -> Self {
        let neutral = Self { tint: 0.0, ..self };
        if self.is_real() || !neutral.is_real() {
            return self;
        }
        let (mut real, mut unreal) = (0.0_f32, self.tint);
        while (unreal - real).abs() > 0.5 {
            let middle = (real + unreal) / 2.0;
            if (Self { tint: middle, ..self }).is_real() {
                real = middle;
            } else {
                unreal = middle;
            }
        }
        // Then the whole steps: out from the bisection's real point while the next one is still real.
        let step = self.tint.signum();
        let mut tint = real.trunc();
        while (Self { tint: tint + step, ..self }).is_real() {
            tint += step;
        }
        Self { tint, ..self }
    }
}

/// The rendering the sliders start from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// The base curve alone.
    #[default]
    Standard,
    /// Deeper shadows and brighter highlights.
    HighContrast,
}

impl Profile {
    /// The extra curve on the base curve's sRGB-encoded result `e`: a gamma, then an S curve
    /// `x^c / (x^c + (1 - x)^c)`. Returns (gamma, c); (1, 1) leaves the image alone.
    ///
    /// High contrast was fitted to the embedded camera JPEGs of three raw files (two Leica Q3 43,
    /// one Nikon Z 8) by their luminance.
    pub fn curve(self) -> [f32; 2] {
        match self {
            Self::Standard => [1.0, 1.0],
            Self::HighContrast => [0.95, 1.275],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjustments {
    pub profile: Profile,
    /// Crop, straighten angle, quarter turns and mirroring.
    pub geometry: Geometry,
    /// Stops: the linear gain is 2^exposure.
    pub exposure: f32,
    /// -1..1; the scene-referred power around mid gray is 1 + contrast / 2.
    pub contrast: f32,
    /// -1..1; see `saturation_gain`. -1 is monochrome and 1 is 2.8 times the chroma.
    pub saturation: f32,
    /// -1..1: a chroma gain that favors muted colors and leaves fully saturated ones alone.
    pub vibrance: f32,
    /// Shadows and highlights, each -1..1: a gain of up to 1.3 stops on the lower and the upper scene
    /// tones. Neither touches mid gray.
    pub shadows: f32,
    pub highlights: f32,
    /// The black and white points, each -1..1: where pure black and pure white land on the displayed
    /// image. Positive blacks lift the blacks; positive whites push the top to clip.
    pub blacks: f32,
    pub whites: f32,
    /// Local contrast, each -1..1: texture on 1 to 4 pixel detail, clarity on 8 to 64 pixel detail.
    /// Negative values smooth that detail away.
    pub texture: f32,
    pub clarity: f32,
    /// -1..1: positive removes haze (a dark-channel estimate of the transmission, inverted), negative
    /// adds it by mixing toward the airlight.
    pub dehaze: f32,
    /// -1..1: darken (below 0) or lighten the cropped frame toward its edges.
    pub vignette: f32,
    /// Noise reduction, each 0..1: grain, and color speckle. Applied to the sensor data, before
    /// everything else.
    pub noise_luminance: f32,
    pub noise_color: f32,
    /// Tints and luminance for the shadows, midtones and highlights.
    pub grading: Grading,
    /// Apply the file's lens correction (distortion and lateral chromatic aberration), if it has one.
    pub lens_correction: bool,
    /// The scene illuminant the image is balanced for. Raising it warms the image.
    pub temperature: f32,
    pub tint: f32,
    /// Parts of the photo picked by hue, each with its own edits, applied after the global ones.
    /// The spatial canvas's key light: a radial local adjustment.
    pub key_light: KeyLight,
    pub targets: [Option<ColorTarget>; MAX_TARGETS],
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            profile: Profile::Standard,
            geometry: Geometry::default(),
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            blacks: 0.0,
            shadows: 0.0,
            highlights: 0.0,
            whites: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vignette: 0.0,
            noise_luminance: 0.0,
            noise_color: 0.0,
            grading: Grading::default(),
            lens_correction: true,
            temperature: 6500.0,
            tint: 0.0,
            key_light: KeyLight::default(),
            targets: [None; MAX_TARGETS],
        }
    }
}

impl Adjustments {
    /// The file as opened: the as-shot white balance, and a little color noise reduction.
    pub fn as_shot(white: Option<WhiteBalance>) -> Self {
        let white = white.unwrap_or(WhiteBalance { temperature: 6500.0, tint: 0.0 });
        Self {
            temperature: white.temperature,
            tint: white.tint,
            noise_color: DEFAULT_COLOR_NOISE_REDUCTION,
            ..Self::default()
        }
    }

    pub fn noise_reduction(self) -> Strength {
        Strength { luminance: self.noise_luminance, color: self.noise_color }
    }

    pub fn exposure_gain(self) -> f32 {
        self.exposure.exp2()
    }

    pub fn contrast_exponent(self) -> f32 {
        contrast_exponent(self.contrast)
    }

    /// The black point as a displayed (sRGB-encoded) value: 0 is no change, below 0 lifts the blacks.
    pub fn black_point(self) -> f32 {
        -BLACK_POINT_SPAN * self.blacks
    }

    /// The white point as a displayed value: 1 is no change, below 1 pushes the top to clip.
    pub fn white_point(self) -> f32 {
        1.0 - WHITE_POINT_SPAN * self.whites
    }

    /// The chroma gain in scene light. Curved, so color fades slowly at first going down and builds
    /// strongly at the top: -1 is 0, -0.5 is 0.68, 0 is 1, 0.5 is 1.6 and 1 is 2.8. What these look
    /// like is held to targets in `tests/saturation.rs`.
    pub fn saturation_gain(self) -> f32 {
        saturation_gain(self.saturation)
    }

    pub fn white_balance(self) -> WhiteBalance {
        WhiteBalance { temperature: self.temperature, tint: self.tint }
    }

    /// These adjustments with their white balance [`limited`](WhiteBalance::limited) to a real white.
    pub fn with_real_white(self) -> Self {
        let WhiteBalance { temperature, tint } = self.white_balance().limited();
        Self { temperature, tint, ..self }
    }
}

/// The scene-referred power around mid gray for a contrast of -1..1: 1 is no change.
pub fn contrast_exponent(contrast: f32) -> f32 {
    1.0 + 0.5 * contrast
}

/// The chroma gain for a saturation of -1..1; see [`Adjustments::saturation_gain`].
pub fn saturation_gain(saturation: f32) -> f32 {
    let s = saturation.clamp(SATURATION_RANGE.0, SATURATION_RANGE.1);
    if s < 0.0 {
        (1.0 + s) * (1.0 - 0.7 * s)
    } else {
        1.0 + 0.5 * s + 1.3 * s * s
    }
}

pub fn tint_from_duv(duv: f64) -> f32 {
    (duv / DUV_PER_TINT) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreal_white_keeps_its_temperature_and_pulls_its_tint_to_the_last_real_step() {
        let white = |temperature, tint| WhiteBalance { temperature, tint };
        // (asked, kept as is)
        let cases = [
            (white(6500.0, 150.0), true),
            (white(2000.0, -150.0), true),
            (white(2000.0, 40.0), true),
            (white(2000.0, 150.0), false),
            (white(2000.0, 50.0), false),
            (white(2750.0, 150.0), false),
            (white(3000.0, 150.0), false),
        ];
        for (asked, kept) in cases {
            let limited = asked.limited();
            assert_eq!(limited == asked, kept, "{asked:?} became {limited:?}");
            assert!(limited.is_real(), "{asked:?}: {limited:?} is real");
            assert_eq!(limited.temperature, asked.temperature, "{asked:?} keeps its temperature");
            if !kept {
                assert!(limited.tint >= 0.0 && limited.tint < asked.tint, "{asked:?}: {limited:?} toward neutral");
                assert_eq!(limited.tint.fract(), 0.0, "{limited:?} is a whole step");
                assert!(!white(asked.temperature, limited.tint + 1.0).is_real(), "{limited:?} is the last real step");
            }
        }
        let adjust = Adjustments { temperature: 2000.0, tint: 150.0, exposure: 1.0, ..Default::default() };
        let real = adjust.with_real_white();
        assert_eq!((real.exposure, real.temperature), (1.0, 2000.0), "only the tint changes");
        assert!(real.white_balance().is_real());
    }
}
