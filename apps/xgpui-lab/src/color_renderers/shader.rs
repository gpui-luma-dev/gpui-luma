use super::{ColorFieldBackgroundPainter, ColorFieldState, Hsv, Model, Space};
use std::sync::Arc;
use gpui::Focusable;
use xgpui_shader::{
    WindowShaderExt,
    instanced::{InstanceField, ShaderInstance, ShaderProgram},
};

// Use the same theme tokens as the SDK overlay. Each vector packs encoded
// sRGB and a stroke width in logical pixels.
pub(super) fn strokes(control: &'static str, edge: &'static str, focused: bool, hovered: bool) -> ([f32; 4], [f32; 4]) {
    use xgpui_luma::{
        style::{PartRead, StyleStates, lss::PartId},
        theme::InteractionState,
    };
    let live = InteractionState { focused, hovered, ..Default::default() };
    let style = xgpui_luma_color::style::color_control_style(control).resolve_states(StyleStates::new(live), 1.);
    let stroke = |part| {
        let part = style.part(PartId::new(part));
        let rgb = part.color("border").to_rgb();
        [rgb.r, rgb.g, rgb.b, part.number("border_width")]
    };
    (stroke(edge), stroke("thumb"))
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Parameters {
    model: f32,
    hue: f32,
    saturation: f32,
    value: f32,
    space: f32,
    preview: f32,
    thumb_uv: [f32; 2],
    thumb: [f32; 4],
    edge: [f32; 4],
    outline: [f32; 4],
}

impl Parameters {
    fn new(model: Model, hsv: Hsv, space: Space) -> Self {
        Self {
            model: model as u8 as f32,
            hue: hsv.h,
            saturation: hsv.s,
            value: hsv.v,
            space: space as u8 as f32,
            preview: 0.,
            thumb_uv: [-1.; 2],
            thumb: [0.; 4],
            edge: [0.; 4],
            outline: [0., 0., 0., 1.],
        }
    }
}

impl ShaderInstance for Parameters {
    const FIELDS: &'static [InstanceField] = &[
        InstanceField { name: "model", offset: 0, components: 1 },
        InstanceField { name: "hue", offset: 4, components: 1 },
        InstanceField { name: "saturation", offset: 8, components: 1 },
        InstanceField { name: "value", offset: 12, components: 1 },
        InstanceField { name: "space", offset: 16, components: 1 },
        InstanceField { name: "preview", offset: 20, components: 1 },
        InstanceField { name: "thumb_uv", offset: 24, components: 2 },
        InstanceField { name: "thumb", offset: 32, components: 4 },
        InstanceField { name: "edge", offset: 48, components: 4 },
        InstanceField { name: "outline", offset: 64, components: 4 },
    ];
}

/// The encoded program also handles clipped previews on SDR windows.
pub(super) struct FieldShader {
    srgb: ShaderProgram<Parameters>,
    p3: Result<ShaderProgram<Parameters>, String>,
}

impl FieldShader {
    pub fn new() -> anyhow::Result<Self> {
        let code =
            format!("{}\n{}\n{}", xgpui_color::WGSL_COLOR_MATH, include_str!("thumb.wgsl"), include_str!("field.wgsl"));
        Ok(Self {
            srgb: ShaderProgram::new(&code)?,
            p3: ShaderProgram::new_linear_p3(&code).map_err(|err| err.to_string()),
        })
    }

    fn painter(
        &self,
        model: Model,
        space: Space,
        configure: impl Fn(&mut Parameters, Hsv, gpui::Bounds<gpui::Pixels>, &gpui::Window) + Send + Sync + 'static,
    ) -> ColorFieldBackgroundPainter {
        let srgb = self.srgb.clone();
        let wide = self.p3.clone();
        Arc::new(move |bounds, hsv, window, _| {
            let mut params = Parameters::new(model, hsv, space);
            configure(&mut params, hsv, bounds, window);
            let program = match space {
                Space::Srgb => &srgb,
                Space::P3 if window.color_status().effective() == gpui::WindowColorMode::WideGamutSdr => {
                    wide.as_ref().map_err(|err| anyhow::anyhow!("{err}"))?
                }
                Space::P3 => {
                    params.preview = 1.;
                    &srgb
                }
            };
            window.paint_custom_shader(bounds, program, params)
        })
    }

    pub fn combined(
        &self,
        state: &ColorFieldState,
        model: Model,
        space: Space,
        cx: &gpui::App,
    ) -> ColorFieldBackgroundPainter {
        let focus = state.focus_handle(cx);
        let radius = state.drawn_thumb_size() * 0.5;
        let sdk = model.sdk();
        let domain = model.domain();
        self.painter(model, space, move |params, hsv, bounds, window| {
            let (u, v) = domain.clamp_uv(sdk.uv_from_hsv(&hsv));
            params.thumb = [u, v, radius, 0.];
            (params.edge, params.outline) = strokes(
                xgpui_luma_color::color_field::COLOR_FIELD_STYLE,
                "field",
                focus.is_focused(window),
                bounds.contains(&window.mouse_position()),
            );
        })
    }

    pub fn attach(
        &self,
        state: ColorFieldState,
        model: Model,
        space: Space,
        watch: impl Fn(ColorFieldBackgroundPainter) -> ColorFieldBackgroundPainter,
    ) -> ColorFieldState {
        let state = state.background_painter(watch(self.painter(model, space, |_, _, _, _| {})));
        if space == Space::P3 {
            let sdk = model.sdk();
            state.thumb_painter(watch(self.painter(model, space, move |params, hsv, _, _| {
                params.thumb_uv = sdk.uv_from_hsv(&hsv).into();
            })))
        } else {
            state
        }
    }
}

#[cfg(all(test, feature = "test-support", target_os = "macos"))]
pub(super) mod tests {
    use super::*;
    use gpui::{Bounds, ContentMask, DevicePixels, PlatformHeadlessRenderer, ScaledPixels, Scene, ShaderDraw, point, size};

    pub(in crate::color_renderers) fn scene<T: ShaderInstance + bytemuck::Pod>(
        program: &ShaderProgram<T>,
        params: T,
        bounds: Bounds<ScaledPixels>,
        scale: f32,
    ) -> Scene {
        let mut data = [[0.; 4]; gpui::SHADER_DATA_SLOTS];
        let slots = bytemuck::cast_slice(std::slice::from_ref(&params));
        data[..slots.len()].copy_from_slice(slots);
        let mut scene = Scene::default();
        scene.insert_primitive(gpui::Primitive::Shader(ShaderDraw {
            order: 0,
            bounds,
            content_mask: ContentMask { bounds },
            opacity: 1.,
            scale_factor: scale,
            program: program.scene_program(),
            data,
            path_mask: None,
            glyph_mask: None,
        }));
        scene.finish();
        scene
    }

    #[test]
    #[ignore = "requires a native Metal device"]
    fn native_p3_fields_thumbs_and_clipped_previews_match_cpu() -> anyhow::Result<()> {
        use xgpui_color::{EncodedRgb, GamutMapping, Oklch, RgbSpace};
        let mut renderer = gpui_apple::metal_renderer::MetalHeadlessRenderer::new()?;
        let shader = FieldShader::new()?;
        let p3 = shader.p3.map_err(anyhow::Error::msg)?;
        let bounds =
            Bounds::new(point(ScaledPixels(0.), ScaledPixels(0.)), size(ScaledPixels(101.), ScaledPixels(101.)));
        let extent = size(DevicePixels(101), DevicePixels(101));
        let space = RgbSpace::DisplayP3;
        for model in Model::ALL {
            let sdk = model.sdk();
            let mut hsv = model.initial();
            let uv = if model.is_wheel() {
                (95.5 / 101., 0.5)
            } else {
                (35.5 / 101., 45.5 / 101.)
            };
            sdk.apply_uv(&mut hsv, uv);
            let expected = if model == Model::Oklch {
                let radius = f64::from(hsv.s);
                let l = 1. - radius * (0.65 - 0.5 * f64::from(hsv.v));
                Oklch::new(l, radius * 0.33, f64::from(hsv.h))?
                    .to_oklab()?
                    .to_linear(space)?
                    .map_gamut(space, GamutMapping::ReduceChroma)?
            } else {
                let rgb = sdk.color_at_uv(&hsv, uv).to_rgb();
                EncodedRgb::new(space, [rgb.r, rgb.g, rgb.b].map(f64::from))?.decode()?
            };
            let params = Parameters::new(model, hsv, Space::P3);
            let mut thumb = params;
            thumb.thumb_uv = sdk.uv_from_hsv(&hsv).into();
            renderer.set_color_mode(gpui::WindowColorMode::WideGamutSdr)?;
            let x = (uv.0 * 101.) as usize;
            let y = (uv.1 * 101.) as usize;
            let [u, v] = thumb.thumb_uv;
            let mut combined = params;
            combined.thumb = [u, v, 8., 0.];
            let center = ((8. + v * 85.) as usize) * 101 + (8. + u * 85.) as usize;
            for (data, index) in [(params, y * 101 + x), (thumb, 50 * 101 + 50), (combined, center)] {
                let image = renderer.render_scene_to_linear_p3(&scene(&p3, data, bounds, 1.), extent)?;
                let actual = image.pixels[index].map(crate::color_demos::half);
                for (a, b) in actual.into_iter().zip(expected.components()) {
                    assert!((a - b).abs() < 0.005, "{model:?} P3 channel {a} != {b}");
                }
            }
            renderer.set_color_mode(gpui::WindowColorMode::Default)?;
            thumb.preview = 1.;
            let image = renderer.render_scene_to_image(&scene(&shader.srgb, thumb, bounds, 1.), extent)?;
            let expected = expected.map_gamut(RgbSpace::Srgb, GamutMapping::Clip)?.encode()?.components();
            for (a, b) in image.get_pixel(50, 50).0.into_iter().zip(expected) {
                assert!(a.abs_diff((b * 255.).round() as u8) <= 3, "{model:?} preview {a} != {b}");
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a native Metal device"]
    fn combined_field_moves_the_fill_and_both_rings() -> anyhow::Result<()> {
        let mut renderer = gpui_apple::metal_renderer::MetalHeadlessRenderer::new()?;
        let shader = FieldShader::new()?;
        let bounds =
            Bounds::new(point(ScaledPixels(0.), ScaledPixels(0.)), size(ScaledPixels(202.), ScaledPixels(202.)));
        let model = Model::HueValue;
        let mut params = Parameters::new(model, model.initial(), Space::Srgb);
        for (u, x) in [(0., 16), (1., 186)] {
            params.thumb = [u, 0.5, 8., 0.];
            params.edge = [1., 1., 1., 1.];
            let image = renderer.render_scene_to_image(
                &scene(&shader.srgb, params, bounds, 2.),
                size(DevicePixels(202), DevicePixels(202)),
            )?;
            assert_eq!(image.get_pixel(0, 170).0, [255; 4]);
            assert_eq!(image.get_pixel(201, 170).0, [255; 4]);
            let pixel = |y| image.get_pixel(x, y).0;
            assert!(pixel(101)[0].abs_diff(128) <= 1 && pixel(101)[1] == 0);
            // The sample center is a quarter logical pixel off the vertical axis.
            assert!(pixel(114)[..3].iter().all(|&c| c >= 252));
            assert!(pixel(116)[..3].iter().all(|&c| c <= 3));
        }
        Ok(())
    }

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
                    let scene = scene(&program.srgb, Parameters::new(model, hsv, Space::Srgb), bounds, scale);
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
