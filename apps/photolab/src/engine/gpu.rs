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
    adjust::{Adjustments, WhiteBalance, tint_from_duv},
    color,
    decode::RawFrame,
    dehaze,
    denoise::{self, Denoiser},
    geometry::Orientation,
    grading,
    histogram::{BINS, CHANNELS, Histogram},
    lens::WarpUniform,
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

pub fn demosaic_shader() -> &'static str {
    include_str!("shaders/demosaic.wgsl")
}

/// The display pass: the shared grade, then the viewport pass.
pub fn display_shader() -> String {
    format!("{}\n{}", include_str!("shaders/common.wgsl"), include_str!("shaders/display.wgsl"))
}

/// The histogram pass: the same shared grade, then 256-bin counting.
pub fn histogram_shader() -> String {
    format!("{}\n{}", include_str!("shaders/common.wgsl"), include_str!("shaders/histogram.wgsl"))
}

pub fn refine_shader() -> &'static str {
    include_str!("shaders/refine.wgsl")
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
    include_str!("shaders/mip.wgsl")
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

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewParams {
    viewport: [f32; 2],
    image: [f32; 2],
    center: [f32; 2],
    zoom: f32,
    exposure: f32,
    to_display: [[f32; 4]; 3],
    background: [f32; 4],
    camera_to_working: [[f32; 4]; 3],
    wb: [[f32; 4]; 3],
    /// Working-space luma weights in xyz; w is the saturation gain.
    luma_saturation: [f32; 4],
    /// Display-space (linear Display P3) luma weights in xyz.
    display_luma: [f32; 4],
    /// Shadows, highlights, black point, white point.
    tone_zones: [f32; 4],
    /// Texture, clarity, dehaze.
    presence: [f32; 4],
    /// Luma of a camera-RGB pixel, as weights on camera RGB.
    camera_luma: [f32; 4],
    /// The haze color in camera RGB; w is its mean, 0 when there is none.
    airlight: [f32; 4],
    /// 1 / the as-shot neutral: camera RGB to white balanced.
    balance: [f32; 4],
    contrast: f32,
    vibrance: f32,
    /// The profile's gamma and S-curve exponent.
    profile: [f32; 2],
    /// The lens correction: see the shader's `View`.
    warp: [[f32; 4]; 6],
    warp_geometry: [f32; 4],
    crop_origin: [f32; 4],
    /// The crop and rotation: see the shader's `View`.
    frame_matrix: [f32; 4],
    frame_offset: [f32; 4],
    /// Color grading: see the shader's `View`.
    grade: [[f32; 4]; 4],
    grade_edges: [f32; 4],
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

/// The histogram pass's own pipeline and buffers: its grade parameters must not share the display
/// pass's uniform buffer, since both are written before one submission.
struct HistogramPass {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    bins: wgpu::Buffer,
}

/// A histogram on its way back from the GPU. `wait` blocks, so call it off the UI thread.
pub struct HistogramJob {
    device: wgpu::Device,
    staging: wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
}

impl HistogramJob {
    pub fn wait(self) -> Result<Histogram> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.staging.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(self.submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .context("waiting for the histogram")?;
        receiver.recv().context("the histogram readback was dropped")?.context("mapping the histogram")?;
        let counts: Vec<u32> = bytemuck::cast_slice(&self.staging.slice(..).get_mapped_range()?).to_vec();
        Histogram::from_flat(&counts).context("unexpected histogram size")
    }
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
    denoiser: Denoiser,
    loaded: Option<Loaded>,
    lost: Arc<AtomicBool>,
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl Develop {
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: BACKEND,
            flags: Default::default(),
            backend_options: Default::default(),
            memory_budget_thresholds: Default::default(),
            display: None,
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .context("no compatible wgpu adapter")?;
        // The adapter's real limits: the defaults cap a 2D texture at 8192 px, below a 60 MP sensor.
        let (device, queue) = WgpuSurfaceTarget::request_device_with_limits(&adapter, adapter.limits())?;
        Self::with_device(device, queue)
    }

    pub fn with_device(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self> {
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);

        let demosaic_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photolab demosaic"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: WORKING_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("photolab demosaic"),
            source: wgpu::ShaderSource::Wgsl(demosaic_shader().into()),
        });
        let demosaic = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("photolab demosaic"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("photolab demosaic"),
                bind_group_layouts: &[Some(&demosaic_layout)],
                immediate_size: 0,
            })),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let display_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photolab display"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photolab mip"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: WORKING_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let mip_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("photolab mip"),
            source: wgpu::ShaderSource::Wgsl(mip_shader().into()),
        });
        let mip = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("photolab mip"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("photolab mip"),
                bind_group_layouts: &[Some(&mip_layout)],
                immediate_size: 0,
            })),
            module: &mip_module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let mip_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("photolab dark channel"),
            bind_group_layouts: &[Some(&mip_layout)],
            immediate_size: 0,
        });
        let dark_pipeline = |entry: &'static str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&mip_pipeline_layout),
                module: &mip_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        // The first step also takes the white balance of the file.
        let dark_init_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photolab dark channel start"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: WORKING_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                uniform_entry(2, wgpu::ShaderStages::COMPUTE),
            ],
        });
        let dark_init = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("dark_init"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("photolab dark channel start"),
                bind_group_layouts: &[Some(&dark_init_layout)],
                immediate_size: 0,
            })),
            module: &mip_module,
            entry_point: Some("dark_init"),
            compilation_options: Default::default(),
            cache: None,
        });
        let min_down = dark_pipeline("min_down");
        let refine_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photolab dehaze refinement"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let refine_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("photolab dehaze refinement"),
            source: wgpu::ShaderSource::Wgsl(refine_shader().into()),
        });
        let refine_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("photolab dehaze refinement"),
            bind_group_layouts: &[Some(&refine_layout)],
            immediate_size: 0,
        });
        let refine = REFINE_PASSES
            .iter()
            .map(|&(entry, _)| {
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&refine_pipeline_layout),
                    module: &refine_module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .collect();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("photolab working"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("photolab display"),
            source: wgpu::ShaderSource::Wgsl(display_shader().into()),
        });
        let display = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("photolab display"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("photolab display"),
                bind_group_layouts: &[Some(&display_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let histogram = {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("photolab histogram"),
                entries: &[
                    uniform_entry(0, wgpu::ShaderStages::COMPUTE),
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("photolab histogram"),
                source: wgpu::ShaderSource::Wgsl(histogram_shader().into()),
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("photolab histogram"),
                layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("photolab histogram"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                })),
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
            HistogramPass {
                pipeline,
                layout,
                params: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("photolab histogram params"),
                    size: std::mem::size_of::<ViewParams>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                bins: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("photolab histogram bins"),
                    size: (BINS * CHANNELS * 4) as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
            }
        };
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab view"),
            size: std::mem::size_of::<ViewParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let denoiser = Denoiser::new(&device);
        if let Some(error) = pollster::block_on(errors.pop()) {
            anyhow::bail!("photolab pipelines: {error}");
        }
        Ok(Self {
            device,
            queue,
            demosaic,
            demosaic_layout,
            mip,
            dark_init,
            dark_init_layout,
            refine_layout,
            refine,
            min_down,
            mip_layout,
            sampler,
            display,
            display_layout,
            view_buffer,
            histogram,
            denoiser,
            loaded: None,
            lost,
        })
    }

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

    /// Upload a frame and demosaic it into the working texture. Replaces any earlier frame.
    pub fn load(&mut self, frame: &RawFrame) -> Result<()> {
        ensure!(!self.lost.load(Ordering::Acquire), "the GPU device was lost; restart photolab");
        let limit = self.device.limits().max_texture_dimension_2d;
        ensure!(
            frame.width <= limit && frame.height <= limit,
            "the {}x{} sensor exceeds this GPU's {limit} px texture limit",
            frame.width,
            frame.height
        );
        let [x, y, w, h] = frame.crop;
        // The camera matrix for the light the shot was taken in.
        let xyz_to_cam = frame.calibration.for_neutral(frame.neutral);
        let camera_to_working = color::camera_to_working(xyz_to_cam, frame.neutral)?;
        let params = DemosaicParams {
            origin: [x, y],
            size: [w, h],
            sensor: [frame.width, frame.height],
            method: DemosaicMethod::default().code(),
            pad: 0,
            cfa: frame.cfa,
            black: frame.black,
            range: frame.black.map(|black| (frame.white - black).max(1.0)),
        };
        let params_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab demosaic params"),
            size: std::mem::size_of::<DemosaicParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

        let mosaic = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photolab mosaic"),
            size: wgpu::Extent3d { width: frame.width, height: frame.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            mosaic.as_image_copy(),
            bytemuck::cast_slice(&frame.samples),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 2),
                rows_per_image: Some(frame.height),
            },
            mosaic.size(),
        );
        let levels = w.max(h).ilog2() + 1;
        let working = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photolab working"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: WORKING_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let level_view = |level: u32| {
            working.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let demosaic_bind = self.demosaic_bind(&params_buffer, &mosaic, &level_view(0));
        let mip_binds = (0..levels - 1)
            .map(|level| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("photolab mip"),
                    layout: &self.mip_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&level_view(level)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&level_view(level + 1)),
                        },
                    ],
                })
            })
            .collect();
        // The dark-channel pyramid starts at an eighth of the working image (the minimum over each 8 x 8
        // block of source pixels) and halves from there.
        let dark_base = 3.min(levels - 1);
        let (dw, dh) = ((w >> dark_base).max(1), (h >> dark_base).max(1));
        let dark_levels = dw.max(dh).ilog2() + 1;
        let dark = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photolab dark channel"),
            size: wgpu::Extent3d { width: dw, height: dh, depth_or_array_layers: 1 },
            mip_level_count: dark_levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: WORKING_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let dark_level = |level: u32| {
            dark.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let step_bind = |src: &wgpu::TextureView, dst: &wgpu::TextureView| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("photolab dark channel"),
                layout: &self.mip_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(dst) },
                ],
            })
        };
        let balance = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab dark channel balance"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gains = [1.0 / frame.neutral[0], 1.0 / frame.neutral[1], 1.0 / frame.neutral[2], 0.0].map(|g| g as f32);
        self.queue.write_buffer(&balance, 0, bytemuck::cast_slice(&gains));
        let dark_init_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photolab dark channel start"),
            layout: &self.dark_init_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&level_view(0)) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&dark_level(0)) },
                wgpu::BindGroupEntry { binding: 2, resource: balance.as_entire_binding() },
            ],
        });
        let dark_down_binds: Vec<wgpu::BindGroup> =
            (0..dark_levels - 1).map(|level| step_bind(&dark_level(level), &dark_level(level + 1))).collect();
        let scratch = |label: &str| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: dw, height: dh, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let (first, refined) = (scratch("photolab refine scratch"), scratch("photolab refined dark channel"));
        let first_view = first.create_view(&Default::default());
        let refined_view = refined.create_view(&Default::default());
        let pair = |src: &wgpu::TextureView, dst: &wgpu::TextureView| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("photolab dehaze refinement"),
                layout: &self.refine_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(dst) },
                ],
            })
        };
        let refine_binds = [
            pair(&dark_level(0), &first_view),
            pair(&first_view, &refined_view),
            pair(&refined_view, &first_view),
        ];
        let display_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photolab display"),
            layout: &self.display_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.view_buffer.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&working.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&refined_view) },
            ],
        });
        // Count about a megapixel: the coarsest mip level that still has that many pixels or fewer.
        let histogram_level = (0..levels)
            .find(|&level| (w >> level).max(1) * (h >> level).max(1) <= 1_500_000)
            .unwrap_or(levels - 1);
        let histogram_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photolab histogram"),
            layout: &self.histogram.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.histogram.params.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&working.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&refined_view) },
                wgpu::BindGroupEntry { binding: 4, resource: self.histogram.bins.as_entire_binding() },
            ],
        });
        let as_shot = color::as_shot_cct(xyz_to_cam, frame.neutral)
            .ok()
            .map(|cct| (cct, WhiteBalance { temperature: cct.kelvin() as f32, tint: tint_from_duv(cct.duv()) }));
        let mut loaded = Loaded {
            working,
            params,
            params_buffer,
            demosaic_bind,
            mip_binds,
            dark,
            dark_base,
            dark_init_bind,
            dark_down_binds,
            refined,
            refine_binds,
            airlight: [0.0; 4],
            method: DemosaicMethod::default(),
            mosaic,
            sensor: denoise::Sensor {
                size: [frame.width, frame.height],
                cfa: frame.cfa,
                black: frame.black,
                white: frame.white,
                noise: frame.noise,
            },
            denoise: denoise::Strength::default(),
            display_bind,
            histogram_bind,
            histogram_scale: (1u32 << histogram_level) as f32,
            size: [w, h],
            calibration: frame.calibration,
            neutral: frame.neutral,
            camera_to_working,
            warp: frame.lens.warp.as_ref().map(|warp| warp.uniform([frame.active[2], frame.active[3]])),
            crop_origin: [x.saturating_sub(frame.active[0]) as f32, y.saturating_sub(frame.active[1]) as f32],
            as_shot,
            orientation: frame.orientation,
        };
        self.queue.submit([self.encode_develop(&loaded)]);
        loaded.airlight = self.estimate_airlight(&loaded, levels);
        self.loaded = Some(loaded);
        Ok(())
    }

    fn demosaic_bind(
        &self,
        params: &wgpu::Buffer,
        mosaic: &wgpu::Texture,
        target: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photolab demosaic"),
            layout: &self.demosaic_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mosaic.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(target) },
            ],
        })
    }

    /// Reduce noise in the sensor data and develop it again. Does nothing when `strength` is what is
    /// already applied.
    pub fn set_denoise(&mut self, strength: denoise::Strength) -> Result<()> {
        let Some(mut loaded) = self.loaded.take() else {
            return Ok(());
        };
        let result = self.apply_denoise(&mut loaded, strength);
        self.loaded = Some(loaded);
        result
    }

    fn apply_denoise(&self, loaded: &mut Loaded, strength: denoise::Strength) -> Result<()> {
        if loaded.denoise == strength {
            return Ok(());
        }
        let denoised = if strength.is_off() {
            None
        } else {
            let (texture, command) =
                self.denoiser.run(&self.device, &self.queue, &loaded.mosaic, loaded.sensor, strength)?;
            self.queue.submit([command]);
            Some(texture)
        };
        let target = loaded
            .working
            .create_view(&wgpu::TextureViewDescriptor { mip_level_count: Some(1), ..Default::default() });
        loaded.demosaic_bind =
            self.demosaic_bind(&loaded.params_buffer, denoised.as_ref().unwrap_or(&loaded.mosaic), &target);
        self.queue.submit([self.encode_develop(loaded)]);
        loaded.denoise = strength;
        Ok(())
    }

    /// Demosaic into the working texture's base level, then rebuild the rest of its mip chain.
    fn encode_develop(&self, loaded: &Loaded) -> wgpu::CommandBuffer {
        let [w, h] = loaded.size;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.demosaic);
            pass.set_bind_group(0, &loaded.demosaic_bind, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        for (level, bind) in loaded.mip_binds.iter().enumerate() {
            let (mw, mh) = ((w >> (level + 1)).max(1), (h >> (level + 1)).max(1));
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.mip);
            pass.set_bind_group(0, bind, &[]);
            pass.dispatch_workgroups(mw.div_ceil(8), mh.div_ceil(8), 1);
        }
        // The dark-channel pyramid, from the mip level it starts at.
        let (dw, dh) = ((w >> loaded.dark_base).max(1), (h >> loaded.dark_base).max(1));
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.dark_init);
            pass.set_bind_group(0, &loaded.dark_init_bind, &[]);
            pass.dispatch_workgroups(dw.div_ceil(8), dh.div_ceil(8), 1);
        }
        for (level, bind) in loaded.dark_down_binds.iter().enumerate() {
            let (mw, mh) = ((dw >> (level + 1)).max(1), (dh >> (level + 1)).max(1));
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.min_down);
            pass.set_bind_group(0, bind, &[]);
            pass.dispatch_workgroups(mw.div_ceil(8), mh.div_ceil(8), 1);
        }
        for (pipeline, &(_, pair)) in self.refine.iter().zip(&REFINE_PASSES) {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &loaded.refine_binds[pair], &[]);
            pass.dispatch_workgroups(dw.div_ceil(8), dh.div_ceil(8), 1);
        }
        encoder.finish()
    }

    /// The refined dark channel's lines, `(a, b, _, _)` per texel, and the grid's width.
    #[cfg(test)]
    pub fn refined_lines(&self) -> (u32, Vec<[f32; 4]>) {
        let texture = &self.loaded.as_ref().expect("a loaded frame").refined;
        let (width, height) = (texture.width(), texture.height());
        let row = (width * 16).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("refined readback"),
            size: u64::from(row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            texture.size(),
        );
        let submission = self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
            .unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        let values: &[f32] = bytemuck::cast_slice(&data);
        let stride = row as usize / 4;
        let lines = (0..height as usize)
            .flat_map(|y| (0..width as usize).map(move |x| (x, y)))
            .map(|(x, y)| std::array::from_fn(|i| values[y * stride + x * 4 + i]))
            .collect();
        (width, lines)
    }

    #[cfg(test)]
    pub fn airlight(&self) -> Option<[f32; 4]> {
        self.loaded.as_ref().map(|loaded| loaded.airlight)
    }

    #[cfg(test)]
    pub fn demosaic_method(&self) -> Option<DemosaicMethod> {
        self.loaded.as_ref().map(|loaded| loaded.method)
    }

    /// Change how the loaded frame is demosaiced and develop it again from the retained mosaic.
    pub fn set_demosaic(&mut self, method: DemosaicMethod) -> Result<()> {
        ensure!(!self.lost.load(Ordering::Acquire), "the GPU device was lost; restart photolab");
        let loaded = self.loaded.as_mut().context("no image loaded")?;
        if loaded.method == method {
            return Ok(());
        }
        loaded.method = method;
        loaded.params.method = method.code();
        self.queue.write_buffer(&loaded.params_buffer, 0, bytemuck::bytes_of(&loaded.params));
        let loaded = self.loaded.as_ref().expect("checked above");
        self.queue.submit([self.encode_develop(loaded)]);
        let levels = loaded.working.mip_level_count();
        let airlight = self.estimate_airlight(loaded, levels);
        self.loaded.as_mut().expect("checked above").airlight = airlight;
        Ok(())
    }

    /// The haze color of the loaded image, from the dark-channel pyramid and the working image's mip
    /// chain at the patch scale: camera RGB, with its mean in `w`; all zero when none was found.
    /// Reads two small textures back (about 15 k texels at 60 MP), so it waits for the GPU.
    fn estimate_airlight(&self, loaded: &Loaded, levels: u32) -> [f32; 4] {
        let level = (DEHAZE_PATCH_LEVEL).min(levels - 1);
        if level < loaded.dark_base {
            return [0.0; 4];
        }
        let found = (|| -> Result<Option<[f32; 3]>> {
            let colors = self.read_level(&loaded.working, level)?;
            let darks = self.read_level(&loaded.dark, level - loaded.dark_base)?;
            let colors: Vec<[f32; 3]> = colors.iter().map(|c| [c[0], c[1], c[2]]).collect();
            let darks: Vec<f32> = darks.iter().map(|d| d[0]).collect();
            Ok(dehaze::estimate_airlight(&darks, &colors))
        })();
        match found {
            Ok(Some(a)) => {
                // The mean after white balance: the unit the dark channel is measured in.
                let balanced: f64 = (0..3).map(|i| f64::from(a[i]) / loaded.neutral[i]).sum();
                [a[0], a[1], a[2], (balanced / 3.0) as f32]
            }
            Ok(None) => [0.0; 4],
            Err(error) => {
                log::warn!("no airlight estimate: {error:#}");
                [0.0; 4]
            }
        }
    }

    /// One mip level of an `Rgba16Float` texture as RGBA floats, row by row.
    fn read_level(&self, texture: &wgpu::Texture, level: u32) -> Result<Vec<[f32; 4]>> {
        let (width, height) = ((texture.width() >> level).max(1), (texture.height() >> level).max(1));
        let row = (width * 8).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab level readback"),
            size: u64::from(row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { mip_level: level, ..texture.as_image_copy() },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let submission = self.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .context("waiting for a level readback")?;
        receiver.recv().context("the level readback was dropped")?.context("mapping a level")?;
        let data = buffer.slice(..).get_mapped_range()?.to_vec();
        Ok((0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                let offset = (y * row + x * 8) as usize;
                std::array::from_fn(|i| {
                    super::capture::half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]]))
                })
            })
            .collect())
    }

    /// The uniform for one grade: the display pass's view and the histogram's share this layout.
    fn view_params(loaded: &Loaded, view: &View) -> Result<ViewParams> {
        let adjust = view.adjust;
        // Rebalance only when the white moved; the as-shot pixels need no correction.
        let correction = match loaded.as_shot {
            Some((shot, white)) if adjust.white_balance() != white => {
                let target = Cct::new(f64::from(adjust.temperature), adjust.duv())
                    .context("the white balance is outside the supported range")?;
                let _ = shot;
                color::wb_correction(&loaded.calibration, loaded.neutral, target)?
            }
            _ => [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        };
        let frame = adjust.geometry.frame(loaded.size);
        // A turned image is read between pixels.
        let smooth = if adjust.geometry.straighten != 0.0 { 1.0 } else { 0.0 };
        // Off, or absent from the file: no warp.
        let warp = loaded.warp.filter(|_| adjust.lens_correction);
        Ok(ViewParams {
            viewport: view.viewport.map(|v| v as f32),
            image: loaded.size.map(|v| v as f32),
            center: view.center,
            zoom: view.zoom,
            exposure: adjust.exposure_gain(),
            to_display: color::wgsl_matrix(color::working_to_display())?,
            // The dark surround, linear P3.
            background: [0.012, 0.012, 0.012, 1.0],
            camera_to_working: color::wgsl_matrix(loaded.camera_to_working)?,
            wb: color::wgsl_matrix(correction)?,
            luma_saturation: {
                let [r, g, b] = color::working_luma();
                [r as f32, g as f32, b as f32, adjust.saturation_gain()]
            },
            display_luma: {
                let [r, g, b] = color::display_luma();
                [r as f32, g as f32, b as f32, 0.0]
            },
            tone_zones: [adjust.shadows, adjust.highlights, adjust.black_point(), adjust.white_point()],
            presence: [adjust.texture, adjust.clarity, adjust.dehaze, 0.0],
            airlight: loaded.airlight,
            balance: [
                (1.0 / loaded.neutral[0]) as f32,
                (1.0 / loaded.neutral[1]) as f32,
                (1.0 / loaded.neutral[2]) as f32,
                0.0,
            ],
            camera_luma: {
                // Y = luma_working . (M_camera_to_working . c), so the weights on c are the row vector
                // luma_working . M.
                let luma = color::working_luma();
                let m = loaded.camera_to_working;
                let w: [f64; 3] = std::array::from_fn(|j| (0..3).map(|i| luma[i] * m[i][j]).sum());
                [w[0] as f32, w[1] as f32, w[2] as f32, 0.0]
            },
            contrast: adjust.contrast_exponent(),
            vibrance: adjust.vibrance,
            profile: adjust.profile.curve(),
            warp: warp.map_or([[0.0; 4]; 6], |warp| warp.planes),
            warp_geometry: warp.map_or([0.0; 4], |warp| [warp.geometry[0], warp.geometry[1], warp.geometry[2], 1.0]),
            crop_origin: [loaded.crop_origin[0], loaded.crop_origin[1], smooth, 0.0],
            frame_matrix: frame.matrix,
            frame_offset: [frame.offset[0], frame.offset[1], frame.size[0] as f32, frame.size[1] as f32],
            grade: {
                let mut grade = [[1.0, 1.0, 1.0, 0.0]; 4];
                let g = adjust.grading;
                let tints = [g.shadows, g.midtones, g.highlights, g.global];
                for (row, tint) in grade.iter_mut().zip(tints) {
                    let gain = grading::filter(tint)?;
                    *row = [gain[0] as f32, gain[1] as f32, gain[2] as f32, tint.luminance * grading::LUMINANCE_STOPS];
                }
                grade
            },
            grade_edges: {
                let (low, high, width) = adjust.grading.ranges();
                [low, high, width, if adjust.grading.is_neutral() { 0.0 } else { 1.0 }]
            },
        })
    }

    /// Count the displayed image's histogram on the GPU, for these adjustments. The result arrives
    /// through the job; the viewport is unaffected and the call does not block.
    pub fn start_histogram(&self, adjust: Adjustments) -> Result<HistogramJob> {
        ensure!(!self.lost.load(Ordering::Acquire), "the GPU device was lost; restart photolab");
        let loaded = self.loaded.as_ref().context("no image loaded")?;
        // The grid to count is the coarse level; the shader reads `zoom` as 1 / image pixels per cell.
        let frame = adjust.geometry.frame(loaded.size);
        let grid = frame.size.map(|side| ((side as f32 / loaded.histogram_scale) as u32).max(1));
        let view = View { viewport: grid, center: [0.0; 2], zoom: 1.0 / loaded.histogram_scale, adjust };
        let params = Self::view_params(loaded, &view)?;
        self.queue.write_buffer(&self.histogram.params, 0, bytemuck::bytes_of(&params));
        let size = (BINS * CHANNELS * 4) as u64;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab histogram readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&self.histogram.bins, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.histogram.pipeline);
            pass.set_bind_group(0, &loaded.histogram_bind, &[]);
            let [w, h] = grid;
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&self.histogram.bins, 0, &staging, 0, size);
        let submission = self.queue.submit([encoder.finish()]);
        Ok(HistogramJob { device: self.device.clone(), staging, submission })
    }

    /// Encode the display pass into `target`, which must be `Rgba16Float` and render-attachable.
    pub fn encode(&self, target: &wgpu::Texture, view: &View) -> Result<wgpu::CommandBuffer> {
        ensure!(!self.lost.load(Ordering::Acquire), "the GPU device was lost; restart photolab");
        let loaded = self.loaded.as_ref().context("no image loaded")?;
        let params = Self::view_params(loaded, view)?;
        self.queue.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&params));
        let target_view = target.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("photolab display"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.display);
            pass.set_bind_group(0, &loaded.display_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(encoder.finish())
    }

    /// The working texture, for readback in tests.
    #[cfg(test)]
    pub fn working_texture(&self) -> Option<&wgpu::Texture> {
        self.loaded.as_ref().map(|loaded| &loaded.working)
    }
}
