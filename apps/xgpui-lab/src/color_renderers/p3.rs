//! App Lab replacements for the two sRGB-only SDK backgrounds.
pub(super) mod raster;

use super::{ColorFieldBackgroundPainter, Hsv, Model};
use anyhow::Result;
use gpui::{Bounds, Pixels, Window, WindowColorMode, point, px, size};
use std::sync::Arc;
use xgpui_color::{EncodedRgb, GamutMapping, LinearRgb, Oklch, RgbSpace};
use xgpui_gamut::{WideColor, instanced::WidePainter};
use xgpui_luma_color::color_field::ColorFieldModel2D;

pub(super) use raster::raster;

const P3: RgbSpace = RgbSpace::DisplayP3;

struct Samples {
    model: Model,
    sdk: Arc<dyn ColorFieldModel2D>,
    hsv: Hsv,
}

impl Samples {
    fn new(model: Model, hsv: Hsv) -> Self {
        Self { model, sdk: model.sdk(), hsv }
    }

    fn color(&self, uv: (f32, f32)) -> Result<LinearRgb> {
        if self.model == Model::Oklch {
            // Reduce chroma against P3 directly. The SDK's preview has already lost
            // any chroma outside sRGB and cannot be used for this wheel.
            let mut hsv = self.hsv;
            self.sdk.apply_uv(&mut hsv, uv);
            let radius = f64::from(hsv.s);
            let l = 1. - radius * (0.65 - 0.5 * f64::from(hsv.v));
            return Ok(Oklch::new(l, 0.33 * radius, f64::from(hsv.h))?
                .to_oklab()?
                .to_linear(P3)?
                .map_gamut(P3, GamutMapping::ReduceChroma)?);
        }
        // All other models operate on RGB components. Display P3 shares the
        // sRGB transfer curve, including for the linear white-mix wheel.
        let rgb = self.sdk.color_at_uv(&self.hsv, uv).to_rgb();
        Ok(EncodedRgb::new(P3, [rgb.r, rgb.g, rgb.b].map(f64::from))?.decode()?)
    }

    fn background(&self, uv: (f32, f32), width: f32) -> Result<LinearRgb> {
        if self.model == Model::Hsl && uv.0 * width >= width - 6. {
            return Ok(LinearRgb::new(P3, [if uv.1 < 0.5 { 1. } else { 0. }; 3])?);
        }
        self.color(uv)
    }
}

pub(super) fn selection(model: Model, hsv: Hsv) -> Result<LinearRgb> {
    let samples = Samples::new(model, hsv);
    samples.color(samples.sdk.uv_from_hsv(&hsv))
}

pub(super) fn wide_painter(window: &Window) -> Result<Option<WidePainter>> {
    (window.color_status().effective() == WindowColorMode::WideGamutSdr)
        .then(WidePainter::new)
        .transpose()
}

pub(super) fn fill(
    painter: Option<&WidePainter>,
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    color: LinearRgb,
    alpha: f32,
) -> Result<()> {
    if let Some(painter) = painter {
        let [r, g, b] = color.components().map(|v| v.clamp(0., 1.) as f32);
        painter.paint_color(window, bounds, radius, &WideColor::linear_p3([r, g, b, alpha])?)
    } else {
        let [r, g, b] = color.map_gamut(RgbSpace::Srgb, GamutMapping::Clip)?.encode()?.components().map(|v| v as f32);
        window.paint_quad(gpui::fill(bounds, gpui::Rgba { r, g, b, a: alpha }).corner_radii(radius));
        Ok(())
    }
}

pub(super) fn thumb(model: Model) -> ColorFieldBackgroundPainter {
    Arc::new(move |bounds, hsv, window, _| {
        let radius = bounds.size.width.min(bounds.size.height) * 0.5;
        fill(wide_painter(window)?.as_ref(), window, bounds, radius, selection(model, hsv)?, 1.)
    })
}

/// Sample bounded vector cells like the SDK wheel path. Snap shared edges to
/// device pixels so adjacent antialiased wide fills cannot leave hairline gaps.
pub(super) fn vector(model: Model, samples_per_axis: usize) -> ColorFieldBackgroundPainter {
    Arc::new(move |bounds, hsv, window, _| {
        let painter = wide_painter(window)?;
        let samples = Samples::new(model, hsv);
        let domain = model.domain();
        let width = bounds.size.width.as_f32();
        let height = bounds.size.height.as_f32();
        let factor = (samples_per_axis as f32 / width.max(height).max(1.)).min(1.);
        let cols = (width * factor).round().max(1.) as u32;
        let rows = (height * factor).round().max(1.) as u32;
        let scale = window.scale_factor();
        let snap = |p: Pixels| px((p.as_f32() * scale).round() / scale);
        let x = |i: u32| snap(bounds.left() + px(width * i as f32 / cols as f32));
        let y = |i: u32| snap(bounds.top() + px(height * i as f32 / rows as f32));
        for row in 0..rows {
            let top = y(row);
            let bottom = y(row + 1);
            for col in 0..cols {
                let uv = ((col as f32 + 0.5) / cols as f32, (row as f32 + 0.5) / rows as f32);
                if !domain.contains_uv(uv) {
                    continue;
                }
                let left = x(col);
                let cell = Bounds::new(point(left, top), size(x(col + 1) - left, bottom - top));
                fill(painter.as_ref(), window, cell, px(0.), samples.background(uv, width)?, 1.)?;
            }
        }
        Ok(())
    })
}
