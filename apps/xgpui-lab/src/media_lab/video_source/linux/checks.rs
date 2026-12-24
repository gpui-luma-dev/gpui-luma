//! Pixel, reuse and retirement checks for the same source shown by Video Frames.
use super::{Source, Unavailable, WIDTH, HEIGHT, pattern::COLORS};
use anyhow::{Context as _, Result, ensure};
use gpui::*;
use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

pub(in crate::media_lab) fn capture(png: &Path, check_cancel: impl Fn() -> Result<()>) -> Result<()> {
    check_cancel()?;
    let mut renderer = gpui_wgpu::WgpuHeadlessRenderer::new().map_err(|error| {
        // xgpui-wgpu 8 reports adapter exhaustion as an untyped error. Keep
        // configuration and device errors distinct from this specific skip.
        if error.root_cause().to_string() == "No usable headless GPU adapter found" {
            anyhow::Error::new(Unavailable(error.to_string()))
        } else {
            error
        }
    })?;
    let source_factory = Source::new(Arc::new(Mutex::new(None)));
    let source = source_factory.snapshot(0);
    let video = source.video_frame(Duration::ZERO)?;
    let bounds = Bounds::new(point(ScaledPixels(4.), ScaledPixels(4.)), size(ScaledPixels(320.), ScaledPixels(180.)));
    let mut scene = Scene::default();
    scene.insert_primitive(CustomDraw {
        bounds,
        content_mask: ContentMask { bounds },
        corner_radii: Corners::all(ScaledPixels(12.)),
        content: video.content(),
        coverage: None,
        opacity: 1.,
        order: Default::default(),
    });
    scene.finish();
    let output_size = size(DevicePixels(328), DevicePixels(188));
    let mut render = |scene: &Scene| {
        check_cancel()?;
        renderer.render_scene_to_image(scene, output_size)
    };
    let pixels = render(&scene)?;
    for (x, expected) in [24, 104, 184, 264].into_iter().zip(COLORS) {
        let pixel = pixels.get_pixel(x, 24).0;
        ensure!((0..3).all(|i| pixel[i].abs_diff(expected[i]) <= 3), "DMA-BUF BGRA color at {x}: {pixel:?}");
    }
    let translucent = pixels.get_pixel(264, 124).0;
    ensure!(
        (0..3).all(|i| translucent[i].abs_diff((u16::from(COLORS[3][i]) * 128 / 255) as u8) <= 3),
        "DMA-BUF straight alpha: {translucent:?}"
    );
    ensure!(pixels.get_pixel(4, 4).0[..3] == [0, 0, 0], "DMA-BUF rounded corners");
    let next = source_factory.snapshot(8);
    scene.custom_draws[0].content = next.video_frame(Duration::from_millis(264))?.content();
    let moving = render(&scene)?;
    let changed = pixels.pixels().zip(moving.pixels()).filter(|(a, b)| a != b).count();
    ensure!(
        changed > (WIDTH * HEIGHT / 4) as usize,
        "DMA-BUF playback must update the animated region: {changed} pixels changed"
    );
    drop(next);
    use xgpui_media::pipeline::{ColorMatrix, ImageAdjustments, ImagePrimaries};
    scene.custom_draws[0].content = video
        .adjusted(ImageAdjustments::new(ColorMatrix::identity(ImagePrimaries::Srgb).exposure(-1.)?, None)?)
        .content();
    let adjusted = render(&scene)?;
    ensure!(
        (150..=180).contains(&adjusted.get_pixel(24, 24).0[0]),
        "DMA-BUF linear exposure must affect the adjusted preview"
    );
    scene.custom_draws[0].content = video.content();
    scene.custom_draws[0].opacity = 0.5;
    let opacity = render(&scene)?;
    ensure!(opacity.get_pixel(24, 24).0[0].abs_diff(112) <= 3, "DMA-BUF inherited opacity");
    scene.custom_draws[0].content_mask.bounds.origin.x = ScaledPixels(20.);
    scene.custom_draws[0].content_mask.bounds.size.width = ScaledPixels(304.);
    let clipped = render(&scene)?;
    ensure!(clipped.get_pixel(10, 50).0[..3] == [0, 0, 0], "DMA-BUF content mask");
    let mut duplicate = scene.custom_draws[0].clone();
    duplicate.bounds.size = size(ScaledPixels(160.), ScaledPixels(90.));
    let mut placements = Scene::default();
    placements.insert_primitive(scene.custom_draws[0].clone());
    placements.insert_primitive(duplicate);
    placements.finish();
    scene = placements;
    render(&scene)?;
    ensure!(
        source.initializations.load(Ordering::Relaxed) == 1
            && source
                .imported
                .lock()
                .map_err(|_| anyhow::anyhow!("video import cache poisoned"))?
                .as_ref()
                .is_some_and(|entry| entry.frame.import_count() == 1),
        "both placements and resize must reuse one DMA-BUF texture"
    );

    // Dropping the producer/cache does not invalidate already prepared outputs.
    // Scene content retains this source until the last presentation drops it.
    let weak = Arc::downgrade(&source);
    drop(source);
    drop(video);
    render(&scene)?;
    ensure!(weak.upgrade().is_some(), "scene must retain its source after producer drop");
    scene.custom_draws.clear();
    drop(scene);
    drop(renderer);
    ensure!(weak.upgrade().is_none(), "source must retire after scene/renderer teardown");
    // Retire the raw exporter device with its debug messenger still attached.
    // The factory is the only owner after all synchronous exports completed.
    let producer = source_factory
        .producer
        .lock()
        .map_err(|_| anyhow::anyhow!("video producer cache poisoned"))?
        .take()
        .context("missing video producer after capture")?;
    producer.finish()?;
    check_cancel()?;
    pixels.save(png)?;
    Ok(())
}
