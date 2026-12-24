//! Shader choices for the existing first-tab preview. No separate editor state.
use super::*;
use super::super::fit_texture::paint_gradient;
use gpui::{AnyElement, Corners, IntoElement, Window, canvas, div, prelude::*};
use xgpui_shader::{
    Gradient, GradientKind, GradientStop,
    brush::{Brush, BrushStop},
};

#[derive(Clone, PartialEq)]
struct Key {
    renderer: PreviewRenderer,
    kind: GradientType,
    stops: Vec<(f32, gpui::Hsla)>,
    angle: f32,
    size: Size<Pixels>,
}
#[derive(Clone)]
pub(super) enum Material {
    Paint(Arc<Gradient>),
    Brush(Brush),
}
#[derive(Default)]
pub(super) struct Cache {
    current: Option<(Key, Result<Material, String>)>,
    /// Derive edits from the last successful paint to retain its compiled pipeline.
    paint: Option<Arc<Gradient>>,
}
impl Cache {
    pub(super) fn get(
        &mut self,
        renderer: PreviewRenderer,
        kind: GradientType,
        stops: &[(f32, gpui::Hsla)],
        angle: f32,
        size: Size<Pixels>,
    ) -> Result<Material, String> {
        if size.width <= px(0.) || size.height <= px(0.) {
            return Err("Waiting for preview dimensions.".into());
        }
        let key = Key { renderer, kind, stops: stops.to_vec(), angle, size };
        if self.current.as_ref().is_none_or(|(old, _)| old != &key) {
            // Preserve the original editor's normalized-axis projection on non-square bounds.
            let theta = angle.to_radians();
            let linear_angle =
                (theta.sin() / size.width.as_f32()).atan2(theta.cos() / size.height.as_f32()).to_degrees();
            let rgba = |color: gpui::Hsla| {
                let c = color.to_rgb();
                [c.r, c.g, c.b, color.a]
            };
            let sorted = super::super::paint::sorted_stops(stops);
            let material = match renderer {
                PreviewRenderer::ShaderPaint => {
                    let stops: Vec<_> = sorted.iter().map(|(p, c)| GradientStop::new(*p, rgba(*c))).collect();
                    let kind = match kind {
                        GradientType::Radial => GradientKind::Radial {
                            center: [0.5; 2],
                            radius: [std::f32::consts::FRAC_1_SQRT_2; 2],
                        },
                        GradientType::Conic => GradientKind::Conic { center: [0.5; 2], angle },
                        GradientType::Linear => GradientKind::Linear { angle: linear_angle },
                    };
                    let paint = match &self.paint {
                        Some(old) if old.stops() == stops => old.with_kind(kind),
                        Some(old) if old.kind() == kind => old.with_stops(stops),
                        Some(old) => old.with_kind(kind).and_then(|paint| paint.with_stops(stops)),
                        None => Gradient::new(kind, stops),
                    };
                    paint
                        .map(|paint| {
                            let paint = Arc::new(paint);
                            self.paint = Some(paint.clone());
                            Material::Paint(paint)
                        })
                        .map_err(|e| e.to_string())
                }
                PreviewRenderer::ShaderBrush if kind == GradientType::Conic => {
                    Err("Conic gradients use Shader paint; xgpui's main-pass Brush has no conic constructor.".into())
                }
                PreviewRenderer::ShaderBrush if stops.len() > 3 => {
                    Err("Shader brush supports at most 3 stops: its 128-byte per-draw payload (for WebGL2 portability) uses 48 bytes for three RGBA colors and 80 bytes for stop positions, geometry, corner radii, border widths, and options. This is a data-layout limit, not a GPU gradient limit. Select Shader paint for more stops.".into())
                }
                PreviewRenderer::ShaderBrush => {
                    let stops = sorted.iter().map(|(p, c)| BrushStop::new(*p, rgba(*c))).collect();
                    let brush = match kind {
                        GradientType::Radial => Brush::radial([0.5; 2], [std::f32::consts::FRAC_1_SQRT_2; 2], stops),
                        GradientType::Linear => Brush::linear(linear_angle, stops),
                        GradientType::Conic => unreachable!("conic brushes are rejected above"),
                    };
                    brush.map(Material::Brush).map_err(|e| e.to_string())
                }
                _ => Err("Select a shader renderer.".into()),
            };
            self.current = Some((key, material));
        }
        self.current.as_ref().unwrap().1.clone()
    }
}
pub(super) fn element(material: Result<Material, String>) -> AnyElement {
    match material {
        Ok(material) => canvas(
            |_, _, _| (),
            move |bounds, _, window: &mut Window, _| match &material {
                Material::Paint(content) => paint_gradient(bounds, content.clone(), OutputSpace::Srgb, window),
                Material::Brush(brush) => {
                    if let Err(error) = brush.paint_background(window, bounds, Corners::default()) {
                        tracing::error!("Gradient shader brush: {error:#}");
                    }
                }
            },
        )
        .size_full()
        .into_any_element(),
        Err(error) => preview_notice(error),
    }
}

/// A message in place of a preview: centered, wrapped, and clear of the
/// top-left performance HUD.
pub(super) fn preview_notice(text: impl Into<gpui::SharedString>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(gpui::px(32.))
        .pt(gpui::px(48.))
        .pb(gpui::px(16.))
        .child(
            div()
                .max_w(gpui::px(420.))
                .text_center()
                .text_size(gpui::px(13.))
                .child(crate::language::display(text)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn check_pipeline(mut draw: impl FnMut(Arc<Gradient>)) {
        use GradientType::*;
        let mut cache = Cache::default();
        let edits = [(Linear, 0., 0.), (Linear, 30., 0.), (Linear, 30., 0.2), (Radial, 30., 0.2), (Conic, 60., 0.4)];
        for (index, (kind, angle, hue)) in edits.into_iter().enumerate() {
            let stops = [(0., gpui::hsla(hue, 1., 0.5, 1.)), (1., gpui::white())];
            let Material::Paint(paint) =
                cache.get(PreviewRenderer::ShaderPaint, kind, &stops, angle, size(px(160.), px(90.))).unwrap()
            else {
                panic!("paint expected");
            };
            if index > 0 {
                assert_eq!(paint.pipeline_compilations(), 1, "lost the previous pipeline on {kind:?}");
            }
            draw(paint.clone());
            assert_eq!(paint.pipeline_compilations(), 1);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a native Metal device"]
    fn native_linear_edits_share_one_pipeline() {
        use gpui::{CustomContent, DevicePixels};
        use gpui_apple::{custom_draw::MetalCustomContext, metal::*};
        objc2::rc::autoreleasepool(|_| {
            let device = MTLCreateSystemDefaultDevice().expect("Metal device");
            let queue = device.newCommandQueue().expect("Metal queue");
            let ctx = MetalCustomContext::new(device, queue);
            check_pipeline(|paint| {
                paint.prepare(&ctx, size(DevicePixels(160), DevicePixels(90))).unwrap();
            });
        });
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dx11_linear_edits_share_one_pipeline_and_fit_large_previews() {
        use crate::gradient_builder::fit_texture::draw_dx11;
        let mut renderer = gpui_windows::Dx11HeadlessRenderer::new().unwrap();
        let mut extent = size(px(6144.), px(3456.));
        check_pipeline(|paint| {
            let pixel = draw_dx11(&mut renderer, paint, extent, OutputSpace::Srgb);
            assert_eq!(pixel[3], 255);
            extent = size(px(160.), px(90.));
        });
    }

    #[test]
    fn linear_shader_choices_cache_input_and_report_limits() {
        let mut cache = Cache::default();
        let mut stops = vec![(0., gpui::hsla(0., 1., 0.5, 1.)), (1., gpui::hsla(0.6, 1., 0.5, 0.5))];
        let extent = size(px(160.), px(90.));
        let Material::Paint(first) =
            cache.get(PreviewRenderer::ShaderPaint, GradientType::Linear, &stops, 37., extent).unwrap()
        else {
            panic!("paint expected")
        };
        let Material::Paint(second) =
            cache.get(PreviewRenderer::ShaderPaint, GradientType::Linear, &stops, 37., extent).unwrap()
        else {
            panic!("paint expected")
        };
        assert!(Arc::ptr_eq(&first, &second));
        let Material::Paint(radial) =
            cache.get(PreviewRenderer::ShaderPaint, GradientType::Radial, &stops, 37., extent).unwrap()
        else {
            panic!("paint expected")
        };
        assert!(!Arc::ptr_eq(&first, &radial), "switching types must replace the cached geometry");
        assert_eq!(
            radial.kind(),
            xgpui_shader::GradientKind::Radial { center: [0.5; 2], radius: [std::f32::consts::FRAC_1_SQRT_2; 2] }
        );
        assert!(cache.get(PreviewRenderer::ShaderBrush, GradientType::Radial, &stops, 37., extent).is_ok());
        assert!(cache.get(PreviewRenderer::ShaderBrush, GradientType::Linear, &stops, 37., extent).is_ok());
        stops.insert(1, (0.3, gpui::white()));
        stops.insert(2, (0.7, gpui::black()));
        assert!(cache.get(PreviewRenderer::ShaderPaint, GradientType::Linear, &stops, 37., extent).is_ok());
        assert!(cache.get(PreviewRenderer::ShaderBrush, GradientType::Linear, &stops, 37., extent).is_err());
        assert!(cache.get(PreviewRenderer::ShaderPaint, GradientType::Radial, &stops, 37., extent).is_ok());
        assert!(cache.get(PreviewRenderer::ShaderBrush, GradientType::Radial, &stops, 37., extent).is_err());
        let Material::Paint(conic) =
            cache.get(PreviewRenderer::ShaderPaint, GradientType::Conic, &stops, 37., extent).unwrap()
        else {
            panic!("paint expected")
        };
        assert_eq!(conic.kind(), xgpui_shader::GradientKind::Conic { center: [0.5; 2], angle: 37. });
        assert_eq!(conic.stops().len(), stops.len());
        assert!(cache.get(PreviewRenderer::ShaderBrush, GradientType::Conic, &stops, 37., extent).is_err());
        assert_eq!(stops.len(), 4);
    }
    #[cfg(feature = "test-support")]
    #[test]
    fn renderer_switching_preserves_existing_linear_controls() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (view, cx) = app.add_window_view(|_, cx| GradientBuilder::new(crate::theme::default_look(), cx));
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            view.rotation_deg = 37.;
            cx.notify();
        });
        cx.run_until_parked();
        let original = view.update(cx, |view, cx| view.preview_stops(cx));
        let selector = cx.update(|_, cx| view.read(cx).renderer_selector.clone());
        let types = cx.update(|_, cx| view.read(cx).type_selector.clone());
        for (type_id, kind) in [
            ("linear", GradientType::Linear),
            ("radial", GradientType::Radial),
            ("conic", GradientType::Conic),
            ("linear", GradientType::Linear),
        ] {
            types.update(cx, |_, cx| {
                cx.emit(SelectorEvent::SelectionChanged { item_id: type_id.into(), label: type_id.into() })
            });
            cx.run_until_parked();
            for id in ["shader_paint", "shader_brush", "render", "render_async", "quads"] {
                selector.update(cx, |_, cx| {
                    cx.emit(SelectorEvent::SelectionChanged { item_id: id.into(), label: id.into() })
                });
                cx.run_until_parked();
                view.update(cx, |view, cx| {
                    assert_eq!(view.rotation_deg, 37.);
                    assert_eq!(view.preview_stops(cx), original);
                    assert_eq!(view.selected_tab, BuilderTab::Gradients);
                    assert_eq!(view.gradient_type, kind);
                    if view.preview_renderer.is_shader() {
                        assert!(!view.uses_render_preview(cx));
                    }
                });
            }
        }
    }
}
