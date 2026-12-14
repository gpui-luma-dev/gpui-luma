//! Noise reduction on the raw mosaic (see `shaders/denoise.wgsl`).
use anyhow::{Context as _, Result};
use bytemuck::{Pod, Zeroable};
use xgpui_gpu_interop::wgpu;

use super::noise::NoiseModel;

/// How much to remove, each 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strength {
    /// Grain: brightness noise.
    pub luminance: f32,
    /// Color speckle and blotches.
    pub color: f32,
}

impl Strength {
    pub fn is_off(self) -> bool {
        self.luminance <= 0.0 && self.color <= 0.0
    }
}

/// The noise left by the B3-spline wavelet at each level, for unit white noise.
const LEVEL_NOISE: [f32; 6] = [0.890, 0.201, 0.086, 0.042, 0.021, 0.010];
/// Brightness is filtered on the finer levels only: coarse brightness is picture.
const LUMINANCE_LEVELS: usize = 4;
/// Thresholds at a full slider, in multiples of each level's noise.
const LUMINANCE_REACH: f32 = 3.0;
const COLOR_REACH: f32 = 8.0;

/// What the stage needs to know about the loaded mosaic.
#[derive(Clone, Copy)]
pub struct Sensor {
    pub size: [u32; 2],
    /// Color (0 red, 1 green, 2 blue) per CFA site.
    pub cfa: [u32; 4],
    pub black: [f32; 4],
    pub white: f32,
    pub noise: NoiseModel,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    black: [f32; 4],
    range: [f32; 4],
    order: [u32; 4],
    sensor: [u32; 2],
    step: u32,
    pad: u32,
    threshold: [f32; 4],
    noise: [f32; 2],
    tail: [f32; 2],
}

/// The CFA sites of R, G1, G2 and B.
pub fn site_order(cfa: [u32; 4]) -> Result<[u32; 4]> {
    let find = |color: u32| (0..4u32).filter(move |&i| cfa[i as usize] == color);
    let red = find(0).next().context("no red site")?;
    let blue = find(2).next().context("no blue site")?;
    let mut greens = find(1);
    let first = greens.next().context("no green site")?;
    let second = greens.next().context("only one green site")?;
    Ok([red, first, second, blue])
}

/// The thresholds of one level, per channel: brightness, two colors, green difference.
pub fn thresholds(strength: Strength, level: usize) -> [f32; 4] {
    let noise = LEVEL_NOISE[level];
    let luminance = if level < LUMINANCE_LEVELS {
        strength.luminance.clamp(0.0, 1.0) * LUMINANCE_REACH * noise
    } else {
        0.0
    };
    let color = strength.color.clamp(0.0, 1.0) * COLOR_REACH * noise;
    [luminance, color, color, luminance]
}

pub fn shader() -> &'static str {
    include_str!("shaders/denoise.wgsl")
}

pub struct Denoiser {
    layout: wgpu::BindGroupLayout,
    forward: wgpu::ComputePipeline,
    decompose: wgpu::ComputePipeline,
    reconstruct: wgpu::ComputePipeline,
}

fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn storage_entry(binding: u32, format: wgpu::TextureFormat) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

impl Denoiser {
    pub fn new(device: &wgpu::Device) -> Self {
        let float = wgpu::TextureSampleType::Float { filterable: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photolab denoise"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1, wgpu::TextureSampleType::Uint),
                texture_entry(2, float),
                texture_entry(3, float),
                storage_entry(4, wgpu::TextureFormat::Rgba16Float),
                storage_entry(5, wgpu::TextureFormat::Rgba16Float),
                storage_entry(6, wgpu::TextureFormat::R32Uint),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("photolab denoise"),
            source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("photolab denoise"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &'static str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let (forward, decompose, reconstruct) = (pipeline("forward"), pipeline("decompose"), pipeline("reconstruct"));
        Self { layout, forward, decompose, reconstruct }
    }

    /// Denoise `mosaic` (`R16Uint`) into a new `R32Uint` mosaic of the same encoding. The scratch
    /// textures (four quarter-size images) live only until the returned commands have run.
    pub fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mosaic: &wgpu::Texture,
        sensor: Sensor,
        strength: Strength,
    ) -> Result<(wgpu::Texture, wgpu::CommandBuffer)> {
        let [width, height] = sensor.size;
        let (qw, qh) = (width.div_ceil(2), height.div_ceil(2));
        let texture = |label: &str, size: [u32; 2], format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let rgba = wgpu::TextureFormat::Rgba16Float;
        let smooth = [texture("denoise smooth a", [qw, qh], rgba), texture("denoise smooth b", [qw, qh], rgba)];
        let sum = [texture("denoise sum a", [qw, qh], rgba), texture("denoise sum b", [qw, qh], rgba)];
        let output = texture("denoised mosaic", sensor.size, wgpu::TextureFormat::R32Uint);
        // Placeholders for the bindings a pass does not use.
        let spare = texture("denoise spare", [1, 1], rgba);
        let spare_mosaic = texture("denoise spare mosaic", [1, 1], wgpu::TextureFormat::R32Uint);
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());

        let order = site_order(sensor.cfa)?;
        let range = sensor.black.map(|black| (sensor.white - black).max(1.0));
        let params = |step: u32, threshold: [f32; 4]| {
            let params = Params {
                black: sensor.black,
                range,
                order,
                sensor: sensor.size,
                step,
                pad: 0,
                threshold,
                noise: [sensor.noise.a.max(1e-9), sensor.noise.b.max(0.0)],
                tail: [0.0; 2],
            };
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("denoise params"),
                size: std::mem::size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&params));
            buffer
        };
        let mosaic_view = view(mosaic);
        // (uniform, smooth in, sum in, smooth out, sum out, mosaic out)
        let bind = |uniform: &wgpu::Buffer,
                    smooth_in: &wgpu::Texture,
                    sum_in: &wgpu::Texture,
                    smooth_out: &wgpu::Texture,
                    sum_out: &wgpu::Texture,
                    mosaic_out: &wgpu::Texture| {
            let views = [view(smooth_in), view(sum_in), view(smooth_out), view(sum_out), view(mosaic_out)];
            let mut entries = vec![
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&mosaic_view) },
            ];
            for (offset, v) in views.iter().enumerate() {
                entries.push(wgpu::BindGroupEntry {
                    binding: offset as u32 + 2,
                    resource: wgpu::BindingResource::TextureView(v),
                });
            }
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("photolab denoise"),
                layout: &self.layout,
                entries: &entries,
            })
        };
        // A texture may not be read and written in one pass, so unused inputs and outputs get their
        // own placeholders.
        let spare_in = texture("denoise spare input", [1, 1], rgba);
        let spare_in_2 = texture("denoise spare input 2", [1, 1], rgba);
        let spare_out_2 = texture("denoise spare output 2", [1, 1], rgba);

        let mut encoder = device.create_command_encoder(&Default::default());
        let mut dispatch = |pipeline: &wgpu::ComputePipeline, group: &wgpu::BindGroup| {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(qw.div_ceil(8), qh.div_ceil(8), 1);
        };
        let first = params(1, [0.0; 4]);
        dispatch(&self.forward, &bind(&first, &spare_in, &spare_in_2, &smooth[0], &sum[0], &spare_mosaic));
        let levels = LEVEL_NOISE.len();
        for level in 0..levels {
            let uniform = params(1 << level, thresholds(strength, level));
            let (from, to) = (level % 2, (level + 1) % 2);
            dispatch(&self.decompose, &bind(&uniform, &smooth[from], &sum[from], &smooth[to], &sum[to], &spare_mosaic));
        }
        let last = params(1, [0.0; 4]);
        let end = levels % 2;
        dispatch(&self.reconstruct, &bind(&last, &smooth[end], &sum[end], &spare, &spare_out_2, &output));
        Ok((output, encoder.finish()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sites_are_found_for_every_bayer_arrangement() {
        assert_eq!(site_order([0, 1, 1, 2]).unwrap(), [0, 1, 2, 3]);
        assert_eq!(site_order([2, 1, 1, 0]).unwrap(), [3, 1, 2, 0]);
        assert_eq!(site_order([1, 0, 2, 1]).unwrap(), [1, 0, 3, 2]);
        assert!(site_order([0, 1, 2, 0]).is_err());
    }

    #[test]
    fn thresholds_follow_the_sliders_and_brightness_stops_at_the_coarse_levels() {
        let off = Strength::default();
        assert!(off.is_off() && thresholds(off, 0) == [0.0; 4]);
        let full = Strength { luminance: 1.0, color: 1.0 };
        let fine = thresholds(full, 0);
        assert!(fine[0] > 0.0 && fine[1] > fine[0] && fine[1] == fine[2] && fine[3] == fine[0]);
        assert!(thresholds(full, 3)[1] < fine[1], "coarser levels carry less noise");
        assert_eq!(thresholds(full, 5)[0], 0.0);
        assert!(thresholds(full, 5)[1] > 0.0);
    }

    #[test]
    fn the_shader_validates() {
        let module =
            naga::front::wgsl::parse_str(shader()).unwrap_or_else(|e| panic!("{}", e.emit_to_string(shader())));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap();
    }
}
