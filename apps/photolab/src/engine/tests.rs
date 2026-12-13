mod colorchecker;
mod demosaic;
mod denoise;
mod geometry;
mod grading;
mod histogram;
mod lens;
mod mask;
mod presence;
mod saturation;
mod tone;

use std::time::Duration;

use xgpui_gpu_interop::wgpu;

use super::capture::half;

use super::{
    color,
    decode::{self, RawFrame},
    adjust::{Adjustments, Profile, WhiteBalance},
    gpu::{
        DemosaicMethod, Develop, View, demosaic_shader, display_shader, histogram_shader, mip_shader, probe_shader,
        refine_shader,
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
    validate(&probe_shader());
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
    let view = View { viewport: [16, 16], center: [12.0, 12.0], zoom: 1.0, adjust, overlay: None };
    draw(develop, &view)[8 * 16 + 8]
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

fn histogram(develop: &Develop, adjust: Adjustments) -> Histogram {
    develop.start_histogram(adjust).unwrap().wait().unwrap()
}

/// The bin holding most of a channel's pixels.
fn peak_bin(histogram: &Histogram, channel: usize) -> usize {
    (0..BINS).max_by_key(|&bin| histogram.channels[channel][bin]).unwrap()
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
