mod colorchecker;
mod denoise;
mod saturation;

use std::time::Duration;

use xgpui_gpu_interop::wgpu;

use super::capture::half;

use super::{
    color,
    decode::{self, RawFrame},
    adjust::{Adjustments, Profile, WhiteBalance},
    gpu::{
        DemosaicMethod, Develop, View, demosaic_shader, display_shader, histogram_shader, mip_shader, refine_shader,
    },
    grading::{Grading, Tint},
    histogram::{BINS, Histogram, bin_of},
    lens::{LensCorrection, WarpRectilinear},
};

fn validate(source: &str) {
    let module =
        naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap();
}

#[test]
fn shaders_parse_and_validate() {
    validate(demosaic_shader());
    validate(&display_shader());
    validate(&histogram_shader());
    validate(mip_shader());
    validate(refine_shader());
}

/// A deterministic mosaic: a smooth gradient, so bilinear interpolation has a known answer scale.
fn frame(width: u32, height: u32, value: impl Fn(u32, u32, u32) -> f32) -> RawFrame {
    let (black, white) = (512.0_f32, 16383.0_f32);
    let cfa = [0, 1, 1, 2]; // RGGB
    let samples = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let color = cfa[((y & 1) * 2 + (x & 1)) as usize];
            (black + value(x, y, color) * (white - black)).round() as u16
        })
        .collect();
    RawFrame {
        label: "test".into(),
        width,
        height,
        samples,
        active: [0, 0, width, height],
        crop: [4, 4, width - 8, height - 8],
        cfa,
        black: [black; 4],
        white,
        calibration: color::Calibration::single([
            [0.6869, -0.1996, -0.0548],
            [-0.445, 1.1611, 0.2411],
            [-0.1223, 0.2018, 0.5204],
        ]),
        neutral: [0.4553134727, 1.0, 0.5553145336],
        lens: Default::default(),
        noise: Default::default(),
        orientation: Default::default(),
    }
}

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

/// Read the working texture back as `[r, g, b]` per pixel.
fn readback(develop: &Develop) -> (u32, u32, Vec<[f32; 3]>) {
    readback_level(develop, 0)
}

fn readback_level(develop: &Develop, level: u32) -> (u32, u32, Vec<[f32; 3]>) {
    let texture = develop.working_texture().expect("a loaded frame");
    let (width, height) = ((texture.width() >> level).max(1), (texture.height() >> level).max(1));
    let row = (width * 8).div_ceil(256) * 256;
    let buffer = develop.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = develop.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { mip_level: level, ..texture.as_image_copy() },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    let submission = develop.queue().submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    develop
        .device()
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(Duration::from_secs(30)) })
        .unwrap();
    receiver.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let offset = (y * row + x * 8) as usize;
            std::array::from_fn(|i| half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]])))
        })
        .collect();
    (width, height, pixels)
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

/// A scene with smooth detail and hard edges, as real photos have: one structure (luminance) seen
/// through channels of different gain, so edges coincide across colors. Gradient-corrected
/// interpolation relies on that correlation; bilinear interpolation does not.
fn scene(x: u32, y: u32, color: u32) -> f32 {
    let (x, y) = (x as f32, y as f32);
    let step = |t: f32| if t > 0.0 { 1.0 } else { 0.0 };
    let structure =
        0.3 + 0.1 * (0.2 * x).sin() * (0.15 * y).cos() + 0.4 * step(x + 0.4 * y - 40.0) + 0.3 * step(0.7 * x - y + 5.0);
    structure * [1.0, 0.8, 0.6][color as usize]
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
    let view = View { viewport: [16, 16], center: [64.0, 64.0], zoom: 0.125, adjust };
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

/// Draw the display pass into a `width` x `height` target and read it back.
fn draw(develop: &Develop, view: &View) -> Vec<[f32; 3]> {
    let [width, height] = view.viewport;
    let texture = develop.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let command = develop.encode(&texture, view).unwrap();
    let row = (width * 8).div_ceil(256) * 256;
    let buffer = develop.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = develop.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
        },
        texture.size(),
    );
    let submission = develop.queue().submit([command, encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    develop
        .device()
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(Duration::from_secs(30)) })
        .unwrap();
    receiver.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let offset = (y * row + x * 8) as usize;
            std::array::from_fn(|i| half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]])))
        })
        .collect()
}

/// The CPU statement of the base curve: one stop of lift, an extended Reinhard shoulder, then
/// a gentle S-curve on the sRGB-encoded value.
fn tone(x: f32) -> f32 {
    let y = x.max(0.0) * 2.0;
    let r = y * (1.0 + y / 64.0) / (1.0 + y);
    let encode = |v: f32| {
        let c = v.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let decode = |e: f32| {
        let c = e.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let e = encode(r);
    let curved = e.powf(1.2) / (e.powf(1.2) + (1.0 - e).powf(1.2));
    decode(curved)
}

/// The CPU statement of `tone_color`: the base curve on a linear Display P3 color's luminance, the
/// color scaled to match, then pulled toward gray if a channel would exceed white.
fn tone_color(color: [f64; 3]) -> [f64; 3] {
    let weights = super::color::display_luma();
    let y: f64 = (0..3).map(|i| weights[i] * color[i]).sum();
    if y <= 0.0 {
        return [0.0; 3];
    }
    let low = color.iter().cloned().fold(f64::MAX, f64::min);
    let c = if low < 0.0 {
        color.map(|v| y + (v - y) * (y / (y - low)))
    } else {
        color
    };
    let out_y = f64::from(tone(y as f32)).min(1.0);
    let scaled = c.map(|v| v * out_y / y);
    let peak = scaled.iter().cloned().fold(f64::MIN, f64::max);
    if peak <= 1.0 {
        return scaled;
    }
    let fit = ((1.0 - out_y) / (peak - out_y)).clamp(0.0, 1.0);
    scaled.map(|v| out_y + (v - out_y) * fit)
}

const NEUTRAL: [f32; 3] = [0.4553134727, 1.0, 0.5553145336];

/// A 32x32 frame whose center is a neutral patch of this scene value, shown 1:1 in a 16x16 target.
fn neutral_view(develop: &mut Develop, scene: f32, adjust: impl FnOnce(WhiteBalance) -> Adjustments) -> [f32; 3] {
    develop.load(&frame(32, 32, |_, _, color| NEUTRAL[color as usize] * scene)).unwrap();
    let adjust = adjust(develop.as_shot_white().expect("the sample's white is expressible"));
    let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust };
    draw(develop, &view)[8 * 16 + 8]
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn exposure_and_contrast_follow_their_formulas() {
    let mut develop = Develop::new().unwrap();
    for (exposure, contrast, scene) in
        [(1.0_f32, 0.0_f32, 0.3_f32), (-2.0, 0.0, 0.5), (0.0, 1.0, 0.36), (0.0, -1.0, 0.09), (1.0, 0.5, 0.2)]
    {
        let gained: f32 = scene * exposure.exp2();
        let expected = tone(0.18 * (gained / 0.18).powf(1.0 + 0.5 * contrast));
        let pixel = neutral_view(&mut develop, scene, |shot| Adjustments {
            exposure,
            contrast,
            ..Adjustments::as_shot(Some(shot))
        });
        for channel in pixel {
            assert!((channel - expected).abs() < 4e-3, "ev {exposure} contrast {contrast}: {pixel:?} != {expected}");
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn white_balance_warms_cools_and_leaves_the_as_shot_alone() {
    let mut develop = Develop::new().unwrap();
    let base = neutral_view(&mut develop, 0.3, |shot| Adjustments::as_shot(Some(shot)));
    for channel in base {
        assert!((channel - tone(0.3)).abs() < 4e-3, "as shot stays neutral: {base:?}");
    }
    let warm = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        temperature: shot.temperature + 2000.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(warm[0] > base[0] && warm[2] < base[2], "warmer: {warm:?} vs {base:?}");
    let cool = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        temperature: shot.temperature - 1000.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(cool[0] < base[0] && cool[2] > base[2], "cooler: {cool:?} vs {base:?}");
    let magenta = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        tint: shot.tint + 60.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(magenta[1] < base[1] && magenta[0] > base[1], "more tint is more magenta: {magenta:?} vs {base:?}");
    let green = neutral_view(&mut develop, 0.3, |shot| Adjustments {
        tint: shot.tint - 60.0,
        ..Adjustments::as_shot(Some(shot))
    });
    assert!(green[1] > base[1], "less tint is greener: {green:?} vs {base:?}");
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn display_pass_draws_the_image_and_a_dark_surround() {
    let mut develop = Develop::new().unwrap();
    // Camera values proportional to the as-shot neutral are a neutral patch of scene value 0.3.
    let neutral = [0.4553134727_f32, 1.0, 0.5553145336];
    let frame = frame(32, 32, |_, _, color| neutral[color as usize] * 0.3);
    develop.load(&frame).unwrap();
    let texture = develop.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d { width: 64, height: 32, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    // The 24x24 image at 1:1 centered in a 64x32 target: surround at the left, image in the middle.
    let adjust = Adjustments::as_shot(develop.as_shot_white());
    let view = View { viewport: [64, 32], center: [12.0, 12.0], zoom: 1.0, adjust };
    let command = develop.encode(&texture, &view).unwrap();
    let row = (64 * 8_u32).div_ceil(256) * 256;
    let buffer = develop.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(row * 32),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = develop.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(32) },
        },
        texture.size(),
    );
    let submission = develop.queue().submit([command, encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    develop
        .device()
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(Duration::from_secs(30)) })
        .unwrap();
    receiver.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    let pixel = |x: u32, y: u32| -> [f32; 3] {
        let offset = (y * row + x * 8) as usize;
        std::array::from_fn(|i| half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]])))
    };
    // The surround is the background, flat and dark.
    for channel in pixel(2, 16) {
        assert!((channel - 0.012).abs() < 1e-3);
    }
    // The image center: scene value 0.3 through the display transform, neutral in P3.
    let center = pixel(32, 16);
    for channel in center {
        assert!((channel - tone(0.3)).abs() < 3e-3, "{center:?}");
    }
}

/// Decode and develop a real file: `PHOTOLAB_DNG=/path/to/file.dng cargo test -- --ignored`.
#[test]
#[ignore = "needs PHOTOLAB_DNG and a GPU"]
fn a_real_dng_decodes_and_develops() {
    let Some(path) = std::env::var_os("PHOTOLAB_DNG") else {
        eprintln!("PHOTOLAB_DNG is not set");
        return;
    };
    let frame = decode::decode(std::path::Path::new(&path)).unwrap();
    eprintln!(
        "{}: {}x{} crop {:?} cfa {:?} black {:?} white {} neutral {:?}",
        frame.label, frame.width, frame.height, frame.crop, frame.cfa, frame.black, frame.white, frame.neutral
    );
    eprintln!(
        "lens: warp {:?}, skipped {:?}, active {:?}",
        frame.lens.warp.is_some(),
        frame.lens.skipped,
        frame.active
    );
    let m = color::camera_to_working(frame.calibration.for_neutral(frame.neutral), frame.neutral).unwrap();
    let white = color::mul_vec(m, frame.neutral);
    for channel in white {
        assert!((channel - 1.0).abs() < 1e-5, "{white:?}");
    }
    let mut develop = Develop::new().unwrap();
    develop.load(&frame).unwrap();
    assert_eq!(develop.image_size(), Some([frame.crop[2], frame.crop[3]]));
    // The histogram counts a coarse mip level of about a megapixel, not the 60 MP image.
    let counted = develop.start_histogram(Adjustments::as_shot(develop.as_shot_white())).unwrap().wait().unwrap();
    assert!((200_000..=1_500_000).contains(&counted.total()), "{}", counted.total());
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn saturation_scales_chroma_around_luma_and_keeps_neutrals() {
    let mut develop = Develop::new().unwrap();
    // A neutral patch is unchanged by any saturation.
    for saturation in [-1.0, 0.5, 1.0] {
        let pixel =
            neutral_view(&mut develop, 0.3, |shot| Adjustments { saturation, ..Adjustments::as_shot(Some(shot)) });
        for channel in pixel {
            assert!((channel - tone(0.3)).abs() < 4e-3, "saturation {saturation}: {pixel:?}");
        }
    }
    // A colored patch: more saturation moves channels away from the luma, less moves them toward it.
    let colored = |develop: &mut Develop, scale: f32, saturation: f32| {
        develop.load(&frame(32, 32, |_, _, color| [0.30, 0.18, 0.10][color as usize] * scale)).unwrap();
        let shot = develop.as_shot_white().unwrap();
        let adjust = Adjustments { saturation, ..Adjustments::as_shot(Some(shot)) };
        let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust };
        draw(develop, &view)[8 * 16 + 8]
    };
    // A patch dim enough that its saturated version still fits in the display.
    let (base, more, none) = (
        colored(&mut develop, 0.25, 0.0),
        colored(&mut develop, 0.25, 1.0),
        colored(&mut develop, 0.25, -1.0),
    );
    let spread = |p: [f32; 3]| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
    assert!(spread(more) > spread(base) && spread(base) > spread(none), "{more:?} {base:?} {none:?}");
    assert!(spread(none) < 4e-3, "saturation -1 is monochrome: {none:?}");
    // A bright patch already at the display's edge cannot gain, but more saturation never loses.
    let (base, more) = (colored(&mut develop, 1.0, 0.0), colored(&mut develop, 1.0, 1.0));
    assert!(spread(more) >= spread(base) - 4e-3, "saturation reversed at the gamut edge: {more:?} vs {base:?}");
}

fn histogram(develop: &Develop, adjust: Adjustments) -> Histogram {
    develop.start_histogram(adjust).unwrap().wait().unwrap()
}

/// The bin holding most of a channel's pixels.
fn peak_bin(histogram: &Histogram, channel: usize) -> usize {
    (0..BINS).max_by_key(|&bin| histogram.channels[channel][bin]).unwrap()
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn histogram_of_a_flat_patch_is_one_spike_that_follows_the_adjustments() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(136, 136, |_, _, color| NEUTRAL[color as usize] * 0.3)).unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let base = histogram(&develop, shot);
    // Every pixel of the 128x128 image lands in one bin of every channel, and luma.
    for channel in 0..4 {
        assert_eq!(base.total(), 128 * 128);
        let bin = peak_bin(&base, channel);
        assert_eq!(base.channels[channel][bin], 128 * 128, "channel {channel} is a single spike");
        assert!(bin.abs_diff(bin_of(tone(0.3))) <= 1, "channel {channel}: bin {bin} for {}", bin_of(tone(0.3)));
    }
    // Brighter and darker move the spike the right way, to where the formula puts it.
    let up = histogram(&develop, Adjustments { exposure: 1.0, ..shot });
    let down = histogram(&develop, Adjustments { exposure: -1.0, ..shot });
    assert!(peak_bin(&up, 1).abs_diff(bin_of(tone(0.6))) <= 1, "{}", peak_bin(&up, 1));
    assert!(peak_bin(&down, 1).abs_diff(bin_of(tone(0.15))) <= 1, "{}", peak_bin(&down, 1));
    assert!(peak_bin(&down, 1) < peak_bin(&base, 1) && peak_bin(&base, 1) < peak_bin(&up, 1));
    // Pushed far enough, the highlights clip into the last bin.
    let blown = histogram(&develop, Adjustments { exposure: 5.0, ..shot });
    assert_eq!(blown.channels[1][BINS - 1], 128 * 128);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn histogram_counts_the_pixels_the_display_pass_draws() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(136, 136, |x, y, color| scene(x, y, color))).unwrap();
    let adjust = Adjustments {
        exposure: 0.4,
        contrast: 0.3,
        saturation: 0.2,
        vibrance: 0.5,
        grading: Grading { shadows: Tint { hue: 220.0, saturation: 0.6, luminance: 0.2 }, ..Default::default() },
        ..Adjustments::as_shot(develop.as_shot_white())
    };
    let counted = histogram(&develop, adjust);
    // The same 128x128 pixels, drawn 1:1, binned on the CPU.
    let view = View { viewport: [128, 128], center: [64.0, 64.0], zoom: 1.0, adjust };
    let drawn = draw(&develop, &view);
    let luma = xgpui_color::RgbDefinition::linear_space(xgpui_color::RgbSpace::DisplayP3).linear_to_xyz_d65_matrix()[1];
    let mut reference = Histogram { channels: [[0; BINS]; 4] };
    for pixel in drawn {
        for channel in 0..3 {
            reference.channels[channel][bin_of(pixel[channel])] += 1;
        }
        let y = (0..3).map(|i| luma[i] as f32 * pixel[i]).sum::<f32>();
        reference.channels[3][bin_of(y)] += 1;
    }
    assert_eq!(counted.total(), reference.total());
    for channel in 0..4 {
        // The drawn pixels went through half-float storage, so a few land one bin over: compare the
        // cumulative distributions, which such moves barely change.
        let (mut a, mut b, mut worst) = (0i64, 0i64, 0i64);
        for bin in 0..BINS {
            a += i64::from(counted.channels[channel][bin]);
            b += i64::from(reference.channels[channel][bin]);
            worst = worst.max((a - b).abs());
        }
        assert!(worst < 16384 / 50, "channel {channel}: cumulative counts differ by {worst} of 16384");
    }
}

/// A strong warp with a different radial term per plane (so also lateral chromatic aberration).
fn test_warp() -> WarpRectilinear {
    WarpRectilinear {
        planes: [
            [0.975, 0.020, -0.050, 0.0, 0.0, 0.0],
            [0.980, 0.020, -0.050, 0.0, 0.0, 0.0],
            [0.985, 0.020, -0.050, 0.0, 0.0, 0.0],
        ],
        center: [0.5, 0.5],
    }
}

fn warped_frame() -> RawFrame {
    let mut frame = frame(136, 136, |x, y, color| scene(x, y, color));
    frame.lens = LensCorrection { warp: Some(test_warp()), skipped: Vec::new() };
    frame
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn lens_correction_reads_each_plane_from_its_warped_position() {
    let mut develop = Develop::new().unwrap();
    let frame = warped_frame();
    develop.load(&frame).unwrap();
    assert!(develop.has_lens_correction());
    let (width, height, camera) = readback(&develop);
    let adjust = Adjustments::as_shot(develop.as_shot_white());
    let view = View { viewport: [width, height], center: [64.0, 64.0], zoom: 1.0, adjust };
    let shown = draw(&develop, &view);
    // The CPU statement: warp each plane's position, read that texel, run the same color chain.
    let m = color::mul(
        color::working_to_display(),
        color::camera_to_working(frame.calibration.daylight.matrix, frame.neutral).unwrap(),
    );
    let warp = test_warp();
    let active = [frame.active[2], frame.active[3]];
    let (mut off_by_a_texel, mut changed) = (0, 0);
    for y in 0..height {
        for x in 0..width {
            let mut cam = [0.0; 3];
            for plane in 0..3 {
                let at = [f64::from(x) + 0.5 + 4.0, f64::from(y) + 0.5 + 4.0];
                let source = warp.source(plane, at, active);
                let (sx, sy) = (
                    (source[0] - 4.0).floor().clamp(0.0, 127.0) as u32,
                    (source[1] - 4.0).floor().clamp(0.0, 127.0) as u32,
                );
                cam[plane] = f64::from(camera[(sy * width + sx) as usize][plane]);
            }
            let linear = tone_color(color::mul_vec(m, cam));
            let own = camera[(y * width + x) as usize];
            let unwarped = tone_color(color::mul_vec(m, own.map(f64::from)));
            let actual = shown[(y * width + x) as usize];
            for i in 0..3 {
                let expected = linear[i];
                // A source position within float noise of a texel edge may pick the neighbor.
                if (f64::from(actual[i]) - expected).abs() > 4e-3 {
                    off_by_a_texel += 1;
                    assert!(
                        (f64::from(actual[i]) - expected).abs() < 0.08,
                        "({x},{y}) channel {i}: {} != {expected}",
                        actual[i]
                    );
                }
                if (expected - unwarped[i]).abs() > 4e-3 {
                    changed += 1;
                }
            }
        }
    }
    assert!(off_by_a_texel < 3 * 128 * 128 / 100, "{off_by_a_texel} channel values differ from the CPU warp");
    assert!(changed > 3 * 128 * 128 / 10, "the warp should visibly move content, only {changed} values changed");
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn lens_correction_off_is_the_uncorrected_image() {
    let mut develop = Develop::new().unwrap();
    develop.load(&warped_frame()).unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let view = |adjust| View { viewport: [128, 128], center: [64.0, 64.0], zoom: 1.0, adjust };
    let off = draw(&develop, &view(Adjustments { lens_correction: false, ..shot }));
    let on = draw(&develop, &view(shot));
    // The same file without the opcode, drawn with correction on, is the reference for "off".
    let mut plain = frame(136, 136, |x, y, color| scene(x, y, color));
    plain.lens = LensCorrection::default();
    develop.load(&plain).unwrap();
    assert!(!develop.has_lens_correction());
    let reference = draw(&develop, &view(Adjustments::as_shot(develop.as_shot_white())));
    assert_eq!(off, reference, "correction off must equal an image with no correction at all");
    assert_ne!(on, off, "correction on must change the image");
    // The centre barely moves, the corners move most.
    let moved = |x: usize, y: usize| (on[y * 128 + x][1] - off[y * 128 + x][1]).abs();
    assert!(moved(64, 64) < 4e-3, "{}", moved(64, 64));
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_histogram_follows_the_lens_correction() {
    let mut develop = Develop::new().unwrap();
    develop.load(&warped_frame()).unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let on = histogram(&develop, shot);
    let off = histogram(&develop, Adjustments { lens_correction: false, ..shot });
    assert_eq!(on.total(), off.total());
    assert_ne!(on, off, "the counted pixels change with the correction, as the viewport's do");
}

/// Stops of gain at a full shadows or highlights slider: `ZONE_STOPS` in the shader.
const ZONE_STOPS: f64 = 1.3;

/// The CPU statement of the shadows and highlights gain, in stops, for scene luminance `y`: amounts
/// at three anchors (stops from mid gray), none at mid gray, joined by smooth steps and held outside.
fn zone_gain(y: f64, shadows: f64, highlights: f64) -> f64 {
    let s = (y.max(1e-6) / 0.18).log2();
    let anchors = [-4.0, 0.0, 2.0];
    let amounts = [shadows, 0.0, highlights];
    if s <= anchors[0] {
        return ZONE_STOPS * amounts[0];
    }
    for i in 0..2 {
        if s <= anchors[i + 1] {
            let t = ((s - anchors[i]) / (anchors[i + 1] - anchors[i])).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            return ZONE_STOPS * (amounts[i] + (amounts[i + 1] - amounts[i]) * t);
        }
    }
    ZONE_STOPS * amounts[2]
}

#[test]
fn no_combination_of_shadows_and_highlights_inverts_the_tone_order() {
    // Output luminance y * 2^gain must rise with y for every combination of the two sliders, so that
    // brighter scene tones are never made darker than dimmer ones.
    let levels: Vec<f64> = (-10..=10).map(|i| f64::from(i) / 10.0).collect();
    for &shadows in &levels {
        for &highlights in &levels {
            let mut last = f64::MIN;
            for i in 0..=4000 {
                let y = 0.18 * (-12.0 + f64::from(i) * 0.005).exp2();
                let out = (y * zone_gain(y, shadows, highlights).exp2()).log2();
                assert!(out >= last - 1e-9, "shadows {shadows} highlights {highlights} invert the order near y = {y}");
                last = out;
            }
        }
    }
}

#[test]
fn zones_leave_mid_gray_alone_and_each_slider_owns_its_side() {
    for (shadows, highlights) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 1.0)] {
        assert_eq!(zone_gain(0.18, shadows, highlights), 0.0, "mid gray must not move");
    }
    // The full effect is reached at each slider's own end, and held beyond it.
    assert!((zone_gain(0.18 * (-4.0_f64).exp2(), 1.0, 0.0) - ZONE_STOPS).abs() < 1e-9);
    assert!((zone_gain(0.18 * (-9.0_f64).exp2(), 1.0, 0.0) - ZONE_STOPS).abs() < 1e-9);
    assert!((zone_gain(0.18 * 2.0_f64.exp2(), 0.0, 1.0) - ZONE_STOPS).abs() < 1e-9);
    assert!((zone_gain(0.18 * 8.0_f64.exp2(), 0.0, 1.0) - ZONE_STOPS).abs() < 1e-9);
    assert_eq!(zone_gain(0.18 * 2.0_f64.exp2(), 1.0, 0.0), 0.0, "shadows do not reach the highlights");
    assert_eq!(zone_gain(0.18 * (-4.0_f64).exp2(), 0.0, 1.0), 0.0, "highlights do not reach the shadows");
}

/// The CPU statement of the black and white points on one displayed (linear) value: sRGB-encode,
/// stretch `[black, white]` to `[0, 1]`, clip, and decode.
fn levels(linear: f32, black: f32, white: f32) -> f32 {
    let encode = |x: f32| {
        let c = x.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let decode = |e: f32| {
        let c = e.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    decode((encode(linear) - black) / (white - black))
}

#[test]
fn black_and_white_points_are_levels_that_stay_ordered_and_invertible() {
    use super::adjust::Adjustments;
    let neutral = Adjustments::default();
    assert_eq!((neutral.black_point(), neutral.white_point()), (0.0, 1.0), "defaults change nothing");
    let (lift, crush) = (Adjustments { blacks: 1.0, ..neutral }, Adjustments { blacks: -1.0, ..neutral });
    assert!(lift.black_point() < 0.0 && crush.black_point() > 0.0, "positive blacks lift, negative crush");
    let (clip, relax) = (Adjustments { whites: 1.0, ..neutral }, Adjustments { whites: -1.0, ..neutral });
    assert!(
        clip.white_point() < 1.0 && relax.white_point() > 1.0,
        "positive whites push to clip, negative pull back"
    );
    // The span between the points never collapses, so the stretch is always defined and ordered.
    for blacks in [-1.0, 0.0, 1.0] {
        for whites in [-1.0, 0.0, 1.0] {
            let a = Adjustments { blacks, whites, ..neutral };
            assert!(a.white_point() - a.black_point() > 0.7);
            let mut last = -1.0;
            for i in 0..=1000 {
                let out = levels(i as f32 / 1000.0, a.black_point(), a.white_point());
                assert!(out >= last, "levels must not invert order");
                last = out;
            }
        }
    }
    // Where the points land: the black point maps to 0 and the white point to 1.
    assert!(levels(0.0, 0.1, 0.9) == 0.0 && (levels(1.0, 0.0, 0.8) - 1.0).abs() < 1e-6);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn shadows_and_highlights_match_the_cpu_curve_on_neutral_patches() {
    let mut develop = Develop::new().unwrap();
    for (shadows, highlights) in [(1.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (0.6, -0.7)] {
        for scene in [0.002_f32, 0.01, 0.05, 0.18, 0.5, 1.2, 3.0] {
            let pixel = neutral_view(&mut develop, scene, |shot| Adjustments {
                shadows: shadows as f32,
                highlights: highlights as f32,
                ..Adjustments::as_shot(Some(shot))
            });
            let expected = tone(scene * zone_gain(f64::from(scene), shadows, highlights).exp2() as f32);
            for channel in pixel {
                // Half-float storage: about 3 significant digits, so allow a relative error.
                assert!(
                    (channel - expected).abs() < 1e-3 + 0.02 * expected,
                    "shadows {shadows} highlights {highlights} scene {scene}: {pixel:?} != {expected}"
                );
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn black_and_white_points_match_levels_on_neutral_patches() {
    let mut develop = Develop::new().unwrap();
    for (blacks, whites) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (-0.5, 0.5)] {
        for scene in [0.003_f32, 0.02, 0.18, 1.0, 3.5] {
            let adjust = |shot| Adjustments { blacks, whites, ..Adjustments::as_shot(Some(shot)) };
            let pixel = neutral_view(&mut develop, scene, adjust);
            let a = Adjustments { blacks, whites, ..Adjustments::default() };
            let expected = levels(tone(scene), a.black_point(), a.white_point());
            for channel in pixel {
                assert!(
                    (channel - expected).abs() < 1e-3 + 0.02 * expected,
                    "blacks {blacks} whites {whites} scene {scene}: {pixel:?} != {expected}"
                );
            }
        }
    }
    // The ends really clip: a dark patch crushed to 0, a bright one pushed to 1.
    let dark =
        neutral_view(&mut develop, 0.01, |shot| Adjustments { blacks: -1.0, ..Adjustments::as_shot(Some(shot)) });
    assert!(dark.iter().all(|&c| c == 0.0), "{dark:?}");
    let bright =
        neutral_view(&mut develop, 3.8, |shot| Adjustments { whites: 1.0, ..Adjustments::as_shot(Some(shot)) });
    assert!(bright.iter().all(|&c| (c - 1.0).abs() < 2e-3), "{bright:?}");
    // And lifting the blacks lifts black itself: a black patch becomes visibly grey.
    let black = neutral_view(&mut develop, 0.0, |shot| Adjustments { blacks: 1.0, ..Adjustments::as_shot(Some(shot)) });
    assert!(black.iter().all(|&c| c > 0.005), "{black:?}");
}

/// The standard deviation of the displayed green over a view: how much local contrast it holds.
fn spread(develop: &Develop, adjust: Adjustments, zoom: f32) -> f32 {
    let view = View { viewport: [64, 64], center: [64.0, 64.0], zoom, adjust };
    let values: Vec<f32> = draw(develop, &view).iter().map(|p| p[1]).collect();
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt()
}

/// A frame whose luminance is a sine in x of this period (pixels): detail at one scale only.
fn grating(period: f32) -> RawFrame {
    frame(200, 200, |x, _, color| {
        NEUTRAL[color as usize] * (0.2 + 0.1 * (std::f32::consts::TAU * x as f32 / period).sin())
    })
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn texture_and_clarity_act_on_their_own_scales_and_leave_other_scales_alone() {
    let mut develop = Develop::new().unwrap();
    let with = |develop: &Develop, texture: f32, clarity: f32, zoom: f32| {
        let adjust = Adjustments { texture, clarity, ..Adjustments::as_shot(develop.as_shot_white()) };
        spread(develop, adjust, zoom)
    };
    // A 6 px grating is texture-scale detail.
    develop.load(&grating(6.0)).unwrap();
    let base = with(&develop, 0.0, 0.0, 1.0);
    let (more, less) = (with(&develop, 1.0, 0.0, 1.0), with(&develop, -1.0, 0.0, 1.0));
    assert!(more > base * 1.5, "texture +1 must raise fine contrast: {more} vs {base}");
    assert!(less < base * 0.6, "texture -1 must smooth fine detail: {less} vs {base}");
    let (up, down) = (with(&develop, 0.0, 1.0, 1.0), with(&develop, 0.0, -1.0, 1.0));
    assert!(
        (up - base).abs() < base * 0.05 && (down - base).abs() < base * 0.05,
        "clarity must not touch 6 px detail"
    );
    // Zoomed out to a quarter, texture moves up with the display and acts on what is now the finest
    // detail the view can show: a 16 px grating, which is 4 displayed pixels.
    develop.load(&grating(16.0)).unwrap();
    let (base4, more4, less4) =
        (with(&develop, 0.0, 0.0, 0.25), with(&develop, 1.0, 0.0, 0.25), with(&develop, -1.0, 0.0, 0.25));
    assert!(more4 > base4 * 1.15, "texture must still raise fine contrast when zoomed out: {more4} vs {base4}");
    assert!(less4 < base4 * 0.95, "and smooth it: {less4} vs {base4}");

    // A 48 px grating is clarity-scale detail.
    develop.load(&grating(48.0)).unwrap();
    let base = with(&develop, 0.0, 0.0, 1.0);
    let (up, down) = (with(&develop, 0.0, 1.0, 1.0), with(&develop, 0.0, -1.0, 1.0));
    assert!(up > base * 1.4, "clarity +1 must raise local contrast: {up} vs {base}");
    assert!(down < base * 0.5, "clarity -1 must flatten it: {down} vs {base}");
    let (tex_up, tex_down) = (with(&develop, 1.0, 0.0, 1.0), with(&develop, -1.0, 0.0, 1.0));
    assert!(
        (tex_up - base).abs() < base * 0.1 && (tex_down - base).abs() < base * 0.1,
        "texture must not touch 48 px detail"
    );
    // Flat areas are unchanged by either.
    develop.load(&frame(136, 136, |_, _, c| NEUTRAL[c as usize] * 0.2)).unwrap();
    let flat = with(&develop, 0.0, 0.0, 1.0);
    assert!(with(&develop, 1.0, 1.0, 1.0) <= flat + 1e-3, "detail sliders must not invent detail in a flat area");
}

/// The synthetic hazy frame's haze: neutral after white balance (camera values in the as-shot
/// neutral's proportions), at 0.9, and its transmission.
const HAZE_BRIGHTNESS: f32 = 0.9;
const HAZE: [f32; 3] = [NEUTRAL[0] * HAZE_BRIGHTNESS, NEUTRAL[1] * HAZE_BRIGHTNESS, NEUTRAL[2] * HAZE_BRIGHTNESS];
const TRANSMISSION: f32 = 0.6;

/// Whether a sensor pixel lies in the frame's "sky": a corner of fully opaque haze, where the
/// airlight can be seen directly.
fn in_sky(x: u32, y: u32) -> bool {
    x < 136 && y < 136
}

/// Whether a sensor pixel lies inside a black square: each 8 x 8 cell holds a 6 x 6 square, so every
/// patch has a pixel with a near-zero channel and the dark channel prior holds.
fn in_black_square(x: u32, y: u32) -> bool {
    (1..=6).contains(&(x % 8)) && (1..=6).contains(&(y % 8))
}

/// A hazy frame: scene color `J` seen through haze, `I = J t + A (1 - t)`. The sky is pure haze;
/// elsewhere black squares sit inside a 2 px border of mid-gray scene color.
fn hazy_frame() -> RawFrame {
    frame(520, 520, |x, y, color| {
        let haze = HAZE[color as usize];
        if in_sky(x, y) {
            return haze;
        }
        let scene = if in_black_square(x, y) {
            0.0
        } else {
            0.35 * NEUTRAL[color as usize]
        };
        scene * TRANSMISSION + haze * (1.0 - TRANSMISSION)
    })
}

/// The displayed color at the center of a black square away from the sky, for these adjustments.
fn dark_square_color(develop: &Develop, adjust: Adjustments) -> [f32; 3] {
    // Working pixel 327 is sensor pixel 331 = 8 * 41 + 3, inside a square and far enough from the sky
    // that the refinement's window holds only the pattern. The view's pixel (8, 8) is centered at
    // `center` + 0.5, so a center of 327.0 shows that pixel.
    let view = View { viewport: [16, 16], center: [327.0, 327.0], zoom: 1.0, adjust };
    draw(develop, &view)[8 * 16 + 8]
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_inverts_the_haze_model_from_the_estimated_airlight() {
    let mut develop = Develop::new().unwrap();
    let frame = hazy_frame();
    develop.load(&frame).unwrap();
    let airlight = develop.airlight().unwrap();
    // The sky patches are the haziest, so the estimate is the true haze color.
    for channel in 0..3 {
        assert!((airlight[channel] - HAZE[channel]).abs() < 0.02, "airlight {airlight:?} vs {HAZE:?}");
    }
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let hazy = dark_square_color(&develop, shot);
    let cleared = dark_square_color(&develop, Adjustments { dehaze: 1.0, ..shot });
    // The CPU statement of the inversion: the dark channel behind a black square is the smallest haze
    // channel times the veil, the transmission follows from it, and the scene is `(I - A) / t + A`.
    let m = color::camera_to_working(frame.calibration.daylight.matrix, frame.neutral).unwrap();
    let veil_cam = HAZE.map(|a| f64::from(a * (1.0 - TRANSMISSION)));
    // The dark channel the shader evaluates at the pixel: the refined line of the texel under it,
    // at the pixel's own white-balanced intensity (the veil, neutral at 0.36). The pattern repeats
    // every 8 px, so the guided filter sees a flat dark channel there.
    let (width, lines) = develop.refined_lines();
    let line = lines[(40 * width + 40) as usize];
    let intensity = f64::from(HAZE_BRIGHTNESS * (1.0 - TRANSMISSION));
    let dark = f64::from(line[0]) * intensity + f64::from(line[1]);
    assert!(dark > 0.1 && dark <= intensity + 1e-2, "dark channel {dark}");
    let mean = f64::from(airlight[3]);
    let t = (1.0 - f64::from(dehaze_omega()) * (dark / mean).clamp(0.0, 1.0))
        .max(f64::from(super::dehaze::MIN_TRANSMISSION));
    let veil = color::mul_vec(m, veil_cam);
    // Only the airlight's brightness is used: the veil added back is neutral.
    let light = color::mul_vec(m, [airlight[0], airlight[1], airlight[2]].map(f64::from));
    let weights = color::working_luma();
    let a = [(0..3).map(|i| weights[i] * light[i]).sum::<f64>(); 3];
    let scene: [f64; 3] = std::array::from_fn(|i| (veil[i] - a[i]) / t + a[i]);
    let to_display = color::working_to_display();
    let expected = tone_color(color::mul_vec(to_display, scene)).map(|v| v as f32);
    for channel in 0..3 {
        assert!((cleared[channel] - expected[channel]).abs() < 0.03, "cleared {cleared:?} != expected {expected:?}");
    }
    // And it is a real improvement: the veil over a black square is mostly gone.
    let veiled_only = tone_color(color::mul_vec(to_display, veil)).map(|v| v as f32);
    for channel in 0..3 {
        assert!((hazy[channel] - veiled_only[channel]).abs() < 0.02, "hazy {hazy:?} != {veiled_only:?}");
        assert!(
            cleared[channel] < hazy[channel] * 0.8,
            "dehaze must remove part of the veil: {cleared:?} vs {hazy:?}"
        );
    }
}

fn dehaze_omega() -> f32 {
    super::dehaze::OMEGA
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn negative_dehaze_adds_haze_by_mixing_toward_the_airlight() {
    let mut develop = Develop::new().unwrap();
    // A clear image: black squares in mid-gray borders, and a bright sky corner to give an airlight.
    develop
        .load(&frame(520, 520, |x, y, color| {
            if in_sky(x, y) {
                0.5 * HAZE[color as usize]
            } else if in_black_square(x, y) {
                0.02 * NEUTRAL[color as usize]
            } else {
                0.3 * NEUTRAL[color as usize]
            }
        }))
        .unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let base = dark_square_color(&develop, shot);
    let more = dark_square_color(&develop, Adjustments { dehaze: -1.0, ..shot });
    assert!(
        more.iter().zip(base).all(|(m, b)| *m > b + 0.05),
        "adding haze must lift the blacks: {more:?} vs {base:?}"
    );
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_does_nothing_when_no_airlight_exists() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(136, 136, |_, _, _| 0.0)).unwrap();
    assert_eq!(develop.airlight().unwrap()[3], 0.0, "a black image has no airlight");
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let view = |adjust| View { viewport: [16, 16], center: [64.0, 64.0], zoom: 1.0, adjust };
    assert_eq!(draw(&develop, &view(shot)), draw(&develop, &view(Adjustments { dehaze: 1.0, ..shot })));
    assert_eq!(draw(&develop, &view(shot)), draw(&develop, &view(Adjustments { dehaze: -1.0, ..shot })));
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn vibrance_moves_muted_colors_more_than_vivid_ones_and_leaves_grays() {
    let mut develop = Develop::new().unwrap();
    // A neutral patch has no chroma to move.
    for vibrance in [-1.0, 1.0] {
        let pixel =
            neutral_view(&mut develop, 0.3, |shot| Adjustments { vibrance, ..Adjustments::as_shot(Some(shot)) });
        for channel in pixel {
            assert!((channel - tone(0.3)).abs() < 4e-3, "vibrance {vibrance}: {pixel:?}");
        }
    }
    // Camera values near the neutral give a muted color; far from it, a vivid one.
    let spread = |develop: &mut Develop, tint: [f32; 3], vibrance: f32| {
        develop.load(&frame(32, 32, |_, _, c| NEUTRAL[c as usize] * 0.2 * tint[c as usize])).unwrap();
        let adjust = Adjustments { vibrance, ..Adjustments::as_shot(develop.as_shot_white()) };
        let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust };
        let p = draw(develop, &view)[8 * 16 + 8];
        p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])
    };
    let gain = |develop: &mut Develop, tint: [f32; 3]| spread(develop, tint, 1.0) / spread(develop, tint, 0.0);
    let (muted, vivid) = (gain(&mut develop, [1.25, 1.0, 0.9]), gain(&mut develop, [2.5, 0.7, 0.2]));
    eprintln!("vibrance gain: muted {muted} vivid {vivid}");
    assert!(muted > 1.4, "muted colors gain chroma: {muted}");
    assert!(vivid < muted - 0.2, "vivid colors gain less: {vivid} vs {muted}");
    // Negative vibrance mutes the muted color.
    let base = spread(&mut develop, [1.25, 1.0, 0.9], 0.0);
    assert!(spread(&mut develop, [1.25, 1.0, 0.9], -1.0) < base * 0.7);
}

/// A frame with no haze in it: a bright yellow corner, like an umbrella, which is what the airlight
/// estimate picks up, and neutral gray everywhere else.
#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_never_tints_a_gray_even_when_the_airlight_is_a_colored_object() {
    let mut develop = Develop::new().unwrap();
    let yellow = [1.6, 1.5, 0.7];
    develop
        .load(&frame(520, 520, |x, y, color| {
            let neutral = NEUTRAL[color as usize];
            if in_sky(x, y) {
                0.6 * neutral * yellow[color as usize]
            } else {
                0.25 * neutral
            }
        }))
        .unwrap();
    let airlight = develop.airlight().unwrap();
    // The estimate really is colored: after white balance its blue is far below its red.
    assert!(airlight[2] / NEUTRAL[2] < 0.5 * airlight[0] / NEUTRAL[0], "{airlight:?}");
    let shot = Adjustments::as_shot(develop.as_shot_white());
    for dehaze in [-1.0, -0.5, 0.5, 1.0] {
        let pixel = dark_square_color(&develop, Adjustments { dehaze, ..shot });
        let high = pixel.iter().cloned().fold(f32::MIN, f32::max);
        let low = pixel.iter().cloned().fold(f32::MAX, f32::min);
        assert!(high - low < 5e-3, "dehaze {dehaze} tinted a gray: {pixel:?}");
    }
}

#[test]
fn the_base_curve_keeps_chromaticity_and_stays_inside_the_display() {
    // Linear ratios between channels are the chromaticity: unchanged while nothing exceeds white.
    for color in [[0.2, 0.1, 0.02], [0.01, 0.2, 0.3], [0.5, 0.05, 0.4], [0.9, 0.9, 0.9]] {
        let out = tone_color(color);
        for i in 1..3 {
            assert!((out[i] / out[0] - color[i] / color[0]).abs() < 1e-6, "{color:?} -> {out:?}");
        }
    }
    // Grays follow the scalar curve exactly.
    for gray in [0.01_f32, 0.18, 0.5, 2.0] {
        let out = tone_color([f64::from(gray); 3]);
        for channel in out {
            assert!((channel - f64::from(tone(gray))).abs() < 1e-5, "{gray}: {out:?}");
        }
    }
    // A color with a negative channel comes inside without gaining light or reordering.
    let out = tone_color([0.5, 0.2, -0.1]);
    assert!(out[2].abs() < 1e-9 && out[0] > out[1] && out[1] > 0.0, "{out:?}");
    // Very bright saturated colors fit in the display and keep their channel order.
    for color in [[8.0, 0.1, 0.1], [0.1, 6.0, 5.0], [3.0, 2.5, 0.0], [50.0, 0.0, 0.0]] {
        let out = tone_color(color);
        assert!(out.iter().all(|&v| (-1e-9..=1.0 + 1e-9).contains(&v)), "{color:?} -> {out:?}");
        for (i, j) in [(0, 1), (1, 2), (0, 2)] {
            assert!((color[i] - color[j]) * (out[i] - out[j]) >= -1e-9, "{color:?} -> {out:?} reorders channels");
        }
    }
}

/// The direction of a displayed color away from the gray of its own luminance: its hue. Scaling a
/// color or adding neutral light leaves it unchanged.
fn hue_direction(color: [f32; 3]) -> [f32; 3] {
    let weights = color::display_luma();
    let y: f32 = (0..3).map(|i| weights[i] as f32 * color[i]).sum();
    let away = color.map(|c| c - y);
    let length = away.iter().map(|v| v * v).sum::<f32>().sqrt();
    away.map(|v| v / length)
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn contrast_whites_and_blacks_keep_the_hue() {
    let mut develop = Develop::new().unwrap();
    // Orange, cyan and purple, dim enough that nothing but Whites reaches the display's edge.
    for tint in [[1.9, 1.0, 0.35], [0.4, 1.1, 1.5], [1.4, 0.6, 1.5]] {
        develop.load(&frame(32, 32, |_, _, c| NEUTRAL[c as usize] * 0.12 * tint[c as usize])).unwrap();
        let shot = Adjustments::as_shot(develop.as_shot_white());
        let show = |develop: &Develop, adjust| {
            let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust };
            draw(develop, &view)[8 * 16 + 8]
        };
        let base = hue_direction(show(&develop, shot));
        for (name, adjust) in [
            ("contrast +1", Adjustments { contrast: 1.0, ..shot }),
            ("contrast -1", Adjustments { contrast: -1.0, ..shot }),
            ("whites +1", Adjustments { whites: 1.0, ..shot }),
            ("whites -1", Adjustments { whites: -1.0, ..shot }),
            ("blacks +1", Adjustments { blacks: 1.0, ..shot }),
            ("blacks -0.3", Adjustments { blacks: -0.3, ..shot }),
        ] {
            let shown = show(&develop, adjust);
            let hue = hue_direction(shown);
            let cos: f32 = (0..3).map(|i| hue[i] * base[i]).sum();
            let degrees = cos.clamp(-1.0, 1.0).acos().to_degrees();
            assert!(degrees < 2.0, "{name} moved the hue of {tint:?} by {degrees:.1} degrees: {shown:?}");
        }
    }
}

/// A hard edge between a bright flat area and a dark one: a patch-based estimate takes the dark
/// side's minimum for bright pixels near the edge and leaves a halo along it. The refined estimate
/// follows the edge.
#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn dehaze_leaves_no_halo_along_a_hard_edge() {
    let mut develop = Develop::new().unwrap();
    // Sky corner for the airlight; below it, bright on the left of x = 260 and dark on the right.
    develop
        .load(&frame(520, 520, |x, y, color| {
            let value = if in_sky(x, y) {
                0.8
            } else if x < 260 {
                0.5
            } else {
                0.15
            };
            value * NEUTRAL[color as usize]
        }))
        .unwrap();
    let adjust = Adjustments { dehaze: 0.8, ..Adjustments::as_shot(develop.as_shot_white()) };
    // A row well away from the sky: working x = sensor x - 4, so the edge is at working x = 256.
    let view = View { viewport: [512, 8], center: [256.0, 400.0], zoom: 1.0, adjust };
    let pixels = draw(&develop, &view);
    let at = |x: usize| pixels[4 * 512 + x][1];
    // Pixels a few texels from the edge match those far from it, on both sides.
    for (near, far) in [(250, 120), (230, 120), (262, 400), (282, 400)] {
        assert!(
            (at(near) - at(far)).abs() < 0.03,
            "halo at x = {near}: {} vs {} far from the edge",
            at(near),
            at(far)
        );
    }
}

/// The displayed neutral patch of this scene value under a grade.
fn graded(develop: &mut Develop, scene: f32, grading: Grading) -> [f32; 3] {
    neutral_view(develop, scene, |shot| Adjustments { grading, ..Adjustments::as_shot(Some(shot)) })
}

fn display_luminance(color: [f32; 3]) -> f32 {
    let weights = color::display_luma();
    (0..3).map(|i| weights[i] as f32 * color[i]).sum()
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn grading_tints_its_own_range_at_constant_brightness() {
    let mut develop = Develop::new().unwrap();
    let blue = Tint { hue: 240.0, saturation: 1.0, luminance: 0.0 };
    let shadows = Grading { shadows: blue, ..Grading::default() };
    // Deep shadow, midtone and bright, in the working space.
    let [dark, middle, bright] = [0.008_f32, 0.09, 2.0];
    for scene in [dark, middle, bright] {
        let plain = graded(&mut develop, scene, Grading::default());
        let tinted = graded(&mut develop, scene, shadows);
        // Brightness holds, whatever the hue.
        let (a, b) = (display_luminance(plain), display_luminance(tinted));
        assert!((a - b).abs() < 1e-3 + 0.02 * a, "scene {scene}: luminance {a} became {b}");
        let lean = tinted[2] - tinted[0];
        if scene == dark {
            assert!(lean > 0.2 * a, "the shadows turn blue: {tinted:?}");
        } else {
            assert!(lean.abs() < 5e-3, "scene {scene} is not shadow and stays gray: {tinted:?}");
        }
    }
    // The highlights wheel reaches only the bright patch.
    let highlights = Grading { highlights: blue, ..Grading::default() };
    let shown = graded(&mut develop, bright, highlights);
    assert!(shown[2] > shown[0] + 0.05, "{shown:?}");
    let shown = graded(&mut develop, dark, highlights);
    assert!((shown[2] - shown[0]).abs() < 2e-3, "{shown:?}");
    // Black stays black under any tint.
    let black = graded(&mut develop, 0.0, shadows);
    assert!(black.iter().all(|&c| c == 0.0), "{black:?}");
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn grading_luminance_and_balance_move_the_right_tones() {
    let mut develop = Develop::new().unwrap();
    let up = Tint { luminance: 1.0, ..Tint::default() };
    let shadows = Grading { shadows: up, ..Grading::default() };
    let dark = 0.008_f32;
    let expected = tone(dark * super::grading::LUMINANCE_STOPS.exp2());
    let shown = graded(&mut develop, dark, shadows);
    assert!((shown[1] - expected).abs() < 1e-3 + 0.02 * expected, "{shown:?} != {expected}");
    // Bright tones are not shadows.
    let bright = graded(&mut develop, 2.0, shadows);
    assert!((bright[1] - tone(2.0)).abs() < 4e-3, "{bright:?}");
    // Balance toward the shadows (negative) raises the shadow range up into the midtones.
    let middle = 0.18_f32;
    let before = graded(&mut develop, middle, shadows)[1];
    let after = graded(&mut develop, middle, Grading { balance: -1.0, ..shadows })[1];
    assert!(after > before + 0.02, "{after} vs {before}");
}

#[test]
fn no_grading_luminance_inverts_the_tone_order() {
    let smooth = |a: f64, b: f64, x: f64| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let stops = f64::from(super::grading::LUMINANCE_STOPS);
    for blending in [0.0, 0.5, 1.0] {
        let (low, high, width) = Grading { blending, ..Grading::default() }.ranges();
        let (low, high, width) = (f64::from(low), f64::from(high), f64::from(width));
        for corner in 0..27 {
            let amount = |k: u32| (f64::from(corner / 3u32.pow(k) % 3) - 1.0) * stops;
            let mut last = f64::MIN;
            for i in 0..=2000 {
                let s = -8.0 + f64::from(i) * 0.008;
                let shadows = 1.0 - smooth(low - width / 2.0, low + width / 2.0, s);
                let highlights = smooth(high - width / 2.0, high + width / 2.0, s);
                let midtones = (1.0 - shadows - highlights).max(0.0);
                let out = s + shadows * amount(0) + midtones * amount(1) + highlights * amount(2);
                assert!(out >= last - 1e-9, "blending {blending} corner {corner} inverts near {s}");
                last = out;
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_global_grade_reaches_every_tone_and_adds_to_the_ranges() {
    let mut develop = Develop::new().unwrap();
    let blue = Tint { hue: 240.0, saturation: 1.0, luminance: 0.0 };
    let global = Grading { global: blue, ..Grading::default() };
    for scene in [0.008_f32, 0.09, 2.0] {
        let plain = graded(&mut develop, scene, Grading::default());
        let tinted = graded(&mut develop, scene, global);
        let (a, b) = (display_luminance(plain), display_luminance(tinted));
        assert!((a - b).abs() < 1e-3 + 0.02 * a, "scene {scene}: luminance {a} became {b}");
        assert!(tinted[2] - tinted[0] > 0.1 * a, "scene {scene} turns blue: {tinted:?}");
    }
    // Global luminance moves every tone by the same number of stops, on top of a range's own.
    let up = Tint { luminance: 1.0, ..Tint::default() };
    let both = Grading { global: up, shadows: up, ..Grading::default() };
    let stops = super::grading::LUMINANCE_STOPS;
    let dark = graded(&mut develop, 0.008, both)[1];
    assert!((dark - tone(0.008 * (2.0 * stops).exp2())).abs() < 1e-3, "{dark}");
    let bright = graded(&mut develop, 2.0, both)[1];
    assert!((bright - tone(2.0 * stops.exp2())).abs() < 4e-3, "{bright}");
}

/// The CPU statement of a profile's extra curve on the base curve, in encoded values.
fn profile_curve(profile: Profile, encoded: f32) -> f32 {
    let [gamma, contrast] = profile.curve();
    let shifted = encoded.powf(gamma);
    shifted.powf(contrast) / (shifted.powf(contrast) + (1.0 - shifted).powf(contrast))
}

#[test]
fn each_profile_curve_keeps_black_and_white_and_never_inverts() {
    for profile in [Profile::Standard, Profile::HighContrast] {
        let values: Vec<f32> = (0..=100).map(|i| profile_curve(profile, i as f32 / 100.0)).collect();
        assert!(values[0] == 0.0 && (values[100] - 1.0).abs() < 1e-6, "{profile:?}");
        assert!(values.windows(2).all(|pair| pair[1] > pair[0]), "{profile:?}");
    }
    assert!(profile_curve(Profile::HighContrast, 0.2) < 0.17);
    assert!(profile_curve(Profile::HighContrast, 0.8) > 0.82);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_high_contrast_profile_follows_its_curve() {
    let mut develop = Develop::new().unwrap();
    let srgb = |v: f32| {
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    for scene in [0.01_f32, 0.05, 0.18, 0.6] {
        let drawn = |profile, develop: &mut Develop| {
            neutral_view(develop, scene, |white| Adjustments { profile, ..Adjustments::as_shot(Some(white)) })
        };
        // The as-shot color noise reduction is not applied here, and a flat patch has none to remove.
        let standard = drawn(Profile::Standard, &mut develop)[1];
        let strong = drawn(Profile::HighContrast, &mut develop)[1];
        let expected = profile_curve(Profile::HighContrast, srgb(standard));
        assert!((srgb(strong) - expected).abs() < 3e-3, "at {scene}: {} != {expected}", srgb(strong));
    }
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn a_turned_and_cropped_view_is_the_same_pixels_moved() {
    use super::geometry::Rect;
    // A gray that rises to the right and, faster, downward, so every corner differs.
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(128, 64, |x, y, _| 0.05 + 0.002 * x as f32 + 0.008 * y as f32)).unwrap();
    let shot = develop.as_shot_white().unwrap();
    let render = |develop: &Develop, edit: &dyn Fn(&mut Adjustments), size: [u32; 2]| {
        let mut adjust = Adjustments::as_shot(Some(shot));
        edit(&mut adjust);
        let center = [size[0] as f32 / 2.0, size[1] as f32 / 2.0];
        draw(develop, &View { viewport: size, center, zoom: 1.0, adjust })
    };
    let plain = render(&develop, &|_| {}, [120, 56]);
    let at = |x: usize, y: usize| plain[y * 120 + x][0];
    let close = |a: f32, b: f32| assert!((a - b).abs() < 2e-3, "{a} != {b}");

    let turned = render(&develop, &|a| a.geometry.rotate_right(), [56, 120]);
    let mirrored = render(&develop, &|a| a.geometry.flip_horizontal(), [120, 56]);
    let upended = render(&develop, &|a| a.geometry.flip_vertical(), [120, 56]);
    let cropped = render(&develop, &|a| a.geometry.crop = Rect { x: 0.25, y: 0.5, w: 0.5, h: 0.5 }, [60, 28]);
    for (x, y) in [(8_usize, 8_usize), (100, 20), (40, 50)] {
        close(turned[x * 56 + (55 - y)][0], at(x, y));
        close(mirrored[y * 120 + (119 - x)][0], at(x, y));
        close(upended[(55 - y) * 120 + x][0], at(x, y));
    }
    close(cropped[0][0], at(30, 28));
    close(cropped[27 * 60 + 59][0], at(89, 55));

    // A straightened view has no empty corners, and its middle is still the middle.
    let mut adjust = Adjustments::as_shot(Some(shot));
    adjust.geometry.straighten = 12.0;
    let size = adjust.geometry.frame([120, 56]).size;
    assert!(size[0] < 120 && size[1] < 56, "{size:?}");
    let straightened = render(&develop, &|a| a.geometry.straighten = 12.0, size);
    for pixel in &straightened {
        assert!(pixel[0] > 0.02, "an empty corner: {pixel:?}");
    }
    let middle = straightened[(size[1] / 2 * size[0] + size[0] / 2) as usize][0];
    assert!((middle - at(60, 28)).abs() < 0.03, "{middle} != {}", at(60, 28));
}
