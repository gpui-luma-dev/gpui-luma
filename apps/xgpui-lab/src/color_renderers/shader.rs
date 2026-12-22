use super::{ColorFieldBackgroundPainter, Hsv, Model};
use std::sync::Arc;
use xgpui_shader::{
    WindowShaderExt,
    instanced::{InstanceField, ShaderInstance, ShaderProgram},
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Parameters {
    model: f32,
    hue: f32,
    saturation: f32,
    value: f32,
}

impl Parameters {
    fn new(model: Model, hsv: Hsv) -> Self {
        Self { model: model as u8 as f32, hue: hsv.h, saturation: hsv.s, value: hsv.v }
    }
}

impl ShaderInstance for Parameters {
    const FIELDS: &'static [InstanceField] = &[
        InstanceField { name: "model", offset: 0, components: 1 },
        InstanceField { name: "hue", offset: 4, components: 1 },
        InstanceField { name: "saturation", offset: 8, components: 1 },
        InstanceField { name: "value", offset: 12, components: 1 },
    ];
}

/// All models share one compiled program, including after changing the field shape.
pub(super) struct FieldShader(ShaderProgram<Parameters>);

impl FieldShader {
    pub fn new() -> anyhow::Result<Self> {
        let code = format!("{}\n{}", xgpui_color::WGSL_COLOR_MATH, include_str!("field.wgsl"));
        ShaderProgram::new(&code).map(Self)
    }

    pub fn painter(&self, model: Model) -> ColorFieldBackgroundPainter {
        let program = self.0.clone();
        Arc::new(move |bounds, hsv, window, _| {
            window.paint_custom_shader(bounds, &program, Parameters::new(model, hsv))
        })
    }
}

#[cfg(all(test, feature = "test-support", target_os = "macos"))]
mod tests {
    use super::*;
    use gpui::{Bounds, ContentMask, DevicePixels, PlatformHeadlessRenderer, ScaledPixels, Scene, ShaderDraw, point, size};

    #[test]
    #[ignore = "requires a native Metal device"]
    fn all_models_match_sdk_samples_at_1x_and_2x() -> anyhow::Result<()> {
        let mut renderer = gpui_apple::metal_renderer::MetalHeadlessRenderer::new()?;
        let program = FieldShader::new()?;
        for model in Model::ALL {
            let sdk = model.sdk();
            let domain = model.domain();
            for scale in [1., 2.] {
                let width = (97. * scale) as u32;
                let height = if domain.is_circle() {
                    width
                } else {
                    (61. * scale) as u32
                };
                let bounds = Bounds::new(
                    point(ScaledPixels(0.), ScaledPixels(0.)),
                    size(ScaledPixels(width as f32), ScaledPixels(height as f32)),
                );
                for hsv in [model.initial(), Hsv { h: 35., s: 0.5, v: 0.3, a: 1. }] {
                    let mut data = [[0.; 4]; gpui::SHADER_DATA_SLOTS];
                    data[0] = bytemuck::cast(Parameters::new(model, hsv));
                    let mut scene = Scene::default();
                    scene.insert_primitive(gpui::Primitive::Shader(ShaderDraw {
                        order: 0,
                        bounds,
                        content_mask: ContentMask { bounds },
                        opacity: 1.,
                        scale_factor: scale,
                        program: program.0.scene_program(),
                        data,
                        path_mask: None,
                        glyph_mask: None,
                    }));
                    scene.finish();
                    let image = renderer
                        .render_scene_to_image(&scene, size(DevicePixels(width as i32), DevicePixels(height as i32)))?;
                    for x in [0, width / 6, width / 3, width / 2, width * 2 / 3, width - 1] {
                        for y in [0, height / 4, height / 2, height * 3 / 4, height - 1] {
                            let uv = ((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
                            let actual = image.get_pixel(x, y).0;
                            // The headless target composites over black. A sample near a sloping
                            // edge includes fractional coverage, even at the triangle's apex.
                            let coverage = if model == Model::Triangle {
                                let slope = width as f32 / (2. * height as f32);
                                let inset = uv.1 * 0.5 - (uv.0 - 0.5).abs();
                                (0.5 + inset * width as f32 / slope.hypot(1.)).clamp(0., 1.)
                            } else if domain.is_circle() {
                                let radius = (uv.0 - 0.5).hypot(uv.1 - 0.5);
                                (0.5 + (0.5 - radius) * width as f32).clamp(0., 1.)
                            } else {
                                1.
                            };
                            let color = if model == Model::Hsl && x as f32 + 0.5 >= width as f32 - 6. * scale {
                                if uv.1 < 0.5 { gpui::white() } else { gpui::black() }
                            } else {
                                sdk.color_at_uv(&hsv, uv)
                            };
                            let rgb = color.to_rgb();
                            let expected = [rgb.r, rgb.g, rgb.b].map(|c| (c * coverage * 255.).round() as u8);
                            assert!(
                                actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 3),
                                "{model:?} {scale}× at {uv:?} got {actual:?}, expected {expected:?}"
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
