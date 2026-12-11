//! Color grading: a tint and a luminance change for the shadows, midtones and highlights, and one
//! more for the whole image.
//!
//! It works on scene light, before the display curve. The three ranges are placed in stops from mid
//! gray, so they keep their meaning however bright the display is. A tint is a filter: a multiply by
//! the wheel's hue with the luminance restored afterwards, so black stays black and only the
//! luminance sliders change brightness.
use anyhow::Result;
use xgpui_color::{RgbDefinition, RgbSpace};

use super::color;

/// The most a full-saturation tint moves a channel: gains stay within 1 - 0.6 and 1 + 0.6.
pub const TINT_STRENGTH: f64 = 0.6;
/// Stops of gain at a full luminance slider. With the narrowest overlap below, a gain this size
/// cannot invert the tone order.
pub const LUMINANCE_STOPS: f32 = 0.6;
/// Where shadows hand over to midtones, and midtones to highlights, in stops from mid gray. The base
/// curve lifts scene light by a stop, so these sit low: about 25% and 65% of the displayed range.
const CROSSOVERS: [f32; 2] = [-2.5, 0.5];
/// How many stops Balance moves the crossovers at full travel.
const BALANCE_STOPS: f32 = 2.0;
/// The width of each hand-over, from no Blending to full.
const WIDTHS: [f32; 2] = [2.0, 3.0];

/// One range's grade.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tint {
    /// Degrees on a standard hue wheel: red 0, yellow 60, blue 240.
    pub hue: f32,
    /// 0..1: how strong the tint is.
    pub saturation: f32,
    /// -1..1: brighter or darker.
    pub luminance: f32,
}

impl Tint {
    fn is_neutral(self) -> bool {
        self.saturation == 0.0 && self.luminance == 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grading {
    pub shadows: Tint,
    pub midtones: Tint,
    pub highlights: Tint,
    /// Applied to every tone, on top of the three ranges.
    pub global: Tint,
    /// 0..1: how widely neighboring ranges overlap.
    pub blending: f32,
    /// -1..1: positive gives more of the image to the highlights, negative to the shadows.
    pub balance: f32,
}

impl Default for Grading {
    fn default() -> Self {
        Self {
            shadows: Tint::default(),
            midtones: Tint::default(),
            highlights: Tint::default(),
            global: Tint::default(),
            blending: 0.5,
            balance: 0.0,
        }
    }
}

impl Grading {
    pub fn is_neutral(self) -> bool {
        [self.shadows, self.midtones, self.highlights, self.global].into_iter().all(Tint::is_neutral)
    }

    /// The two crossovers and their width, in stops from mid gray.
    pub fn ranges(self) -> (f32, f32, f32) {
        let shift = -BALANCE_STOPS * self.balance;
        let width = WIDTHS[0] + (WIDTHS[1] - WIDTHS[0]) * self.blending.clamp(0.0, 1.0);
        (CROSSOVERS[0] + shift, CROSSOVERS[1] + shift, width)
    }
}

/// The filter a tint multiplies by, in the working space: 1 in every channel when unsaturated.
pub fn filter(tint: Tint) -> Result<[f64; 3]> {
    // The wheel's color at full saturation, as seen on screen (sRGB), brought to linear light.
    let sector = (f64::from(tint.hue).rem_euclid(360.0)) / 60.0;
    let channel = |n: f64| {
        let k = (n + sector) % 6.0;
        1.0 - k.min(4.0 - k).clamp(0.0, 1.0)
    };
    let encoded = [channel(5.0), channel(3.0), channel(1.0)];
    let linear = encoded.map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let to_working = RgbDefinition::linear_space(RgbSpace::Srgb).linear_to_linear_matrix(&color::working());
    let hue = color::mul_vec(to_working, linear);
    let weights = color::working_luma();
    let luma: f64 = (0..3).map(|i| weights[i] * hue[i]).sum();
    let away = hue.map(|c| c - luma);
    let reach = away.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    anyhow::ensure!(reach > 1e-6, "a hue has no direction away from gray");
    let strength = f64::from(tint.saturation.clamp(0.0, 1.0)) * TINT_STRENGTH;
    Ok(away.map(|v| 1.0 + strength * v / reach))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tint(hue: f32, saturation: f32) -> Tint {
        Tint { hue, saturation, luminance: 0.0 }
    }

    #[test]
    fn a_filter_leans_toward_its_hue_and_stays_bounded() {
        assert_eq!(filter(tint(123.0, 0.0)).unwrap(), [1.0; 3]);
        // Red, green and blue each raise their own channel above the others.
        for (hue, strongest) in [(0.0, 0), (120.0, 1), (240.0, 2)] {
            let gain = filter(tint(hue, 1.0)).unwrap();
            for other in (0..3).filter(|&i| i != strongest) {
                assert!(gain[strongest] > gain[other], "hue {hue}: {gain:?}");
            }
        }
        for hue in (0..360).step_by(15) {
            let gain = filter(tint(hue as f32, 1.0)).unwrap();
            assert!(gain.iter().all(|&g| (1.0 - TINT_STRENGTH - 1e-9..=1.0 + TINT_STRENGTH + 1e-9).contains(&g)));
        }
    }

    #[test]
    fn balance_moves_both_crossovers_and_blending_widens_them() {
        let neutral = Grading::default();
        let (low, high, width) = neutral.ranges();
        let (up_low, up_high, _) = Grading { balance: 1.0, ..neutral }.ranges();
        assert!(up_low < low && up_high < high, "positive balance gives highlights more of the range");
        let narrow = Grading { blending: 0.0, ..neutral }.ranges().2;
        let wide = Grading { blending: 1.0, ..neutral }.ranges().2;
        assert!(narrow < width && width < wide);
        // The hand-overs never overlap each other, so the three weights stay a partition.
        assert!(wide <= high - low + 1e-6);
        assert!(neutral.is_neutral());
        assert!(!Grading { shadows: tint(0.0, 0.1), ..neutral }.is_neutral());
    }
}
