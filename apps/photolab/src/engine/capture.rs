//! Render the display pass to an 8-bit image, with no window: for command-line captures and for
//! looking at what the engine produces.
use std::time::Duration;

use anyhow::{Context as _, Result};
use xgpui_color::{RgbDefinition, RgbSpace};
use xgpui_gpu_interop::wgpu;

use super::{
    color,
    gpu::{Develop, View},
};

/// Half-precision float bits to `f32`.
pub fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1. } else { -1. };
    let exponent = ((bits >> 10) & 31) as i32;
    let fraction = (bits & 1023) as f32;
    sign * if exponent == 0 {
        fraction * 2f32.powi(-24)
    } else {
        (1. + fraction / 1024.) * 2f32.powi(exponent - 15)
    }
}

/// The sRGB transfer function.
fn srgb_encode(linear: f32) -> f32 {
    let c = linear.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

pub struct Capture {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA, 8 bits per channel, sRGB.
    pub rgba: Vec<u8>,
}

/// Draw `view` and read it back. The surface is linear Display P3; the capture is sRGB, so colors
/// outside sRGB are clipped (the clip is per channel, a plain clamp).
pub fn render(develop: &Develop, view: &View) -> Result<Capture> {
    let [width, height] = view.viewport;
    anyhow::ensure!(width > 0 && height > 0, "the capture size must not be zero");
    let device = develop.device();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("photolab capture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let command = develop.encode(&texture, view)?;
    let row = (width * 8).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("photolab capture readback"),
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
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
    device
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(Duration::from_secs(60)) })
        .context("waiting for the capture")?;
    receiver.recv().context("the capture readback was dropped")?.context("mapping the capture")?;
    let data = buffer.slice(..).get_mapped_range()?.to_vec();

    let to_srgb = RgbDefinition::linear_space(RgbSpace::DisplayP3)
        .linear_to_linear_matrix(&RgbDefinition::linear_space(RgbSpace::Srgb));
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let offset = (y * row + x * 8) as usize;
            let p3: [f64; 3] = std::array::from_fn(|i| {
                f64::from(half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]])))
            });
            let srgb = color::mul_vec(to_srgb, p3);
            rgba.extend(srgb.map(|c| (srgb_encode(c as f32) * 255.0).round() as u8));
            rgba.push(255);
        }
    }
    Ok(Capture { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_decodes_known_values() {
        assert_eq!(half(0x0000), 0.0);
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(half(0x3800), 0.5);
        assert!((half(0x0001) - 2f32.powi(-24)).abs() < 1e-12);
    }

    #[test]
    fn srgb_encoding_hits_its_fixed_points() {
        assert_eq!(srgb_encode(0.0), 0.0);
        assert!((srgb_encode(1.0) - 1.0).abs() < 1e-6);
        assert!((srgb_encode(0.18) - 0.4614).abs() < 1e-3);
        assert_eq!(srgb_encode(-1.0), 0.0);
        assert!((srgb_encode(9.0) - 1.0).abs() < 1e-6);
    }
}
