use super::{HUE, Kind, Space, COMBINED, THUMB};
use crate::color_renderers::p3::{self, raster::Texture};
use anyhow::{Context as _, Result};
use gpui::{App, Bounds, Hsla, Image, Pixels, RenderImage, Window, WindowColorMode, point, px, size};
use std::{
    f32::consts::TAU,
    sync::{Arc, Mutex, OnceLock},
};
use xgpui_color::{EncodedRgb, LinearRgb, RgbSpace};
use xgpui_luma_color::{
    color_arc::{ColorArcDelegate, ColorArcTrackContext, RasterArcDelegate},
    color_ring::{ColorRingTrackContext, ColorRingTrackDelegate, RasterRingDelegate},
};
use xgpui_shader::{
    WindowShaderExt,
    instanced::{InstanceField, ShaderInstance, ShaderProgram},
};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Band {
    thickness: f32,
    start: f32,
    sweep: f32,
    edge: f32,
}

impl Band {
    // Clockwise turns from twelve o'clock. In the gap, use the nearest round cap.
    fn sample(self, x: f32, y: f32, radius: f32) -> (f32, f32) {
        let turn = (x.atan2(-y) / TAU - self.start).rem_euclid(1.);
        let mid = radius - self.thickness / 2.;
        let (position, distance) = if turn <= self.sweep {
            (turn / self.sweep, (x.hypot(y) - mid).abs())
        } else {
            let t = if turn > (1. + self.sweep) * 0.5 { 0. } else { 1. };
            let angle = (self.start + t * self.sweep) * TAU;
            (t, (x - mid * angle.sin()).hypot(y + mid * angle.cos()))
        };
        (position, self.thickness / 2. - distance)
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Parameters {
    band: [f32; 4],
    color: [f32; 4],
    thumb: [f32; 4],
    edge: [f32; 4],
    outline: [f32; 4],
}

impl ShaderInstance for Parameters {
    const FIELDS: &'static [InstanceField] = &[
        InstanceField { name: "band", offset: 0, components: 4 },
        InstanceField { name: "color", offset: 16, components: 4 },
        InstanceField { name: "thumb", offset: 32, components: 4 },
        InstanceField { name: "edge", offset: 48, components: 4 },
        InstanceField { name: "outline", offset: 64, components: 4 },
    ];
}

impl Parameters {
    fn new(kind: Kind, band: Band, space: Space, wide: bool) -> Self {
        let channel = match kind {
            Kind::HueRing | Kind::HueArc => 0.,
            Kind::SaturationRing | Kind::SaturationArc => 1.,
            Kind::LightnessRing | Kind::LightnessArc => 2.,
        };
        Self {
            band: [band.thickness, band.start, band.sweep, band.edge],
            color: [channel, HUE / 360., space as u8 as f32, f32::from(wide)],
            thumb: [0.; 4],
            edge: [0.; 4],
            outline: [0., 0., 0., 1.],
        }
    }
}

fn program(wide: bool) -> Result<&'static ShaderProgram<Parameters>> {
    static PROGRAMS: [OnceLock<Result<ShaderProgram<Parameters>, String>>; 2] = [const { OnceLock::new() }; 2];
    PROGRAMS[wide as usize]
        .get_or_init(|| {
            let code = format!(
                "{}\n{}\n{}",
                xgpui_color::WGSL_COLOR_MATH,
                include_str!("../thumb.wgsl"),
                include_str!("track.wgsl")
            );
            if wide {
                ShaderProgram::new_linear_p3(&code)
            } else {
                ShaderProgram::new(&code)
            }
            .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| anyhow::anyhow!("{e}"))
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    band: Band,
    side: f32,
    pixels: u32,
    wide: bool,
}

impl Key {
    fn pixel(self, kind: Kind, x: u32, y: u32) -> Result<Option<(LinearRgb, f32)>> {
        let scale = self.pixels as f32 / self.side;
        let radius = self.side / 2.;
        let offset = |i: u32| (i as f32 + 0.5) / scale - radius;
        let (t, inset) = self.band.sample(offset(x), offset(y), radius);
        let alpha = (inset * scale + 0.5).clamp(0., 1.);
        if alpha == 0. {
            return Ok(None);
        }
        let rgb = if inset < self.band.edge && self.band.edge > 0. {
            [0.5; 3]
        } else {
            let c = kind.color(t).to_rgb();
            [c.r, c.g, c.b].map(f64::from)
        };
        Ok(Some((EncodedRgb::new(RgbSpace::DisplayP3, rgb)?.decode()?, alpha)))
    }

    fn texture(self, kind: Kind) -> Result<Texture> {
        let mut pixels = Vec::with_capacity((self.pixels * self.pixels) as usize);
        for y in 0..self.pixels {
            for x in 0..self.pixels {
                pixels.push(match self.pixel(kind, x, y)? {
                    None => [0.; 4],
                    Some((color, a)) => {
                        let [r, g, b] = color.components().map(|v| v as f32);
                        [r, g, b, a]
                    }
                });
            }
        }
        Texture::from_pixels(self.pixels, self.pixels, pixels, self.wide)
    }

    // Use the same snapped vector cells as the fields. Subdivide only the
    // cells along the outlines and caps to preserve device-pixel coverage.
    fn vector(self, kind: Kind, bounds: Bounds<Pixels>, window: &mut Window) -> Result<()> {
        let painter = p3::wide_painter(window)?;
        let scale = window.scale_factor();
        let stride = scale.round().max(1.) as u32;
        let origin = |v: Pixels| (v.as_f32() * scale).round();
        let left = origin(bounds.left());
        let top = origin(bounds.top());
        let cell = |x: u32, y: u32, w: u32, h: u32| {
            Bounds::new(
                point(px((left + x as f32) / scale), px((top + y as f32) / scale)),
                size(px(w as f32 / scale), px(h as f32 / scale)),
            )
        };
        let radius = self.side / 2.;
        let center = |i: u32| (i as f32 + stride as f32 * 0.5) / scale - radius;
        let margin = stride as f32 / scale;
        for y in (0..self.pixels).step_by(stride as usize) {
            for x in (0..self.pixels).step_by(stride as usize) {
                let (t, inset) = self.band.sample(center(x), center(y), radius);
                if inset < -margin {
                    continue;
                }
                if inset > self.band.edge + margin {
                    let rgb = kind.color(t).to_rgb();
                    let color = EncodedRgb::new(RgbSpace::DisplayP3, [rgb.r, rgb.g, rgb.b].map(f64::from))?.decode()?;
                    p3::fill(painter.as_ref(), window, cell(x, y, stride, stride), px(0.), color, 1.)?;
                    continue;
                }
                for j in y..(y + stride).min(self.pixels) {
                    for i in x..(x + stride).min(self.pixels) {
                        if let Some((color, alpha)) = self.pixel(kind, i, j)? {
                            p3::fill(painter.as_ref(), window, cell(i, j, 1, 1), px(0.), color, alpha)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

enum Painter {
    Vector,
    // The SDK emits PNG data. Decode synchronously so draw one includes the actual track.
    Raster(gpui::SvgRenderer, OnceLock<Result<Arc<RenderImage>, String>>),
    P3Raster(Mutex<Option<(Key, Arc<Texture>)>>),
    Shader,
    Combined(OnceLock<Band>),
}

pub(super) struct Track {
    kind: Kind,
    space: Space,
    painter: Painter,
    pub error: OnceLock<String>,
}

impl Track {
    pub fn new(kind: Kind, index: usize, space: Space, cx: &App) -> Self {
        let painter = match (index, space) {
            (0, _) => Painter::Vector,
            (1, Space::Srgb) => Painter::Raster(cx.svg_renderer(), OnceLock::new()),
            (1, Space::P3) => Painter::P3Raster(Mutex::new(None)),
            (COMBINED, _) => Painter::Combined(OnceLock::new()),
            _ => Painter::Shader,
        };
        Self { kind, space, painter, error: OnceLock::new() }
    }

    pub fn release(&self, cx: &mut App) {
        if let Painter::Raster(_, image) = &self.painter
            && let Some(Ok(image)) = image.get()
        {
            cx.drop_image(image.clone(), None);
        }
    }

    fn paint(
        &self,
        band: Band,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        image: impl FnOnce() -> Option<Arc<Image>>,
    ) {
        if let Painter::Combined(geometry) = &self.painter {
            // The SDK resolves the edge and angles. Each dial has fixed geometry.
            geometry.get_or_init(|| band);
            return;
        }
        let result = self.draw(band, bounds, window, image);
        self.report(result, window);
    }

    pub fn combined(&self, bounds: Bounds<Pixels>, t: f32, focused: bool, window: &mut Window) {
        let Painter::Combined(geometry) = &self.painter else {
            return;
        };
        let wide = self.space == Space::P3 && window.color_status().effective() == WindowColorMode::WideGamutSdr;
        let result = geometry.get().context("Missing dial geometry").and_then(|band| {
            let mut params = Parameters::new(self.kind, *band, self.space, wide);
            params.thumb = [t, THUMB * 0.5, 0., 0.];
            let (control, edge) = if band.sweep == 1. {
                (xgpui_luma_color::color_ring::COLOR_RING_STYLE, "outer_edge")
            } else {
                (xgpui_luma_color::color_arc::COLOR_ARC_STYLE, "edge")
            };
            (params.edge, params.outline) = crate::color_renderers::shader::strokes(
                control,
                edge,
                focused,
                bounds.contains(&window.mouse_position()),
            );
            window.paint_custom_shader(bounds, program(wide)?, params)
        });
        self.report(result, window);
    }

    fn report(&self, result: Result<()>, window: &mut Window) {
        if let Err(err) = result
            && self.error.set(err.to_string()).is_ok()
        {
            window.on_next_frame(|window, _| window.refresh());
        }
    }

    fn draw(
        &self,
        band: Band,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        image: impl FnOnce() -> Option<Arc<Image>>,
    ) -> Result<()> {
        let wide = self.space == Space::P3 && window.color_status().effective() == WindowColorMode::WideGamutSdr;
        let side = bounds.size.width.as_f32();
        if side <= 0. {
            return Ok(());
        }
        let pixels = (side * window.scale_factor()).round().max(1.) as u32;
        let key = Key { band, side, pixels, wide };
        match &self.painter {
            Painter::Shader | Painter::Combined(_) => {
                window.paint_custom_shader(bounds, program(wide)?, Parameters::new(self.kind, band, self.space, wide))
            }
            Painter::Vector => key.vector(self.kind, bounds, window),
            Painter::Raster(svg, cache) => {
                // A dial has fixed geometry, channel and edge color for its lifetime.
                let decoded = cache
                    .get_or_init(|| {
                        image()
                            .context("Missing SDK raster")
                            .and_then(|png| png.to_image_data(svg.clone()))
                            .map_err(|e| e.to_string())
                    })
                    .as_ref()
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                window.paint_image(bounds, bounds, Default::default(), decoded.clone(), 0, false)
            }
            Painter::P3Raster(cache) => {
                let mut cache = cache.lock().unwrap_or_else(|err| err.into_inner());
                let texture = match cache.as_ref() {
                    Some((old, texture)) if *old == key => texture,
                    _ => &cache.insert((key, Arc::new(key.texture(self.kind)?))).1,
                };
                window.paint_custom(
                    gpui::CustomGeometry::RoundedRect { bounds, corner_radii: Default::default() },
                    texture.clone(),
                );
                Ok(())
            }
        }
    }

    fn thumb(&self, t: f32) -> Hsla {
        // SDK thumb fills only accept sRGB. Keep the chrome and reveal the actual
        // wide-gamut band through its center instead of covering it with an sRGB fill.
        if self.space == Space::P3 {
            gpui::transparent_black()
        } else {
            self.kind.color(t)
        }
    }
}

impl ColorRingTrackDelegate for Track {
    fn paint_domain_track(&self, c: &ColorRingTrackContext, bounds: Bounds<Pixels>, window: &mut Window) {
        let band = Band { thickness: c.ring_thickness_px(), start: c.rotation_turns(), sweep: 1., edge: 0. };
        self.paint(band, bounds, window, || {
            let raster = match self.kind {
                Kind::HueRing => RasterRingDelegate::hue(1., 0.5),
                Kind::SaturationRing => RasterRingDelegate::saturation(HUE, 1.),
                _ => RasterRingDelegate::lightness(HUE, 1.),
            };
            raster.raster_cached_image(c, bounds.size)
        });
    }

    fn get_color_for_context(&self, _: &ColorRingTrackContext, t: f32) -> Hsla {
        self.thumb(t)
    }
}

impl ColorArcDelegate for Track {
    fn paint_domain_track(&self, c: &ColorArcTrackContext, bounds: Bounds<Pixels>, window: &mut Window) {
        let band =
            Band { thickness: c.arc_thickness_px(), start: c.start_turns(), sweep: c.sweep_turns(), edge: c.edge().1 };
        self.paint(band, bounds, window, || {
            let raster = match self.kind {
                Kind::HueArc => RasterArcDelegate::hue(1., 0.5),
                Kind::SaturationArc => RasterArcDelegate::saturation(HUE, 1.),
                _ => RasterArcDelegate::lightness(HUE, 1.),
            };
            raster.raster_cached_image(c, bounds.size)
        });
    }

    fn get_color_for_context(&self, _: &ColorArcTrackContext, t: f32) -> Hsla {
        self.thumb(t)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[test]
    fn tracks_cover_the_band_and_round_caps_but_leave_the_center_and_gap_clear() -> Result<()> {
        for wide in [true, false] {
            program(wide)?;
        }
        let band = Band { thickness: 30., start: 0., sweep: 1., edge: 0. };
        for (x, y, t) in [(0., -85., 0.), (85., 0., 0.25), (0., 85., 0.5), (-85., 0., 0.75)] {
            let (position, inset) = band.sample(x, y, 100.);
            // Converting atan2 to turns can round even at the cardinal points.
            assert!((position - t).abs() <= f32::EPSILON, "({x}, {y}) expected {t} turns, got {position}");
            assert_eq!(inset, 15.);
        }
        let arc = Band { start: 0.625, sweep: 0.75, edge: 1.6, ..band };
        assert!(arc.sample(0., 0., 100.).1 < 0.);
        assert!(arc.sample(0., 85., 100.).1 < 0.);
        for (x, t) in [(-55., 0.), (55., 1.)] {
            let (position, inset) = arc.sample(x, 66., 100.);
            assert_eq!(position, t);
            assert!(inset > 0.);
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a native Metal device"]
    fn metal_tracks_match_cpu_in_srgb_p3_and_preview() -> Result<()> {
        use crate::color_renderers::shader::tests::scene;
        use gpui::{DevicePixels, PlatformHeadlessRenderer, ScaledPixels};
        use xgpui_color::GamutMapping;
        let mut renderer = gpui_apple::metal_renderer::MetalHeadlessRenderer::new()?;
        let extent = size(DevicePixels(202), DevicePixels(202));
        let bounds =
            Bounds::new(point(ScaledPixels(0.), ScaledPixels(0.)), size(ScaledPixels(202.), ScaledPixels(202.)));
        for kind in Kind::ALL {
            let arc = matches!(kind, Kind::HueArc | Kind::SaturationArc | Kind::LightnessArc);
            let band = if arc {
                Band { thickness: 20., start: 0.625, sweep: 0.75, edge: 1.6 }
            } else {
                Band { thickness: 20., start: 0., sweep: 1., edge: 0. }
            };
            for (space, wide) in [(Space::Srgb, false), (Space::P3, false), (Space::P3, true)] {
                let key = Key { band, side: 101., pixels: 202, wide };
                for combined in [false, true] {
                    let mut params = Parameters::new(kind, band, space, wide);
                    // Put the combined thumb at twelve o'clock on both geometries.
                    if combined {
                        params.thumb = [if arc { 0.5 } else { 0. }, 9., 0., 0.];
                        params.edge = [1., 1., 1., 1.];
                    }
                    let scene = scene(program(wide)?, params, bounds, 2.);
                    renderer.set_color_mode(if wide {
                        WindowColorMode::WideGamutSdr
                    } else {
                        WindowColorMode::Default
                    })?;
                    let linear = wide.then(|| renderer.render_scene_to_linear_p3(&scene, extent)).transpose()?;
                    let encoded = (!wide).then(|| renderer.render_scene_to_image(&scene, extent)).transpose()?;
                    let channel = |x: usize| {
                        if let Some(image) = &linear {
                            crate::color_demos::half(image.pixels[20 * 202 + x][0])
                        } else {
                            encoded.as_ref().unwrap().get_pixel(x as u32, 20).0[0] as f64 / 255.
                        }
                    };
                    if combined {
                        if !arc && space == Space::Srgb {
                            let ring = encoded.as_ref().unwrap();
                            for x in [0, 40, 161, 201] {
                                assert!(
                                    ring.get_pixel(x, 101).0[..3].iter().all(|&c| c >= 252),
                                    "{kind:?} edge at {x}"
                                );
                            }
                        }
                        assert!(channel(115) > 0.98 && channel(117) < 0.02, "{kind:?} thumb rings");
                    }
                    for (x, y) in
                        [(101, 101), (20, 101), (101, 20), (182, 101), (101, 182), (48, 165), (154, 165), (145, 38)]
                    {
                        let sample = if combined && (x, y) == (101, 20) {
                            // The thumb has a solid selection fill, not the band gradient.
                            let rgb = kind.color(params.thumb[0]).to_rgb();
                            Some((
                                EncodedRgb::new(RgbSpace::DisplayP3, [rgb.r, rgb.g, rgb.b].map(f64::from))?.decode()?,
                                1.,
                            ))
                        } else {
                            key.pixel(kind, x, y)?
                        };
                        let actual = if let Some(image) = &linear {
                            image.pixels[(y * 202 + x) as usize].map(crate::color_demos::half)
                        } else {
                            encoded.as_ref().unwrap().get_pixel(x, y).0.map(|v| v as f64 / 255.)
                        };
                        let Some((color, _)) = sample else {
                            // The headless target composites over opaque black.
                            assert!(actual[..3].iter().all(|v| *v < 0.01), "{kind:?} gap {x},{y} {actual:?}");
                            continue;
                        };
                        let expected = if wide {
                            color.components()
                        } else if space == Space::P3 {
                            color.map_gamut(RgbSpace::Srgb, GamutMapping::Clip)?.encode()?.components()
                        } else {
                            color.encode()?.components()
                        };
                        for (a, b) in actual.iter().zip(expected) {
                            assert!(
                                (a - b).abs() < 0.015,
                                "{kind:?} {space:?} wide={wide} {x},{y} {actual:?} != {expected:?}"
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
