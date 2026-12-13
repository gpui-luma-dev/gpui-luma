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
    /// The color targets: see the shader's `View`.
    /// The color targets' slots, then the key light's.
    pub(super) targets: [[f32; 4]; TARGET_STRIDE * (MAX_TARGETS + 1)],
    pub(super) target_info: [f32; 4],
    pub(super) display_to_lms: [[f32; 4]; 3],
}

/// The histogram pass's own pipeline and buffers: its grade parameters must not share the display
/// pass's uniform buffer, since both are written before one submission.
pub(super) struct HistogramPass {
    pub(super) pipeline: wgpu::ComputePipeline,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) params: wgpu::Buffer,
    pub(super) bins: wgpu::Buffer,
}

/// A color target's or the key light's edits, as the shader takes them.
struct Edits {
    exposure: f32,
    contrast: f32,
    vibrance: f32,
    saturation: f32,
    texture: f32,
    clarity: f32,
    dehaze: f32,
    grade: Tint,
    white: WhiteBalance,
}

impl Edits {
    fn of_target(target: &ColorTarget, photo: WhiteBalance) -> Self {
        Self {
            exposure: target.exposure,
            contrast: target.contrast,
            vibrance: target.vibrance,
            saturation: target.saturation,
            texture: target.texture,
            clarity: target.clarity,
            dehaze: target.dehaze,
            grade: target.grade,
            white: target.white(photo),
        }
    }

    fn of_key_light(key: &KeyLight, photo: WhiteBalance) -> Self {
        Self {
            exposure: key.exposure,
            contrast: key.contrast,
            vibrance: 0.0,
            saturation: key.saturation,
            texture: 0.0,
            clarity: key.clarity,
            dehaze: 0.0,
            grade: Tint::default(),
            white: key.white(photo),
        }
    }

    /// The slot's rows after its mask's two: see the shader's `View`.
    fn rows(&self, loaded: &Loaded, photo: WhiteBalance) -> Result<[[f32; 4]; TARGET_STRIDE - 2]> {
        // From the photo's white to the edits', on white-balanced scene light.
        let from = Develop::white_correction(loaded, photo)?;
        let rebalance = color::mul(Develop::white_correction(loaded, self.white)?, color::invert(from)?);
        let [c0, c1, c2] = color::wgsl_matrix(rebalance)?;
        let gain = grading::filter(self.grade)?;
        Ok([
            [
                self.exposure.exp2(),
                contrast_exponent(self.contrast),
                self.vibrance,
                saturation_gain(self.saturation),
            ],
            [self.texture, self.clarity, self.dehaze, self.grade.luminance * grading::LUMINANCE_STOPS],
            c0,
            c1,
            c2,
            [gain[0] as f32, gain[1] as f32, gain[2] as f32, 0.0],
        ])
    }
}

/// The vec4 per color target in the view uniform: see the shader's `View`.
pub(super) const TARGET_STRIDE: usize = 8;

/// The probe's result: one vec4.
pub(super) const PROBE_SIZE: u64 = 16;

/// The probe pass: the color at one position, as a color target measures it. Like the histogram, it
/// has its own uniform buffer.
pub(super) struct ProbePass {
    pub(super) pipeline: wgpu::ComputePipeline,
    pub(super) params: wgpu::Buffer,
    pub(super) probed: wgpu::Buffer,
}

/// What the probe found: the color as a color target measures it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    /// Oklab lightness, 0..1.
    pub lightness: f32,
    /// Oklch chroma.
    pub chroma: f32,
    /// Oklch hue, degrees 0..360.
    pub hue: f32,
}

/// A probe on its way back from the GPU. `wait` blocks, so call it off the UI thread.
pub struct ProbeJob {
    device: wgpu::Device,
    staging: wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
}

impl ProbeJob {
    pub fn wait(self) -> Result<Probe> {
        let [lightness, chroma, hue, _] = read_back::<f32>(&self.device, &self.staging, self.submission, "the probe")?
            .try_into()
            .map_err(|_| anyhow::anyhow!("unexpected probe size"))?;
        Ok(Probe { lightness, chroma, hue: hue.rem_euclid(360.0) })
    }
}

/// Map `staging` once `submission` is done and copy out its contents.
fn read_back<T: Pod>(
    device: &wgpu::Device,
    staging: &wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
    what: &str,
) -> Result<Vec<T>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    staging.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .with_context(|| format!("waiting for {what}"))?;
    receiver
        .recv()
        .with_context(|| format!("{what}'s readback was dropped"))?
        .with_context(|| format!("mapping {what}"))?;
    Ok(bytemuck::cast_slice(&staging.slice(..).get_mapped_range()?).to_vec())
}

/// A histogram on its way back from the GPU. `wait` blocks, so call it off the UI thread.
pub struct HistogramJob {
    device: wgpu::Device,
    staging: wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
}

impl HistogramJob {
    pub fn wait(self) -> Result<Histogram> {
        let counts: Vec<u32> = read_back(&self.device, &self.staging, self.submission, "the histogram")?;
        Histogram::from_flat(&counts).context("unexpected histogram size")
    }
}

impl Develop {
    /// The uniform for one grade: the display pass's view and the histogram's share this layout.
    pub(super) fn view_params(loaded: &Loaded, view: &View) -> Result<ViewParams> {
        let adjust = view.adjust;
        let correction = Self::white_correction(loaded, adjust.white_balance())?;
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
            presence: [adjust.texture, adjust.clarity, adjust.dehaze, adjust.vignette],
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
            targets: {
                let mut packed = [[0.0; 4]; TARGET_STRIDE * (MAX_TARGETS + 1)];
                for (slot, target) in adjust.targets.iter().enumerate() {
                    let Some(target) = target else { continue };
                    let (hue_edge, lightness_edge) = target.edges();
                    let (low, high) = target.lightness;
                    let slot = &mut packed[slot * TARGET_STRIDE..(slot + 1) * TARGET_STRIDE];
                    slot[0] = [target.hue, target.tolerance, hue_edge, target.strength.clamp(0.0, 1.0)];
                    slot[1] = [low, high, lightness_edge, 1.0];
                    let edits = Edits::of_target(target, adjust.white_balance());
                    slot[2..].copy_from_slice(&edits.rows(loaded, adjust.white_balance())?);
                }
                let key = adjust.key_light;
                if !key.is_neutral() {
                    // The circle in working-image pixels: the frame only turns and flips, so distances
                    // keep.
                    let size = [frame.size[0] as f32, frame.size[1] as f32];
                    let [x, y] = frame.source([key.center[0] * size[0], key.center[1] * size[1]]);
                    let radius = key.radius * size[0].min(size[1]);
                    let slot = &mut packed[KEY_LIGHT_SLOT * TARGET_STRIDE..(KEY_LIGHT_SLOT + 1) * TARGET_STRIDE];
                    slot[0] = [x, y, radius, 1.0];
                    slot[1] = [radius * KEY_LIGHT_FULL, key.vignette, 0.0, 1.0];
                    let edits = Edits::of_key_light(&key, adjust.white_balance());
                    slot[2..].copy_from_slice(&edits.rows(loaded, adjust.white_balance())?);
                }
                packed
            },
            target_info: {
                let overlay =
                    view.overlay.filter(|overlay| adjust.targets.get(overlay.slot).is_some_and(Option::is_some));
                [
                    if adjust.targets.iter().any(Option::is_some) || !adjust.key_light.is_neutral() {
                        1.0
                    } else {
                        0.0
                    },
                    overlay.map_or(-1.0, |overlay| overlay.slot as f32),
                    mask::GRAY_CHROMA,
                    if overlay.is_some_and(|overlay| overlay.xray) {
                        1.0
                    } else {
                        0.0
                    },
                ]
            },
            display_to_lms: color::wgsl_matrix(mask::display_to_lms())?,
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
        let view = View { viewport: grid, center: [0.0; 2], zoom: 1.0 / loaded.histogram_scale, adjust, overlay: None };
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

    /// The correction from the as-shot white to `white`; none when they are the same, since the
    /// as-shot pixels need no correction.
    fn white_correction(loaded: &Loaded, white: WhiteBalance) -> Result<color::Matrix> {
        match loaded.as_shot {
            Some((_, shot)) if white != shot => {
                let target = Cct::new(f64::from(white.temperature), white.duv())
                    .context("the white balance is outside the supported range")?;
                color::wb_correction(&loaded.calibration, loaded.neutral, target)
            }
            _ => Ok([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
        }
    }

    /// Measure the color at `position`, in the result's pixels, as a color target would: the pixel the
    /// global edits give, sampled over `footprint` image pixels. The result arrives off the UI thread.
    pub fn start_probe(&self, adjust: Adjustments, position: [f32; 2], footprint: f32) -> Result<ProbeJob> {
        ensure!(!self.lost.load(Ordering::Acquire), "the GPU device was lost; restart photolab");
        let loaded = self.loaded.as_ref().context("no image loaded")?;
        let view = View { viewport: [1, 1], center: position, zoom: 1.0 / footprint.max(1.0), adjust, overlay: None };
        let params = Self::view_params(loaded, &view)?;
        self.queue.write_buffer(&self.probe.params, 0, bytemuck::bytes_of(&params));
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photolab probe readback"),
            size: PROBE_SIZE,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.probe.pipeline);
            pass.set_bind_group(0, &loaded.probe_bind, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&self.probe.probed, 0, &staging, 0, PROBE_SIZE);
        let submission = self.queue.submit([encoder.finish()]);
        Ok(ProbeJob { device: self.device.clone(), staging, submission })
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
