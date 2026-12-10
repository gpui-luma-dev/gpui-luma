//! Dehaze: the CPU side of a dark-channel dehaze. The GPU builds a pyramid of minimum-over-patch
//! values (the dark channel) beside the mip chain; this picks the airlight from it.
//!
//! The dark channel of a block is the minimum over its pixels of each pixel's smallest
//! white-balanced channel. Only the airlight's brightness is used: the haze veil is neutral.
//!
//! Hazy pixels are modeled as `I = J * t + A * (1 - t)`: scene color `J`, transmission `t`, airlight
//! `A`. In a patch of an unhazy image some pixel has a near-zero channel (the dark channel prior), so
//! the dark channel of `I` over a patch is about `A * (1 - t)` and gives `t`.

/// How much haze a full Dehaze slider removes: a little is kept, as a dehazed image looks unnatural
/// without it. Matches `DEHAZE_OMEGA` in the shader.
#[cfg(test)]
pub const OMEGA: f32 = 0.95;
/// The transmission is never taken below this, so a hazy patch cannot be amplified without bound.
/// Matches `DEHAZE_T0` in the shader.
#[cfg(test)]
pub const MIN_TRANSMISSION: f32 = 0.15;

/// The airlight, as camera RGB, from coarse patches: `darks[i]` is the dark channel of patch `i` and
/// `colors[i]` its average color. The haziest patches have the highest dark channel; the airlight is
/// the average color of the top one percent of them (at least four).
pub fn estimate_airlight(darks: &[f32], colors: &[[f32; 3]]) -> Option<[f32; 3]> {
    if darks.is_empty() || darks.len() != colors.len() {
        return None;
    }
    let mut order: Vec<usize> = (0..darks.len()).filter(|&i| darks[i].is_finite()).collect();
    order.sort_by(|&a, &b| darks[b].total_cmp(&darks[a]));
    let take = (order.len() / 100).max(4).min(order.len());
    if take == 0 {
        return None;
    }
    let mut sum = [0.0_f64; 3];
    for &i in &order[..take] {
        for (channel, total) in sum.iter_mut().enumerate() {
            *total += f64::from(colors[i][channel]);
        }
    }
    let airlight = sum.map(|total| (total / take as f64) as f32);
    // A usable airlight is bright in every channel; black or negative means no haze was found.
    airlight.iter().all(|&c| c.is_finite() && c > 1e-3).then_some(airlight)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_airlight_is_the_average_of_the_haziest_patches() {
        // 200 patches: most dark and colorful, the top few bright and gray-blue.
        let mut darks = vec![0.05_f32; 200];
        let mut colors = vec![[0.4_f32, 0.1, 0.05]; 200];
        for i in 0..4 {
            darks[i * 7] = 0.8 + i as f32 * 0.01;
            colors[i * 7] = [0.82, 0.9, 1.0];
        }
        let airlight = estimate_airlight(&darks, &colors).unwrap();
        // The top one percent of 200 is two patches, raised to four: exactly the four hazy ones.
        for (value, expected) in airlight.iter().zip([0.82, 0.9, 1.0]) {
            assert!((value - expected).abs() < 1e-6, "{airlight:?}");
        }
    }

    #[test]
    fn a_degenerate_input_has_no_airlight() {
        assert_eq!(estimate_airlight(&[], &[]), None);
        assert_eq!(estimate_airlight(&[0.5], &[]), None);
        // Black patches carry no airlight.
        assert_eq!(estimate_airlight(&[0.0; 8], &[[0.0; 3]; 8]), None);
        // Non-finite dark channels are ignored rather than propagated.
        let airlight =
            estimate_airlight(&[f32::NAN, 0.5, 0.6, 0.7, 0.8], &[[9.0; 3], [0.5; 3], [0.6; 3], [0.7; 3], [0.8; 3]]);
        assert!(airlight.unwrap().iter().all(|&c| (c - 0.65).abs() < 1e-6));
    }
}
