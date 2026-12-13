//! The GPU pipeline: demosaic into a working texture, then a display pass into any target texture.
use anyhow::{Context as _, Result, ensure};
use bytemuck::{Pod, Zeroable};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use xgpui_color::cct::Cct;
use xgpui_gpu_interop::{WgpuSurfaceTarget, wgpu};

use super::{
    adjust::{Adjustments, WhiteBalance, contrast_exponent, saturation_gain, tint_from_duv},
    color,
    decode::RawFrame,
    dehaze,
    denoise::{self, Denoiser},
    geometry::Orientation,
    grading::{self, Tint},
    histogram::{BINS, CHANNELS, Histogram},
    lens::WarpUniform,
    mask::{self, ColorTarget, KEY_LIGHT_FULL, KEY_LIGHT_SLOT, KeyLight, MAX_TARGETS},
};

#[cfg(target_os = "macos")]
const BACKEND: wgpu::Backends = wgpu::Backends::METAL;
#[cfg(target_os = "linux")]
const BACKEND: wgpu::Backends = wgpu::Backends::VULKAN;
#[cfg(target_os = "windows")]
const BACKEND: wgpu::Backends = wgpu::Backends::DX12;

const WORKING_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The mip level whose texels are the patches the dehaze airlight is measured over (64 pixels).
const DEHAZE_PATCH_LEVEL: u32 = 6;

mod display;
mod load;
mod pipelines;

pub use display::Probe;
use display::{HistogramPass, PROBE_SIZE, ProbePass, ViewParams};

pub fn demosaic_shader() -> &'static str {
    include_str!("../shaders/demosaic.wgsl")
}

/// The display pass: the shared grade, then the viewport pass.
pub fn display_shader() -> String {
    format!("{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/display.wgsl"))
}

/// The histogram pass: the same shared grade, then 256-bin counting.
pub fn histogram_shader() -> String {
    format!("{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/histogram.wgsl"))
}

/// The probe pass: the same shared grade, then one pixel's color as a color target measures it.
pub fn probe_shader() -> String {
    format!("{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/probe.wgsl"))
}

pub fn refine_shader() -> &'static str {
    include_str!("../shaders/refine.wgsl")
}

/// The refinement passes, in order, each with the texture pair it reads and writes: 0 is dark level 0
/// into the first scratch texture, 1 is first into second, 2 is second into first.
const REFINE_PASSES: [(&str, usize); 10] = [
    ("min_h", 0),
    ("min_v", 1),
    ("max_h", 2),
    ("max_v", 1),
    ("moments", 2),
    ("box_h", 1),
    ("box_v", 2),
    ("coefficients", 1),
    ("box_h", 2),
    ("box_v", 1),
];

pub fn mip_shader() -> &'static str {
    include_str!("../shaders/mip.wgsl")
}

/// How the Bayer mosaic becomes RGB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DemosaicMethod {
    /// Average of the nearest samples of each color. Soft, with color fringes at edges.
    Bilinear,
    /// Malvar-He-Cutler gradient-corrected linear interpolation (5x5 filters).
    #[default]
    Mhc,
}

impl DemosaicMethod {
    fn code(self) -> u32 {
        match self {
            Self::Bilinear => 0,
            Self::Mhc => 1,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DemosaicParams {
    origin: [u32; 2],
    size: [u32; 2],
    sensor: [u32; 2],
    method: u32,
    pad: u32,
    cfa: [u32; 4],
    black: [f32; 4],
    range: [f32; 4],
}

/// What the display pass shows: a window onto the working image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Target size in pixels.
    pub viewport: [u32; 2],
    /// Pixel of the cropped, turned result at the center of the viewport.
    pub center: [f32; 2],
    /// Target pixels per image pixel.
    pub zoom: f32,
    pub adjust: Adjustments,
    /// Show a color target's mask on the photo. Only the display pass shows it.
    pub overlay: Option<Overlay>,
}

/// How a color target's mask is shown on the photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overlay {
    /// The target's slot: its mask's edge is outlined.
    pub slot: usize,
    /// The X-ray: also dim what lies outside the mask.
    pub xray: bool,
}

struct Loaded {
    /// Owns the texture the bind groups' views point into; read directly by tests.
    #[cfg_attr(not(test), allow(dead_code))]
    working: wgpu::Texture,
    params: DemosaicParams,
    params_buffer: wgpu::Buffer,
    demosaic_bind: wgpu::BindGroup,
    /// One bind group per mip step: level `i` to level `i + 1`.
    mip_binds: Vec<wgpu::BindGroup>,
    /// The dark-channel pyramid, built from the working image's mip level `dark_base`.
    dark: wgpu::Texture,
    dark_base: u32,
    dark_init_bind: wgpu::BindGroup,
    dark_down_binds: Vec<wgpu::BindGroup>,
    /// The guided filter's result, and its three texture pairs (see `REFINE_PASSES`). The texture is
    /// read directly only by tests.
    #[cfg_attr(not(test), allow(dead_code))]
    refined: wgpu::Texture,
    refine_binds: [wgpu::BindGroup; 3],
    /// The haze color (camera RGB) and its mean; the mean is 0 when no airlight was found.
    airlight: [f32; 4],
    method: DemosaicMethod,
    /// The sensor data as decoded, kept so it can be denoised again.
    mosaic: wgpu::Texture,
    sensor: denoise::Sensor,
    denoise: denoise::Strength,
    display_bind: wgpu::BindGroup,
    histogram_bind: wgpu::BindGroup,
    probe_bind: wgpu::BindGroup,
    /// Image pixels per counted cell, in each direction: about a megapixel of the whole image.
    histogram_scale: f32,
    size: [u32; 2],
    calibration: color::Calibration,
    neutral: [f64; 3],
    /// Camera RGB to the linear Rec.2020 working space, with the as-shot white balance.
    camera_to_working: color::Matrix,
    warp: Option<WarpUniform>,
    /// The working image's offset inside the active area.
    crop_origin: [f32; 2],
    as_shot: Option<(Cct, WhiteBalance)>,
    orientation: Orientation,
}

pub struct Develop {
    device: wgpu::Device,
    queue: wgpu::Queue,
    demosaic: wgpu::ComputePipeline,
    demosaic_layout: wgpu::BindGroupLayout,
    mip: wgpu::ComputePipeline,
    dark_init: wgpu::ComputePipeline,
    dark_init_layout: wgpu::BindGroupLayout,
    refine_layout: wgpu::BindGroupLayout,
    /// One pipeline per entry of `REFINE_PASSES`.
    refine: Vec<wgpu::ComputePipeline>,
    min_down: wgpu::ComputePipeline,
    mip_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    display: wgpu::RenderPipeline,
    display_layout: wgpu::BindGroupLayout,
    view_buffer: wgpu::Buffer,
    histogram: HistogramPass,
    probe: ProbePass,
    denoiser: Denoiser,
    loaded: Option<Loaded>,
    lost: Arc<AtomicBool>,
}

impl Develop {
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The cropped image size, once a frame is loaded.
    pub fn image_size(&self) -> Option<[u32; 2]> {
        self.loaded.as_ref().map(|loaded| loaded.size)
    }

    /// The white balance the file was shot with, as the sliders show it. `None` when it cannot be
    /// expressed as a color temperature.
    pub fn as_shot_white(&self) -> Option<WhiteBalance> {
        self.loaded.as_ref()?.as_shot.map(|(_, white)| white)
    }

    /// The orientation the loaded file asks to be shown in.
    pub fn orientation(&self) -> Orientation {
        self.loaded.as_ref().map_or_else(Orientation::default, |loaded| loaded.orientation)
    }

    /// Whether the loaded file carries a lens correction the pipeline can apply.
    pub fn has_lens_correction(&self) -> bool {
        self.loaded.as_ref().is_some_and(|loaded| loaded.warp.is_some())
    }
}
