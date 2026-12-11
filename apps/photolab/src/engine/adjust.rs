//! The user's develop adjustments: plain data the display pass reads.
//!
//! Every mapping from a slider to a shader value is spelled out here, in one place. The ranges and
//! scales are this app's own choices, not a published convention.

use super::denoise::Strength;
use super::geometry::Geometry;
use super::grading::Grading;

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
            noise_luminance: 0.0,
            noise_color: 0.0,
            grading: Grading::default(),
            lens_correction: true,
            temperature: 6500.0,
            tint: 0.0,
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
        1.0 + 0.5 * self.contrast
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
        let s = self.saturation.clamp(SATURATION_RANGE.0, SATURATION_RANGE.1);
        if s < 0.0 {
            (1.0 + s) * (1.0 - 0.7 * s)
        } else {
            1.0 + 0.5 * s + 1.3 * s * s
        }
    }

    pub fn duv(self) -> f64 {
        f64::from(self.tint) * DUV_PER_TINT
    }

    pub fn white_balance(self) -> WhiteBalance {
        WhiteBalance { temperature: self.temperature, tint: self.tint }
    }
}

pub fn tint_from_duv(duv: f64) -> f32 {
    (duv / DUV_PER_TINT) as f32
}
