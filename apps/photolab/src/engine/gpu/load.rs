//! Loading a frame: upload, demosaic, mip chain, dark channel, noise reduction and airlight.
use super::*;

impl Develop {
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
        // The probe shares the histogram's layout, with its own uniform and result.
        let probe_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photolab probe"),
            layout: &self.histogram.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.probe.params.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&working.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&refined_view) },
                wgpu::BindGroupEntry { binding: 4, resource: self.probe.probed.as_entire_binding() },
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
            probe_bind,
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

    pub(super) fn demosaic_bind(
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

    pub(super) fn apply_denoise(&self, loaded: &mut Loaded, strength: denoise::Strength) -> Result<()> {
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
    pub(super) fn encode_develop(&self, loaded: &Loaded) -> wgpu::CommandBuffer {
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
    pub(super) fn estimate_airlight(&self, loaded: &Loaded, levels: u32) -> [f32; 4] {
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
    pub(super) fn read_level(&self, texture: &wgpu::Texture, level: u32) -> Result<Vec<[f32; 4]>> {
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
                    crate::engine::capture::half(u16::from_le_bytes([data[offset + i * 2], data[offset + i * 2 + 1]]))
                })
            })
            .collect())
    }
}
