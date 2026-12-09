//! The user's develop adjustments: plain data the display pass reads.
//!
//! Every mapping from a slider to a shader value is spelled out here, in one place. The ranges and
//! scales are spike choices, not a published convention.

/// Duv per unit of tint. Tint 150 is Duv 0.03, inside the locus code's +-0.05 limit. Like the
/// temperature, the tint is the illuminant the image is balanced for, so a greener illuminant
/// (above the Planckian locus, positive Duv) makes the image more magenta: positive tint is magenta.
pub const DUV_PER_TINT: f64 = 0.0002;
pub const TEMPERATURE_RANGE: (f32, f32) = (2000.0, 12000.0);
pub const TINT_RANGE: (f32, f32) = (-150.0, 150.0);
pub const EXPOSURE_RANGE: (f32, f32) = (-5.0, 5.0);
pub const CONTRAST_RANGE: (f32, f32) = (-1.0, 1.0);
pub const SATURATION_RANGE: (f32, f32) = (-1.0, 1.0);
/// The tone zones, texture and clarity all run -1..1.
pub const UNIT_RANGE: (f32, f32) = (-1.0, 1.0);

/// A white balance as the user sees it: the scene illuminant's color temperature (K) and tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhiteBalance {
    pub temperature: f32,
    pub tint: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjustments {
    /// Stops: the linear gain is 2^exposure.
    pub exposure: f32,
    /// -1..1; the scene-referred power around mid gray is 1 + contrast / 2.
    pub contrast: f32,
    /// -1..1; the chroma gain is 1 + saturation, so -1 is monochrome and 1 doubles the chroma.
    pub saturation: f32,
    /// Tone zones, each -1..1 and one stop of gain at most, on scene luminance: the darkest tones,
    /// the lower tones, the upper tones and the brightest tones. None touches mid gray.
    pub blacks: f32,
    pub shadows: f32,
    pub highlights: f32,
    pub whites: f32,
    /// Local contrast, each -1..1: texture on 1 to 4 pixel detail, clarity on 8 to 64 pixel detail.
    /// Negative values smooth that detail away.
    pub texture: f32,
    pub clarity: f32,
    /// Apply the file's lens correction (distortion and lateral chromatic aberration), if it has one.
    pub lens_correction: bool,
    /// The scene illuminant the image is balanced for. Raising it warms the image.
    pub temperature: f32,
    pub tint: f32,
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            blacks: 0.0,
            shadows: 0.0,
            highlights: 0.0,
            whites: 0.0,
            texture: 0.0,
            clarity: 0.0,
            lens_correction: true,
            temperature: 6500.0,
            tint: 0.0,
        }
    }
}

impl Adjustments {
    /// No change from the file: the as-shot white balance and nothing else.
    pub fn as_shot(white: Option<WhiteBalance>) -> Self {
        let white = white.unwrap_or(WhiteBalance { temperature: 6500.0, tint: 0.0 });
        Self { temperature: white.temperature, tint: white.tint, ..Self::default() }
    }

    pub fn exposure_gain(self) -> f32 {
        self.exposure.exp2()
    }

    pub fn contrast_exponent(self) -> f32 {
        1.0 + 0.5 * self.contrast
    }

    pub fn saturation_gain(self) -> f32 {
        1.0 + self.saturation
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
