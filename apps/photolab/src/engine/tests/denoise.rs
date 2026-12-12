//! Noise reduction on synthetic mosaics with known noise.
use super::{frame, readback};
use crate::engine::{decode::RawFrame, denoise::Strength, gpu::Develop, noise::NoiseModel};

const NOISE: NoiseModel = NoiseModel { a: 5e-4, b: 3e-6 };
const GRAY: [f32; 3] = [0.09, 0.2, 0.11];

/// A deterministic standard normal sample per (x, y).
fn normal(x: u32, y: u32) -> f32 {
    let hash = |seed: u32| {
        let mut v = seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
        v = (v ^ (v >> 16)).wrapping_mul(0x85eb_ca6b);
        v = (v ^ (v >> 13)).wrapping_mul(0xc2b2_ae35);
        ((v ^ (v >> 16)) as f32 / u32::MAX as f32).clamp(1e-7, 1.0 - 1e-7)
    };
    let index = y * 4099 + x;
    (-2.0 * hash(index * 2).ln()).sqrt() * (std::f32::consts::TAU * hash(index * 2 + 1)).cos()
}

/// A noisy mosaic of the picture `level(x, color)`.
fn noisy(level: impl Fn(u32, u32) -> f32) -> RawFrame {
    let mut frame = frame(160, 128, |x, y, color| {
        let clean = level(x, color);
        clean + normal(x, y) * (NOISE.a * clean + NOISE.b).sqrt()
    });
    frame.noise = NOISE;
    frame
}

/// Mean and standard deviation of each channel over the columns `x`.
fn statistics(develop: &Develop, columns: std::ops::Range<u32>) -> ([f64; 3], [f64; 3]) {
    let (width, height, pixels) = readback(develop);
    let values: Vec<[f32; 3]> = (8..height - 8)
        .flat_map(|y| columns.clone().map(move |x| (y * width + x) as usize))
        .map(|i| pixels[i])
        .collect();
    let count = values.len() as f64;
    let mean = std::array::from_fn(|c| values.iter().map(|v| f64::from(v[c])).sum::<f64>() / count);
    let deviation = std::array::from_fn(|c| {
        let mean: f64 = mean[c];
        (values.iter().map(|v| (f64::from(v[c]) - mean).powi(2)).sum::<f64>() / count).sqrt()
    });
    (mean, deviation)
}

/// How much the red and blue differences from green vary: the color noise.
fn color_noise(develop: &Develop) -> f64 {
    let (width, height, pixels) = readback(develop);
    let mut sum = 0.0;
    let mut count = 0.0;
    for y in 8..height - 8 {
        for x in 8..width - 8 {
            let p = pixels[(y * width + x) as usize];
            for (c, other) in [(0, GRAY[0]), (2, GRAY[2])] {
                let difference = f64::from(p[c] - p[1]) - f64::from(other - GRAY[1]);
                sum += difference * difference;
                count += 1.0;
            }
        }
    }
    (sum / count).sqrt()
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn noise_falls_the_average_holds_and_zero_strength_restores_the_original() {
    let mut develop = Develop::new().unwrap();
    develop.load(&noisy(|_, color| GRAY[color as usize])).unwrap();
    let original = readback(&develop).2;
    let (mean, deviation) = statistics(&develop, 8..140);
    let color = color_noise(&develop);

    develop.set_denoise(Strength { luminance: 0.0, color: 0.5 }).unwrap();
    let color_only = color_noise(&develop);
    assert!(color_only < color * 0.55, "color noise {color_only} of {color}");

    develop.set_denoise(Strength { luminance: 0.8, color: 0.8 }).unwrap();
    let (cleaned_mean, cleaned) = statistics(&develop, 8..140);
    for channel in 0..3 {
        assert!(cleaned[channel] < deviation[channel] * 0.4, "{cleaned:?} of {deviation:?}");
        let shift = (cleaned_mean[channel] / mean[channel] - 1.0).abs();
        assert!(shift < 0.01, "channel {channel} mean moved {shift}: {cleaned_mean:?} from {mean:?}");
    }

    develop.set_denoise(Strength::default()).unwrap();
    assert_eq!(readback(&develop).2, original);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn a_strong_edge_stays_sharp() {
    let mut develop = Develop::new().unwrap();
    // The crop starts at column 4, so the step falls between image columns 75 and 76.
    develop.load(&noisy(|x, color| GRAY[color as usize] * if x < 80 { 1.0 } else { 3.0 })).unwrap();
    develop.set_denoise(Strength { luminance: 0.8, color: 0.8 }).unwrap();
    let (dark, _) = statistics(&develop, 66..70);
    let (near_dark, _) = statistics(&develop, 72..74);
    let (near_light, _) = statistics(&develop, 78..80);
    let (light, _) = statistics(&develop, 82..86);
    let step = light[1] - dark[1];
    assert!(near_dark[1] - dark[1] < step * 0.1, "{near_dark:?} {dark:?}");
    assert!(light[1] - near_light[1] < step * 0.1, "{near_light:?} {light:?}");
}
