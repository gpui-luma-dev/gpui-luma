//! `photolab --render`: one frame through the engine, written as a PNG, with no window.
use std::time::Instant;

use anyhow::{Context as _, Result};

use crate::cli::{RenderOptions, Zoom};
use crate::engine::{
    adjust::Adjustments,
    capture, decode,
    geometry::{Rect, STRAIGHTEN_RANGE},
    gpu::{DemosaicMethod, Develop, View},
};
use crate::viewport::Camera;

pub fn run(options: &RenderOptions) -> Result<()> {
    let start = Instant::now();
    let frame = decode::decode(&options.file)?;
    eprintln!("decoded {} ({}x{}) in {:.2?}", frame.label, frame.width, frame.height, start.elapsed());

    let mut develop = Develop::new()?;
    develop.load(&frame)?;
    if options.bilinear {
        develop.set_demosaic(DemosaicMethod::Bilinear)?;
    }
    let source = develop.image_size().context("nothing loaded")?;

    let mut adjust = Adjustments::as_shot(develop.as_shot_white());
    adjust.lens_correction = options.lens_correction;
    let geometry = &mut adjust.geometry;
    geometry.orientation = develop.orientation();
    for _ in 0..options.rotate {
        geometry.rotate_right();
    }
    if options.flip_horizontal {
        geometry.flip_horizontal();
    }
    if options.flip_vertical {
        geometry.flip_vertical();
    }
    let (low, high) = STRAIGHTEN_RANGE;
    geometry.straighten = options.straighten.unwrap_or(0.0).clamp(low, high);
    if let Some([x, y, w, h]) = options.crop {
        geometry.crop = Rect { x, y, w, h };
    }
    let image = geometry.frame(source).size;
    adjust.profile = options.profile;
    adjust.exposure = options.exposure.unwrap_or(adjust.exposure);
    adjust.contrast = options.contrast.unwrap_or(adjust.contrast);
    adjust.saturation = options.saturation.unwrap_or(adjust.saturation);
    adjust.vibrance = options.vibrance.unwrap_or(adjust.vibrance);
    adjust.highlights = options.highlights.unwrap_or(adjust.highlights);
    adjust.shadows = options.shadows.unwrap_or(adjust.shadows);
    adjust.whites = options.whites.unwrap_or(adjust.whites);
    adjust.blacks = options.blacks.unwrap_or(adjust.blacks);
    adjust.texture = options.texture.unwrap_or(adjust.texture);
    adjust.clarity = options.clarity.unwrap_or(adjust.clarity);
    adjust.dehaze = options.dehaze.unwrap_or(adjust.dehaze);
    adjust.vignette = options.vignette.unwrap_or(adjust.vignette);
    adjust.temperature = options.temperature.unwrap_or(adjust.temperature);
    let grading = &mut adjust.grading;
    for (tint, given) in [
        (&mut grading.shadows, options.grade_shadows),
        (&mut grading.midtones, options.grade_midtones),
        (&mut grading.highlights, options.grade_highlights),
        (&mut grading.global, options.grade_global),
    ] {
        if let Some([hue, saturation, luminance]) = given {
            (tint.hue, tint.saturation, tint.luminance) = (hue, saturation, luminance);
        }
    }
    grading.blending = options.grade_blending.unwrap_or(grading.blending);
    grading.balance = options.grade_balance.unwrap_or(grading.balance);
    adjust.tint = options.tint.unwrap_or(adjust.tint);
    adjust.noise_luminance = options.noise_luminance.unwrap_or(adjust.noise_luminance);
    adjust.noise_color = options.noise_color.unwrap_or(adjust.noise_color);
    let started = Instant::now();
    develop.set_denoise(adjust.noise_reduction())?;
    develop.device().poll(xgpui_gpu_interop::wgpu::PollType::wait_indefinitely())?;
    eprintln!(
        "noise reduction {:?} (noise a {:.2e}, b {:.2e}) in {:.2?}",
        adjust.noise_reduction(),
        frame.noise.a,
        frame.noise.b,
        started.elapsed()
    );

    let zoom = match options.zoom {
        Zoom::Fit => Camera::fit(options.size, image).zoom,
        Zoom::Scale(scale) => scale,
    };
    let center = options.center.unwrap_or([image[0] as f32 / 2.0, image[1] as f32 / 2.0]);
    let view = View { viewport: options.size, center, zoom, adjust, overlay: None };
    let drawn = Instant::now();
    let capture = capture::render(&develop, &view)?;
    image::save_buffer(&options.output, &capture.rgba, capture.width, capture.height, image::ColorType::Rgba8)
        .with_context(|| format!("write {}", options.output.display()))?;
    eprintln!(
        "wrote {} ({}x{}, zoom {zoom:.4}, lens {}, white {:.0} K / tint {:+.0}) in {:.2?}",
        options.output.display(),
        capture.width,
        capture.height,
        if adjust.lens_correction && develop.has_lens_correction() {
            "on"
        } else {
            "off"
        },
        adjust.temperature,
        adjust.tint,
        drawn.elapsed()
    );
    Ok(())
}
