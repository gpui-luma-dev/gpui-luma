//! Keep Windows gradient previews within the Direct3D custom texture budget.
//! Only the preparation extent changes. GPUI samples it over the original bounds.
use super::OutputSpace;
use gpui::{Bounds, Corners, CustomContent, CustomGeometry, DevicePixels, Pixels, Size, Window, size};
use std::sync::Arc;

pub(crate) fn paint_gradient(
    bounds: Bounds<Pixels>,
    content: Arc<dyn CustomContent>,
    space: OutputSpace,
    window: &mut Window,
) {
    let content = fit_texture(content, bounds.size, window.scale_factor(), space);
    window.paint_custom(CustomGeometry::RoundedRect { bounds, corner_radii: Corners::default() }, content);
}

fn fit_texture(
    content: Arc<dyn CustomContent>,
    logical: Size<Pixels>,
    scale: f32,
    space: OutputSpace,
) -> Arc<dyn CustomContent> {
    if cfg!(target_os = "windows") {
        // Account for partial pixels when GPUI snaps the two rectangle edges.
        let extent = logical.map(|d| DevicePixels((d.as_f32() * scale).ceil() as i32));
        if let Some(source) = fitted_size(extent, space) {
            return Arc::new(Fitted { content, source });
        }
    }
    content
}

// The CPU raster is a separate BGRA8 upload, independent of the final FP16 target.
pub(super) fn raster_size(logical: Size<Pixels>, raster_scale: f32) -> Size<Pixels> {
    if cfg!(target_os = "windows")
        && let Some(source) = fitted_size(logical.to_device_pixels(raster_scale), OutputSpace::Srgb)
    {
        return source.map(|d| gpui::px(d.0 as f32 / raster_scale));
    }
    logical
}

fn fitted_size(extent: Size<DevicePixels>, space: OutputSpace) -> Option<Size<DevicePixels>> {
    fit_extent(extent, space, 16384.)
}

/// The largest extent of the same shape within 64 MiB and `max_side`. `None` when `extent` already fits.
pub(super) fn fit_extent(extent: Size<DevicePixels>, space: OutputSpace, max_side: f64) -> Option<Size<DevicePixels>> {
    // Typed Dx11WideSdrOutput uses 8 bytes per pixel even though its input is BGRA8.
    let bytes = match space {
        OutputSpace::Srgb => 4.,
        OutputSpace::DisplayP3 => 8.,
    };
    let max_pixels = 64. * 1024. * 1024. / bytes;
    let (w, h) = (extent.width.0 as f64, extent.height.0 as f64);
    if w <= 0. || h <= 0. || (w * h <= max_pixels && w.max(h) <= max_side) {
        return None;
    }
    let scale = (max_pixels / (w * h)).sqrt().min(max_side / w.max(h));
    let fit = |side: f64| DevicePixels(((side * scale) as i32).max(1));
    Some(size(fit(w), fit(h)))
}

#[derive(Debug)]
struct Fitted {
    content: Arc<dyn CustomContent>,
    source: Size<DevicePixels>,
}

impl CustomContent for Fitted {
    fn image_source_size(&self) -> Option<Size<DevicePixels>> {
        Some(self.source)
    }

    fn prepare(
        &self,
        backend: &dyn std::any::Any,
        extent: Size<DevicePixels>,
    ) -> anyhow::Result<Box<dyn std::any::Any>> {
        self.content.prepare(backend, extent)
    }
}

/// Prepare a full-size draw but read back only a small visible region.
#[cfg(all(test, target_os = "windows"))]
pub(super) fn draw_dx11(
    renderer: &mut gpui_windows::Dx11HeadlessRenderer,
    content: Arc<dyn CustomContent>,
    extent: Size<Pixels>,
    space: OutputSpace,
) -> [u8; 4] {
    use gpui::{ContentMask, CustomDraw, PlatformHeadlessRenderer, ScaledPixels, Scene, point};
    let bounds = Bounds::new(point(ScaledPixels(0.), ScaledPixels(0.)), extent.scale(1.));
    let mut scene = Scene::default();
    scene.insert_primitive(CustomDraw {
        order: 0,
        bounds,
        content_mask: ContentMask { bounds },
        corner_radii: Default::default(),
        opacity: 1.,
        content: fit_texture(content, extent, 1., space),
        coverage: None,
    });
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, size(DevicePixels(32), DevicePixels(16))).unwrap();
    image.get_pixel(16, 8).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_dpi_previews_keep_the_original_producer_unless_windows_needs_a_smaller_texture() {
        use gpui::px;
        let content: Arc<dyn CustomContent> = Arc::new(
            xgpui_shader::Gradient::linear(
                90.,
                vec![
                    xgpui_shader::GradientStop::new(0., [0., 0., 0., 1.]),
                    xgpui_shader::GradientStop::new(1., [1.; 4]),
                ],
            )
            .unwrap(),
        );
        let logical = size(px(2297.6), px(1222.4));
        let small = fit_texture(content.clone(), logical, 1., OutputSpace::Srgb);
        assert!(Arc::ptr_eq(&small, &content));
        let large = fit_texture(content.clone(), logical, 2.5, OutputSpace::Srgb);
        assert_eq!(large.image_source_size().is_some(), cfg!(target_os = "windows"));
        for scale in [1., 1.25] {
            let original = size(px(6144.), px(3456.));
            let upload = raster_size(original, scale);
            assert_eq!(upload != original, cfg!(target_os = "windows"));
            if cfg!(target_os = "windows") {
                assert!(fitted_size(upload.to_device_pixels(scale), OutputSpace::Srgb).is_none());
            }
        }
    }

    #[test]
    fn windows_texture_limits_preserve_aspect_and_exact_boundary_sizes() {
        use OutputSpace::*;
        let extent = |w, h| size(DevicePixels(w), DevicePixels(h));
        for (space, bytes, height) in [(Srgb, 4_u64, 4096), (DisplayP3, 8, 2048)] {
            assert_eq!(fitted_size(extent(3840, 2160), space), None);
            assert_eq!(fitted_size(extent(4096, height), space), None);
            for (w, h) in [(4096, height + 1), (5744, 3056), (6144, 3456), (3456, 6144), (16000, 4000)] {
                let fitted = fitted_size(extent(w, h), space).expect("oversized");
                let (fw, fh) = (fitted.width.0, fitted.height.0);
                let used = fw as u64 * fh as u64 * bytes;
                let limit = 64 * 1024 * 1024;
                assert!(used <= limit && used > limit * 99 / 100);
                assert!((fw * h - fh * w).abs() <= w.max(h));
            }
            assert_eq!(fitted_size(extent(32768, 512), space), Some(extent(16384, 256)));
        }
    }
}
