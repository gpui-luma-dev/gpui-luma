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
};

#[cfg(target_os = "macos")]
const BACKEND: wgpu::Backends = wgpu::Backends::METAL;
#[cfg(target_os = "linux")]
const BACKEND: wgpu::Backends = wgpu::Backends::VULKAN;
#[cfg(target_os = "windows")]
const BACKEND: wgpu::Backends = wgpu::Backends::DX12;

const WORKING_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub fn demosaic_shader() -> &'static str {
    include_str!("shaders/demosaic.wgsl")
}

pub fn display_shader() -> &'static str {
    include_str!("shaders/display.wgsl")
}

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
    to_working: [[f32; 4]; 3],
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
    wb: [[f32; 4]; 3],
    /// Working-space luma weights in xyz; w is the saturation gain.
    luma_saturation: [f32; 4],
    contrast: f32,
    pad: [f32; 3],
}

/// What the display pass shows: a window onto the working image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Target size in pixels.
    pub viewport: [u32; 2],
    /// Image pixel at the center of the viewport.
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
    method: DemosaicMethod,
    display_bind: wgpu::BindGroup,
    size: [u32; 2],
    xyz_to_cam: color::Matrix,
    neutral: [f64; 3],
    as_shot: Option<(Cct, WhiteBalance)>,
}

pub struct Develop {
    device: wgpu::Device,
    queue: wgpu::Queue,
    demosaic: wgpu::ComputePipeline,
    demosaic_layout: wgpu::BindGroupLayout,
    mip: wgpu::ComputePipeline,
    mip_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    display: wgpu::RenderPipeline,
    display_layout: wgpu::BindGroupLayout,
    view_buffer: wgpu::Buffer,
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
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab view"),
            size: std::mem::size_of::<ViewParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(error) = pollster::block_on(errors.pop()) {
            anyhow::bail!("photolab pipelines: {error}");
        }
        Ok(Self {
            device,
            queue,
            demosaic,
            demosaic_layout,
            mip,
            mip_layout,
            sampler,
            display,
            display_layout,
            view_buffer,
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
        let to_working = color::camera_to_working(frame.xyz_to_cam, frame.neutral)?;
        let params = DemosaicParams {
            origin: [x, y],
            size: [w, h],
            sensor: [frame.width, frame.height],
            method: DemosaicMethod::default().code(),
            pad: 0,
            cfa: frame.cfa,
            black: frame.black,
            range: frame.black.map(|black| (frame.white - black).max(1.0)),
            to_working: color::wgsl_matrix(to_working)?,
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
        let demosaic_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photolab demosaic"),
            layout: &self.demosaic_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params_buffer.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mosaic.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&level_view(0)) },
            ],
        });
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
            ],
        });
        let as_shot = color::as_shot_cct(frame.xyz_to_cam, frame.neutral)
            .ok()
            .map(|cct| (cct, WhiteBalance { temperature: cct.kelvin() as f32, tint: tint_from_duv(cct.duv()) }));
        let loaded = Loaded {
            working,
            params,
            params_buffer,
            demosaic_bind,
            mip_binds,
            method: DemosaicMethod::default(),
            display_bind,
            size: [w, h],
            xyz_to_cam: frame.xyz_to_cam,
            neutral: frame.neutral,
            as_shot,
        };
        self.queue.submit([self.encode_develop(&loaded)]);
        self.loaded = Some(loaded);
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
        encoder.finish()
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
        Ok(())
    }

    /// Encode the display pass into `target`, which must be `Rgba16Float` and render-attachable.
    pub fn encode(&self, target: &wgpu::Texture, view: &View) -> Result<wgpu::CommandBuffer> {
        ensure!(!self.lost.load(Ordering::Acquire), "the GPU device was lost; restart photolab");
        let loaded = self.loaded.as_ref().context("no image loaded")?;
        let adjust = view.adjust;
        // Rebalance only when the white moved; the as-shot pixels need no correction.
        let correction = match loaded.as_shot {
            Some((shot, white)) if adjust.white_balance() != white => {
                let target = Cct::new(f64::from(adjust.temperature), adjust.duv())
                    .context("the white balance is outside the supported range")?;
                let _ = shot;
                color::wb_correction(loaded.xyz_to_cam, loaded.neutral, target)?
            }
            _ => [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        };
        let params = ViewParams {
            viewport: view.viewport.map(|v| v as f32),
            image: loaded.size.map(|v| v as f32),
            center: view.center,
            zoom: view.zoom,
            exposure: adjust.exposure_gain(),
            to_display: color::wgsl_matrix(color::working_to_display())?,
            // The dark surround, linear P3.
            background: [0.012, 0.012, 0.012, 1.0],
            wb: color::wgsl_matrix(correction)?,
            luma_saturation: {
                let [r, g, b] = color::working_luma();
                [r as f32, g as f32, b as f32, adjust.saturation_gain()]
            },
            contrast: adjust.contrast_exponent(),
            pad: [0.0; 3],
        };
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
