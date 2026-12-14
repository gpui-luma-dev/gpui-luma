//! Demosaic against a CPU reference, and the mip chain.
use super::*;

/// A normalized sample of the mosaic with its color, mirrored at the sensor edge like the shader.
fn sample(frame: &RawFrame, x: i32, y: i32) -> (usize, f64) {
    let mirror = |i: i32, n: i32| {
        if i < 0 {
            -i
        } else if i >= n {
            2 * n - 2 - i
        } else {
            i
        }
    };
    let (n, m) = (frame.width as i32, frame.height as i32);
    let (x, y) = (mirror(x, n), mirror(y, m));
    let site = ((y & 1) * 2 + (x & 1)) as usize;
    let raw = f64::from(frame.samples[(y * n + x) as usize]);
    (
        frame.cfa[site] as usize,
        (raw - f64::from(frame.black[site])) / f64::from(frame.white - frame.black[site]),
    )
}

/// The independent CPU statement of the bilinear demosaic, in camera RGB.
fn bilinear_camera(frame: &RawFrame, x: u32, y: u32) -> [f64; 3] {
    let (sx, sy) = ((frame.crop[0] + x) as i32, (frame.crop[1] + y) as i32);
    let own = sample(frame, sx, sy).0;
    let (mut sum, mut count) = ([0.0; 3], [0.0; 3]);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (color, value) = sample(frame, sx + dx, sy + dy);
            if color == own && (dx != 0 || dy != 0) {
                continue;
            }
            sum[color] += value;
            count[color] += 1.0;
        }
    }
    std::array::from_fn(|i| sum[i] / f64::max(count[i], 1.0))
}

// The five Malvar-He-Cutler filters, as the paper's 5x5 tables (each divided by 8). Written as
// tables here and as sums of neighbors in the shader, so the two statements check each other.
const G_AT_RB: [[f64; 5]; 5] = [
    [0., 0., -1., 0., 0.],
    [0., 0., 2., 0., 0.],
    [-1., 2., 4., 2., -1.],
    [0., 0., 2., 0., 0.],
    [0., 0., -1., 0., 0.],
];
const CHROMA_AT_G_ALONG_ROW: [[f64; 5]; 5] = [
    [0., 0., 0.5, 0., 0.],
    [0., -1., 0., -1., 0.],
    [-1., 4., 5., 4., -1.],
    [0., -1., 0., -1., 0.],
    [0., 0., 0.5, 0., 0.],
];
const CHROMA_AT_G_ALONG_COLUMN: [[f64; 5]; 5] = [
    [0., 0., -1., 0., 0.],
    [0., -1., 4., -1., 0.],
    [0.5, 0., 5., 0., 0.5],
    [0., -1., 4., -1., 0.],
    [0., 0., -1., 0., 0.],
];
const OPPOSITE_AT_RB: [[f64; 5]; 5] = [
    [0., 0., -1.5, 0., 0.],
    [0., 2., 0., 2., 0.],
    [-1.5, 0., 6., 0., -1.5],
    [0., 2., 0., 2., 0.],
    [0., 0., -1.5, 0., 0.],
];

fn apply(frame: &RawFrame, kernel: &[[f64; 5]; 5], sx: i32, sy: i32) -> f64 {
    let mut sum = 0.0;
    for (row, weights) in kernel.iter().enumerate() {
        for (column, weight) in weights.iter().enumerate() {
            sum += weight * sample(frame, sx + column as i32 - 2, sy + row as i32 - 2).1;
        }
    }
    sum / 8.0
}

/// The CPU statement of Malvar-He-Cutler, in camera RGB.
fn mhc_camera(frame: &RawFrame, x: u32, y: u32) -> [f64; 3] {
    let (sx, sy) = ((frame.crop[0] + x) as i32, (frame.crop[1] + y) as i32);
    let (own, center) = sample(frame, sx, sy);
    let mut rgb = [0.0; 3];
    rgb[own] = center;
    match own {
        1 => {
            // Green: the right-hand neighbor's color says which chroma lies along the row.
            let (row_color, column_color) = if sample(frame, sx + 1, sy).0 == 0 {
                (0, 2)
            } else {
                (2, 0)
            };
            rgb[row_color] = apply(frame, &CHROMA_AT_G_ALONG_ROW, sx, sy);
            rgb[column_color] = apply(frame, &CHROMA_AT_G_ALONG_COLUMN, sx, sy);
        }
        _ => {
            rgb[1] = apply(frame, &G_AT_RB, sx, sy);
            rgb[2 - own] = apply(frame, &OPPOSITE_AT_RB, sx, sy);
        }
    }
    rgb
}

/// What the working texture holds: camera RGB, the color transform comes later at display.
fn reference(frame: &RawFrame, method: DemosaicMethod, x: u32, y: u32) -> [f64; 3] {
    match method {
        DemosaicMethod::Bilinear => bilinear_camera(frame, x, y),
        DemosaicMethod::Mhc => mhc_camera(frame, x, y),
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn gpu_demosaic_matches_the_cpu_reference_for_every_method() {
    let mut develop = Develop::new().unwrap();
    // A pseudo-random mosaic exercises every neighborhood, including the crop margin.
    let mut seed = 0x9e3779b9_u32;
    let noise: Vec<f32> = (0..64 * 48)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        })
        .collect();
    let frame = frame(64, 48, |x, y, _| noise[(y * 64 + x) as usize]);
    develop.load(&frame).unwrap();
    for method in [DemosaicMethod::Mhc, DemosaicMethod::Bilinear, DemosaicMethod::Mhc] {
        develop.set_demosaic(method).unwrap();
        assert_eq!(develop.demosaic_method(), Some(method));
        let (width, height, pixels) = readback(&develop);
        assert_eq!([width, height], [56, 40]);
        let mut worst = 0.0_f64;
        for y in 0..height {
            for x in 0..width {
                let expected = reference(&frame, method, x, y);
                let actual = pixels[(y * width + x) as usize];
                for i in 0..3 {
                    // Half-float storage: about 3 significant digits.
                    let tolerance = 2e-3 * expected[i].abs().max(1.0);
                    let error = (f64::from(actual[i]) - expected[i]).abs();
                    worst = worst.max(error);
                    assert!(error < tolerance, "{method:?} ({x},{y}) channel {i}: {} != {}", actual[i], expected[i]);
                }
            }
        }
        eprintln!("{method:?}: worst demosaic error {worst:e}");
    }
}

fn mean_squared_error(frame: &RawFrame, method: DemosaicMethod) -> f64 {
    let (w, h) = (frame.crop[2], frame.crop[3]);
    let mut total = 0.0;
    for y in 0..h {
        for x in 0..w {
            let camera = match method {
                DemosaicMethod::Bilinear => bilinear_camera(frame, x, y),
                DemosaicMethod::Mhc => mhc_camera(frame, x, y),
            };
            for (color, value) in camera.into_iter().enumerate() {
                let truth = f64::from(scene(frame.crop[0] + x, frame.crop[1] + y, color as u32));
                total += (value - truth).powi(2);
            }
        }
    }
    total / f64::from(w * h * 3)
}

#[test]
fn malvar_he_cutler_beats_bilinear_on_a_scene_with_edges() {
    let frame = frame(96, 96, |x, y, color| scene(x, y, color));
    let (bilinear, mhc) = (
        mean_squared_error(&frame, DemosaicMethod::Bilinear),
        mean_squared_error(&frame, DemosaicMethod::Mhc),
    );
    let gain_db = 10.0 * (bilinear / mhc).log10();
    eprintln!("bilinear mse {bilinear:e}, mhc mse {mhc:e}, gain {gain_db:.1} dB");
    assert!(gain_db > 3.0, "MHC should reduce the error clearly: {gain_db:.2} dB");
}

#[test]
fn every_malvar_he_cutler_filter_preserves_a_flat_field() {
    for kernel in [G_AT_RB, CHROMA_AT_G_ALONG_ROW, CHROMA_AT_G_ALONG_COLUMN, OPPOSITE_AT_RB] {
        let sum: f64 = kernel.iter().flatten().sum();
        assert!((sum - 8.0).abs() < 1e-12, "weights sum to {sum}, not 8");
    }
    // And the column filter is the row filter transposed.
    for (r, row) in CHROMA_AT_G_ALONG_ROW.iter().enumerate() {
        for (c, weight) in row.iter().enumerate() {
            assert_eq!(*weight, CHROMA_AT_G_ALONG_COLUMN[c][r]);
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn mip_levels_are_box_averages_of_the_level_above() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(48, 40, |x, y, color| scene(x, y, color))).unwrap();
    // The cropped image is 40x32: levels 40x32, 20x16, 10x8, 5x4, 2x2, 1x1.
    let (mut width, mut height, mut above) = readback_level(&develop, 0);
    assert_eq!([width, height], [40, 32]);
    for level in 1..6 {
        let (w, h, current) = readback_level(&develop, level);
        assert_eq!([w, h], [(width >> 1).max(1), (height >> 1).max(1)]);
        for y in 0..h {
            for x in 0..w {
                let at = |dx: u32, dy: u32| {
                    above[((y * 2 + dy).min(height - 1) * width + (x * 2 + dx).min(width - 1)) as usize]
                };
                for i in 0..3 {
                    let expected = (at(0, 0)[i] + at(1, 0)[i] + at(0, 1)[i] + at(1, 1)[i]) / 4.0;
                    assert!(
                        (current[(y * w + x) as usize][i] - expected).abs() < 3e-3,
                        "level {level} ({x},{y}) channel {i}"
                    );
                }
            }
        }
        (width, height, above) = (w, h, current);
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn minified_view_averages_instead_of_aliasing() {
    let mut develop = Develop::new().unwrap();
    // A neutral checkerboard of 4x4-pixel blocks, scene values 0.1 and 0.5, averaging 0.3.
    develop
        .load(&frame(136, 136, |x, y, color| {
            NEUTRAL[color as usize] * if (x / 4 + y / 4) % 2 == 0 { 0.1 } else { 0.5 }
        }))
        .unwrap();
    let adjust = Adjustments::as_shot(develop.as_shot_white());
    // The 128x128 image at an eighth: each target pixel covers 8x8 pixels, two blocks each way.
    let view = View { viewport: [16, 16], center: [64.0, 64.0], zoom: 0.125, adjust, overlay: None };
    let expected = tone(0.3);
    for pixel in draw(&develop, &view) {
        // Reading single texels would give tone(0.1) = 0.09 or tone(0.5) = 0.35.
        for channel in pixel {
            assert!((channel - expected).abs() < 0.03, "{pixel:?} is not near {expected}");
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn gpu_demosaic_reproduces_a_flat_field_in_camera_rgb() {
    let mut develop = Develop::new().unwrap();
    // The working texture holds camera RGB, so a flat mosaic comes back as the same flat values.
    let neutral = [0.4553134727_f32, 1.0, 0.5553145336];
    let frame = frame(32, 32, |_, _, color| neutral[color as usize] * 0.5);
    develop.load(&frame).unwrap();
    let (_, _, pixels) = readback(&develop);
    for pixel in pixels {
        for channel in 0..3 {
            assert!((pixel[channel] - neutral[channel] * 0.5).abs() < 2e-3, "{pixel:?}");
        }
    }
}
