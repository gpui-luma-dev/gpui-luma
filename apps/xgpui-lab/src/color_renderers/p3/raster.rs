//! Synchronous CPU rasterization and retained source textures. The first measured
//! draw must include upload and display real pixels, even in a hidden window.
use super::{ColorFieldBackgroundPainter, Hsv, Model, Samples};
use anyhow::{Context as _, Result};
use gpui::{CustomContent, DevicePixels, ImageColorMode, ImageTextureData, Size, WindowColorMode, size};
use std::{
    any::Any,
    sync::{Arc, Mutex},
};
use xgpui_color::GamutMapping;
use xgpui_media::pipeline::{AlphaMode, ImagePrimaries, PixelColor, pixels_rgba16f_data, rgba16f_payload_bytes};

#[cfg(target_os = "macos")]
use gpui_apple::custom_draw::{MetalCustomContext as Host, MetalImageOutput as Output};
#[cfg(target_os = "windows")]
use gpui_windows::custom_draw::{Dx11CustomContext as Host, Dx11CustomOutput as Output};
#[cfg(target_os = "linux")]
use gpui_wgpu::custom_draw::{WgpuCustomContext as Host, WgpuCustomOutput as Output};

struct Texture {
    data: ImageTextureData,
    wide: bool,
    output: Mutex<Option<Output>>,
}

impl std::fmt::Debug for Texture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("P3Field").field("size", &self.image_source_size()).finish()
    }
}

impl CustomContent for Texture {
    fn image_source_size(&self) -> Option<Size<DevicePixels>> {
        Some(size(DevicePixels(self.data.width() as i32), DevicePixels(self.data.height() as i32)))
    }

    fn image_color_mode(&self) -> ImageColorMode {
        if self.wide {
            ImageColorMode::LinearP3Wide
        } else {
            ImageColorMode::LinearP3Preview
        }
    }

    fn prepare(&self, backend: &dyn Any, _: Size<DevicePixels>) -> Result<Box<dyn Any>> {
        let host = backend.downcast_ref::<Host>().context("Unsupported P3 field backend")?;
        let mut cached = self.output.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(output) = cached.as_ref() {
            #[cfg(target_os = "macos")]
            if let Ok(reused) = output.reusable_for(host) {
                return Ok(Box::new(reused));
            }
            #[cfg(not(target_os = "macos"))]
            if host.can_reuse(output) {
                return Ok(Box::new(output.clone()));
            }
        }
        let output = host.create_image_output(&self.data)?;
        #[cfg(target_os = "macos")]
        let returned = output.reusable_for(host)?;
        #[cfg(not(target_os = "macos"))]
        let returned = output.clone();
        *cached = Some(output);
        Ok(Box::new(returned))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    width: u32,
    height: u32,
    logical_width: f32,
    fixed: f32,
    wide: bool,
}

impl Key {
    fn parameter(model: Model, hsv: Hsv) -> f32 {
        match model {
            Model::HueValue => hsv.s,
            Model::SaturationValue | Model::Triangle => hsv.h,
            Model::HueSaturation | Model::HsvWheel | Model::HslWheel | Model::Oklch => hsv.v,
            Model::Hsl | Model::WhiteMix | Model::Gamma => 0.,
        }
    }

    fn render(self, model: Model, hsv: Hsv) -> Result<Texture> {
        let Self { width, height, logical_width, wide, .. } = self;
        let bytes = rgba16f_payload_bytes(width, height)?;
        anyhow::ensure!(bytes <= ImageTextureData::MAX_BYTES, "Field image exceeds texture budget");
        let samples = Samples::new(model, hsv);
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        let w = width as f32;
        let h = height as f32;
        for y in 0..height {
            for x in 0..width {
                let uv = ((x as f32 + 0.5) / w, (y as f32 + 0.5) / h);
                // Signed distance in device pixels, as in field.wgsl.
                let inset = if model.is_wheel() {
                    (0.5 - (uv.0 - 0.5).hypot(uv.1 - 0.5)) * w
                } else if model == Model::Triangle {
                    (uv.1 * 0.5 - (uv.0 - 0.5).abs()) * w / (0.5 * w / h).hypot(1.)
                } else {
                    1.
                };
                let alpha = (0.5 + inset).clamp(0., 1.);
                if alpha == 0. {
                    pixels.push([0.; 4]);
                } else {
                    let [r, g, b] = samples.background(uv, logical_width)?.components().map(|v| v as f32);
                    pixels.push([r, g, b, alpha]);
                }
            }
        }
        let primaries = ImagePrimaries::DisplayP3;
        let data = pixels_rgba16f_data(
            width,
            height,
            pixels,
            PixelColor::ExtendedLinear { primaries, alpha: AlphaMode::Straight },
            primaries,
            GamutMapping::Clip,
        )?;
        Ok(Texture { data, wide, output: Mutex::new(None) })
    }
}

pub(in super::super) fn raster(model: Model) -> ColorFieldBackgroundPainter {
    let cache = Mutex::new(None::<(Key, Arc<Texture>)>);
    Arc::new(move |bounds, hsv, window, _| {
        let scale = window.scale_factor();
        let logical_width = bounds.size.width.as_f32();
        let key = Key {
            width: (logical_width * scale).round().max(1.) as u32,
            height: (bounds.size.height.as_f32() * scale).round().max(1.) as u32,
            logical_width,
            fixed: Key::parameter(model, hsv),
            wide: window.color_status().effective() == WindowColorMode::WideGamutSdr,
        };
        let mut cache = cache.lock().unwrap_or_else(|err| err.into_inner());
        let texture = match cache.as_ref() {
            Some((old, texture)) if *old == key => texture,
            _ => &cache.insert((key, Arc::new(key.render(model, hsv)?))).1,
        };
        window.paint_custom(
            gpui::CustomGeometry::RoundedRect { bounds, corner_radii: Default::default() },
            texture.clone(),
        );
        Ok(())
    })
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[test]
    fn cache_tracks_fixed_channels_only_and_keeps_p3_primaries() -> Result<()> {
        for model in Model::ALL {
            let mut hsv = model.initial();
            let fixed = Key::parameter(model, hsv);
            model.sdk().apply_uv(&mut hsv, (0.38, 0.53));
            assert_eq!(Key::parameter(model, hsv), fixed, "{model:?} thumb");
            if model.presets().is_some() || model == Model::Oklch {
                let changed = model.with_fixed(hsv, 0);
                assert_ne!(Key::parameter(model, changed), fixed, "{model:?} fixed channel");
            }
        }
        let hsv = Model::HueValue.initial();
        let key = Key { width: 3, height: 3, logical_width: 3., fixed: hsv.s, wide: true };
        let image = key.render(Model::HueValue, hsv)?;
        assert_eq!(image.image_color_mode(), ImageColorMode::LinearP3Wide);
        assert_eq!(image.data.format(), gpui::ImageTextureFormat::LinearP3Rgba16Float);
        // At the center the field is pure cyan at V=0.5, with no extra red from an sRGB conversion.
        let center = &image.data.levels()[0][32..40];
        assert_eq!(&center[..2], &[0, 0]);
        assert_eq!(&center[2..4], &center[4..6]);
        assert_eq!(&center[6..], &0x3c00u16.to_le_bytes());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a native Metal device"]
    fn wide_raster_upload_and_reuse_match_vector_samples() -> Result<()> {
        use gpui::{Bounds, ContentMask, CustomDraw, ScaledPixels, Scene, point};
        let mut renderer = gpui_apple::metal_renderer::MetalHeadlessRenderer::new()?;
        renderer.set_color_mode(WindowColorMode::WideGamutSdr)?;
        let side = 65;
        let extent = size(DevicePixels(side), DevicePixels(side));
        let bounds = Bounds::new(point(ScaledPixels(0.), ScaledPixels(0.)), extent.map(|v| ScaledPixels(v.0 as f32)));
        for model in Model::ALL {
            let hsv = model.initial();
            let key = Key {
                width: side as u32,
                height: side as u32,
                logical_width: side as f32,
                fixed: Key::parameter(model, hsv),
                wide: true,
            };
            let texture = Arc::new(key.render(model, hsv)?);
            let mut scene = Scene::default();
            scene.insert_primitive(CustomDraw {
                order: 0,
                bounds,
                content_mask: ContentMask { bounds },
                corner_radii: Default::default(),
                opacity: 1.,
                content: texture.clone(),
                coverage: None,
            });
            scene.finish();
            let samples = Samples::new(model, hsv);
            for _ in 0..2 {
                let image = renderer.render_scene_to_linear_p3(&scene, extent)?;
                assert!(texture.output.lock().unwrap().is_some());
                for (x, y) in [(2, 2), (21, 14), (32, 32), (48, 43), (58, 32), (62, 57)] {
                    let uv = ((x as f32 + 0.5) / side as f32, (y as f32 + 0.5) / side as f32);
                    let actual = image.pixels[(y * side + x) as usize].map(crate::color_demos::half);
                    let expected = if model.domain().contains_uv(uv) {
                        samples.background(uv, key.logical_width)?.components()
                    } else {
                        [0.; 3]
                    };
                    for (a, b) in actual.into_iter().zip(expected) {
                        assert!((a - b).abs() < 0.005, "{model:?} {uv:?} got {actual:?} expected {expected:?}");
                    }
                }
            }
        }
        Ok(())
    }
}
