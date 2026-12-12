//! The display and histogram passes: the view uniform and the encoders that draw and count with it.
use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ViewParams {
    pub(super) viewport: [f32; 2],
    pub(super) image: [f32; 2],
    pub(super) center: [f32; 2],
    pub(super) zoom: f32,
    pub(super) exposure: f32,
    pub(super) to_display: [[f32; 4]; 3],
    pub(super) background: [f32; 4],
    pub(super) camera_to_working: [[f32; 4]; 3],
    pub(super) wb: [[f32; 4]; 3],
    /// Working-space luma weights in xyz; w is the saturation gain.
    pub(super) luma_saturation: [f32; 4],
    /// Display-space (linear Display P3) luma weights in xyz.
    pub(super) display_luma: [f32; 4],
    /// Shadows, highlights, black point, white point.
    pub(super) tone_zones: [f32; 4],
    /// Texture, clarity, dehaze.
    pub(super) presence: [f32; 4],
    /// Luma of a camera-RGB pixel, as weights on camera RGB.
    pub(super) camera_luma: [f32; 4],
    /// The haze color in camera RGB; w is its mean, 0 when there is none.
    pub(super) airlight: [f32; 4],
    /// 1 / the as-shot neutral: camera RGB to white balanced.
    pub(super) balance: [f32; 4],
    pub(super) contrast: f32,
    pub(super) vibrance: f32,
    /// The profile's gamma and S-curve exponent.
    pub(super) profile: [f32; 2],
    /// The lens correction: see the shader's `View`.
    pub(super) warp: [[f32; 4]; 6],
    pub(super) warp_geometry: [f32; 4],
    pub(super) crop_origin: [f32; 4],
    /// The crop and rotation: see the shader's `View`.
    pub(super) frame_matrix: [f32; 4],
    pub(super) frame_offset: [f32; 4],
    /// Color grading: see the shader's `View`.
    pub(super) grade: [[f32; 4]; 4],
    pub(super) grade_edges: [f32; 4],
}

/// The histogram pass's own pipeline and buffers: its grade parameters must not share the display
/// pass's uniform buffer, since both are written before one submission.
pub(super) struct HistogramPass {
    pub(super) pipeline: wgpu::ComputePipeline,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) params: wgpu::Buffer,
    pub(super) bins: wgpu::Buffer,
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

impl Develop {
    /// The uniform for one grade: the display pass's view and the histogram's share this layout.
    pub(super) fn view_params(loaded: &Loaded, view: &View) -> Result<ViewParams> {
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
