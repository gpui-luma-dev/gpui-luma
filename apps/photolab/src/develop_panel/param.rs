//! One slider of the Develop panel: its range, step, label and how it reads and writes the adjustments.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Param {
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Texture,
    Clarity,
    Dehaze,
    Vignette,
    Saturation,
    Vibrance,
    Temperature,
    Tint,
    NoiseLuminance,
    NoiseColor,
    /// Color grading: the tint of the range the picker selects, then how the ranges sit.
    GradeHue,
    GradeSaturation,
    GradeLuminance,
    Blending,
    Balance,
    Straighten,
}

impl Param {
    pub(super) const ALL: [Param; COUNT] = [
        Self::Exposure,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Whites,
        Self::Blacks,
        Self::Texture,
        Self::Clarity,
        Self::Dehaze,
        Self::Vignette,
        Self::Saturation,
        Self::Vibrance,
        Self::Temperature,
        Self::Tint,
        Self::NoiseLuminance,
        Self::NoiseColor,
        Self::GradeHue,
        Self::GradeSaturation,
        Self::GradeLuminance,
        Self::Blending,
        Self::Balance,
        Self::Straighten,
    ];
    /// The selected range's sliders.
    pub(super) const GRADE_TINT: [Param; 3] = [Self::GradeHue, Self::GradeSaturation, Self::GradeLuminance];
    /// The sliders of each group, in the order they appear.
    pub(super) const WHITE_BALANCE: [Param; 2] = [Self::Temperature, Self::Tint];
    pub(super) const TONE: [Param; 6] =
        [Self::Exposure, Self::Contrast, Self::Highlights, Self::Shadows, Self::Whites, Self::Blacks];
    pub(super) const PRESENCE: [Param; 5] =
        [Self::Texture, Self::Clarity, Self::Dehaze, Self::Saturation, Self::Vibrance];

    pub(super) const EFFECTS: [Param; 1] = [Self::Vignette];

    pub(super) const NOISE: [Param; 2] = [Self::NoiseLuminance, Self::NoiseColor];

    pub(super) fn index(self) -> usize {
        self as usize
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Exposure => "photolab-exposure",
            Self::Contrast => "photolab-contrast",
            Self::Highlights => "photolab-highlights",
            Self::Shadows => "photolab-shadows",
            Self::Whites => "photolab-whites",
            Self::Blacks => "photolab-blacks",
            Self::Texture => "photolab-texture",
            Self::Clarity => "photolab-clarity",
            Self::Dehaze => "photolab-dehaze",
            Self::Vignette => "photolab-vignette",
            Self::Saturation => "photolab-saturation",
            Self::Vibrance => "photolab-vibrance",
            Self::Temperature => "photolab-temperature",
            Self::Tint => "photolab-tint",
            Self::NoiseLuminance => "photolab-noise-luminance",
            Self::NoiseColor => "photolab-noise-color",
            Self::GradeHue => "photolab-grade-hue",
            Self::GradeSaturation => "photolab-grade-saturation",
            Self::GradeLuminance => "photolab-grade-luminance",
            Self::Blending => "photolab-grade-blending",
            Self::Balance => "photolab-grade-balance",
            Self::Straighten => "photolab-straighten",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Highlights => "Highlights",
            Self::Shadows => "Shadows",
            Self::Whites => "Whites",
            Self::Blacks => "Blacks",
            Self::Texture => "Texture",
            Self::Clarity => "Clarity",
            Self::Dehaze => "Dehaze",
            Self::Vignette => "Vignette",
            Self::Saturation => "Saturation",
            Self::Vibrance => "Vibrance",
            Self::Temperature => "Temperature",
            Self::Tint => "Tint",
            Self::NoiseLuminance => "Luminance",
            Self::NoiseColor => "Color",
            Self::GradeHue => "Hue",
            Self::GradeSaturation => "Saturation",
            Self::GradeLuminance => "Luminance",
            Self::Blending => "Blending",
            Self::Balance => "Balance",
            Self::Straighten => "Straighten",
        }
    }

    pub(crate) fn range(self) -> (f32, f32) {
        match self {
            Self::Exposure => EXPOSURE_RANGE,
            Self::Contrast => CONTRAST_RANGE,
            Self::Saturation => SATURATION_RANGE,
            Self::Temperature => TEMPERATURE_RANGE,
            Self::Tint => TINT_RANGE,
            Self::Blending | Self::GradeSaturation | Self::NoiseLuminance | Self::NoiseColor => (0.0, 1.0),
            Self::GradeHue => (0.0, 360.0),
            Self::Straighten => STRAIGHTEN_RANGE,
            _ => UNIT_RANGE,
        }
    }

    pub(crate) fn step(self) -> f32 {
        match self {
            Self::Temperature => 50.0,
            Self::Straighten => 0.1,
            Self::Tint | Self::GradeHue => 1.0,
            _ => 0.01,
        }
    }

    /// The grading sliders read and write the tint of `range`; the others ignore it.
    pub(crate) fn get(self, adjust: &Adjustments, range: usize) -> f32 {
        match self {
            Self::Exposure => adjust.exposure,
            Self::Contrast => adjust.contrast,
            Self::Highlights => adjust.highlights,
            Self::Shadows => adjust.shadows,
            Self::Whites => adjust.whites,
            Self::Blacks => adjust.blacks,
            Self::Texture => adjust.texture,
            Self::Clarity => adjust.clarity,
            Self::Dehaze => adjust.dehaze,
            Self::Vignette => adjust.vignette,
            Self::Saturation => adjust.saturation,
            Self::Vibrance => adjust.vibrance,
            Self::Temperature => adjust.temperature,
            Self::Tint => adjust.tint,
            Self::NoiseLuminance => adjust.noise_luminance,
            Self::NoiseColor => adjust.noise_color,
            Self::GradeHue => DevelopPanel::tint(adjust, range).hue,
            Self::GradeSaturation => DevelopPanel::tint(adjust, range).saturation,
            Self::GradeLuminance => DevelopPanel::tint(adjust, range).luminance,
            Self::Blending => adjust.grading.blending,
            Self::Balance => adjust.grading.balance,
            Self::Straighten => adjust.geometry.straighten,
        }
    }

    pub(crate) fn set(self, adjust: &mut Adjustments, range: usize, value: f32) {
        match self {
            Self::Exposure => adjust.exposure = value,
            Self::Contrast => adjust.contrast = value,
            Self::Highlights => adjust.highlights = value,
            Self::Shadows => adjust.shadows = value,
            Self::Whites => adjust.whites = value,
            Self::Blacks => adjust.blacks = value,
            Self::Texture => adjust.texture = value,
            Self::Clarity => adjust.clarity = value,
            Self::Dehaze => adjust.dehaze = value,
            Self::Vignette => adjust.vignette = value,
            Self::Saturation => adjust.saturation = value,
            Self::Vibrance => adjust.vibrance = value,
            Self::Temperature => adjust.temperature = value,
            Self::Tint => adjust.tint = value,
            Self::NoiseLuminance => adjust.noise_luminance = value,
            Self::NoiseColor => adjust.noise_color = value,
            Self::GradeHue => DevelopPanel::tint_mut(adjust, range).hue = value,
            Self::GradeSaturation => DevelopPanel::tint_mut(adjust, range).saturation = value,
            Self::GradeLuminance => DevelopPanel::tint_mut(adjust, range).luminance = value,
            Self::Blending => adjust.grading.blending = value,
            Self::Balance => adjust.grading.balance = value,
            Self::Straighten => adjust.geometry.straighten = value,
        }
    }

    pub(crate) fn display(self, value: f32) -> String {
        match self {
            Self::Exposure => format!("{value:+.2} EV"),
            Self::Temperature => format!("{value:.0} K"),
            Self::Tint => format!("{value:+.0}"),
            Self::Blending | Self::GradeSaturation | Self::NoiseLuminance | Self::NoiseColor => {
                format!("{:.0}", value * 100.0)
            }
            Self::GradeHue => format!("{value:.0}°"),
            Self::Straighten => format!("{value:+.1}°"),
            // The unit-range sliders show as -100 to +100.
            _ => format!("{:+.0}", value * 100.0),
        }
    }

    pub(super) fn is_white_balance(self) -> bool {
        matches!(self, Self::Temperature | Self::Tint)
    }
}
