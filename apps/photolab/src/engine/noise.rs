//! The raw data's noise, measured per file.
//!
//! Sensor noise grows with signal: its variance is close to `a * x + b` (shot noise and read noise),
//! with `x` the black-subtracted signal scaled to 0..1. Most cameras do not record the two numbers,
//! so they are estimated from the smoothest blocks of the frame itself, where what varies between
//! neighboring samples of one color is noise and not picture.

/// Noise variance is `a * x + b`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoiseModel {
    pub a: f32,
    pub b: f32,
}

const BLOCK: usize = 32;
const BANDS: usize = 10;
/// The share of blocks per brightness band taken as smooth.
const SMOOTH: f64 = 0.05;
/// A low percentile of noisy estimates sits a little under the truth.
const PERCENTILE_BIAS: f64 = 0.93;

/// Estimate the model from a Bayer mosaic. `green` is the offset of a green site in the 2 x 2
/// pattern. Returns a small default when the frame is too small or has no usable signal.
pub fn estimate(
    samples: &[u16],
    width: usize,
    height: usize,
    green: (usize, usize),
    black: f32,
    white: f32,
) -> NoiseModel {
    let range = f64::from((white - black).max(1.0));
    let mut bands: Vec<Vec<(f64, f64)>> = vec![Vec::new(); BANDS];
    let mut by = 0;
    while by + BLOCK + 2 <= height {
        let mut bx = 0;
        while bx + BLOCK + 2 <= width {
            let (mut sum, mut squares, mut count) = (0.0, 0.0, 0.0);
            for y in (by + green.1..by + BLOCK).step_by(2) {
                for x in (bx + green.0..bx + BLOCK).step_by(2) {
                    let value = f64::from(samples[y * width + x]);
                    let difference = f64::from(samples[y * width + x + 2]) - value;
                    sum += value - f64::from(black);
                    squares += difference * difference;
                    count += 1.0;
                }
            }
            let mean = sum / count / range;
            // A difference of two samples carries twice the variance of one.
            let variance = squares / count / 2.0 / (range * range);
            if mean > 0.0 && mean < 0.9 {
                let band = ((-mean.log2()).floor() as usize).min(BANDS - 1);
                bands[band].push((mean, variance));
            }
            bx += BLOCK;
        }
        by += BLOCK;
    }
    let points: Vec<(f64, f64)> = bands
        .iter_mut()
        .filter(|band| band.len() >= 20)
        .map(|band| {
            band.sort_by(|a, b| a.1.total_cmp(&b.1));
            let pick = &band[..((band.len() as f64 * SMOOTH).ceil() as usize).max(3)];
            let mean = pick.iter().map(|p| p.0).sum::<f64>() / pick.len() as f64;
            let variance = pick.iter().map(|p| p.1).sum::<f64>() / pick.len() as f64;
            (mean, variance / (PERCENTILE_BIAS * PERCENTILE_BIAS))
        })
        .collect();
    fit(&points)
}

/// Least squares of `variance = a * mean + b`, weighted so every band counts relative to its size,
/// with neither term negative.
fn fit(points: &[(f64, f64)]) -> NoiseModel {
    const FALLBACK: NoiseModel = NoiseModel { a: 1e-4, b: 1e-7 };
    if points.is_empty() {
        return FALLBACK;
    }
    let (mut w, mut wx, mut wy, mut wxx, mut wxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(x, y) in points {
        let weight = 1.0 / (y * y).max(1e-18);
        w += weight;
        wx += weight * x;
        wy += weight * y;
        wxx += weight * x * x;
        wxy += weight * x * y;
    }
    let determinant = w * wxx - wx * wx;
    let (mut a, mut b) = if determinant.abs() > 1e-30 {
        ((w * wxy - wx * wy) / determinant, (wxx * wy - wx * wxy) / determinant)
    } else {
        (wxy / wxx.max(1e-30), 0.0)
    };
    if b < 0.0 {
        (a, b) = (wxy / wxx.max(1e-30), 0.0);
    }
    if a <= 0.0 || !a.is_finite() || !b.is_finite() {
        return FALLBACK;
    }
    NoiseModel { a: a as f32, b: b as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deterministic standard normal sample.
    pub(crate) fn normals() -> impl FnMut() -> f32 {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut uniform = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ((seed >> 11) as f64 / (1u64 << 53) as f64).max(1e-12)
        };
        move || ((-2.0 * uniform().ln()).sqrt() * (std::f64::consts::TAU * uniform()).cos()) as f32
    }

    #[test]
    fn a_known_noise_model_is_recovered_from_flat_steps() {
        let truth = NoiseModel { a: 4e-4, b: 2e-6 };
        let (width, height, black, white) = (1024usize, 1024usize, 512.0_f32, 16383.0_f32);
        let mut normal = normals();
        let samples: Vec<u16> = (0..height)
            .flat_map(|y| (0..width).map(move |_| y))
            .map(|y| {
                // Eight horizontal brightness steps, flat within each.
                let level = 0.4 / f32::powi(1.7, (y / 128) as i32);
                let noisy = level + normal() * (truth.a * level + truth.b).sqrt();
                (black + noisy * (white - black)).round().clamp(0.0, 65535.0) as u16
            })
            .collect();
        let found = estimate(&samples, width, height, (1, 0), black, white);
        for level in [0.02_f32, 0.1, 0.3] {
            let (expected, got) = ((truth.a * level + truth.b).sqrt(), (found.a * level + found.b).sqrt());
            assert!((got / expected - 1.0).abs() < 0.15, "at {level}: noise {got} vs {expected} ({found:?})");
        }
    }

    #[test]
    fn a_tiny_or_black_frame_falls_back() {
        assert_eq!(estimate(&[0; 16], 4, 4, (1, 0), 0.0, 100.0), NoiseModel { a: 1e-4, b: 1e-7 });
        let black = vec![512u16; 256 * 256];
        assert_eq!(estimate(&black, 256, 256, (1, 0), 512.0, 16383.0), NoiseModel { a: 1e-4, b: 1e-7 });
    }
}
