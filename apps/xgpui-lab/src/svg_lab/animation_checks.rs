//! A retained SVG moves under a blur without rebuilding its view.
use anyhow::{Result, ensure};
use gpui::{
    AppContext, BackdropCacheKey, BackdropCacheStats, Context, Corners, DevicePixels, HeadlessAppContext,
    NoopTextSystem, PlatformAtlas, PlatformHeadlessRenderer, Scene, Size, TimedTransformation, Transformation, Window,
    black, canvas, div, point, prelude::*, px, size, svg, white,
};
use image::RgbaImage;
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};
use xgpui_shader::BackdropBlur;

struct AnimatedSvg {
    blur: BackdropBlur,
    renders: usize,
}

impl Render for AnimatedSvg {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let blur = self.blur.clone();
        div()
            .size_full()
            .bg(black())
            .child(
                svg()
                    .absolute()
                    .left(px(8.))
                    .top(px(16.))
                    .size(px(16.))
                    .text_color(white())
                    .data(br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16"/></svg>"#)
                    .with_timed_transformation(
                        TimedTransformation::new(Duration::from_secs(1))
                            .to(Transformation::translate(point(px(80.), px(0.)))),
                    ),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| blur.paint(window, bounds, Corners::all(px(0.)), 1.),
                )
                .size_full(),
            )
    }
}

struct Sample {
    key: BackdropCacheKey,
    before: BackdropCacheStats,
    after: BackdropCacheStats,
}

struct Readback<R> {
    renderer: R,
    stats: fn(&R) -> BackdropCacheStats,
    sample: Rc<Cell<Option<Sample>>>,
}

impl<R: PlatformHeadlessRenderer> PlatformHeadlessRenderer for Readback<R> {
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.renderer.sprite_atlas()
    }

    fn render_scene(&mut self, scene: &Scene, extent: Size<DevicePixels>) -> Result<()> {
        self.renderer.render_scene(scene, extent)
    }

    fn render_scene_to_image(&mut self, scene: &Scene, extent: Size<DevicePixels>) -> Result<RgbaImage> {
        let mut keys = scene.backdrop_cache_keys(extent)?;
        ensure!(keys.len() == 1 && keys[0].reusable, "expected one reusable backdrop");
        let before = (self.stats)(&self.renderer);
        let image = self.renderer.render_scene_to_image(scene, extent)?;
        // Account for the actual screenshot separately from the extra replay draw.
        let after = (self.stats)(&self.renderer);

        let mut replay = Scene::default();
        replay.replay(0..scene.len(), scene);
        replay.finish();
        ensure!(keys == replay.backdrop_cache_keys(extent)?, "replay changed the backdrop key");
        ensure!(image == self.renderer.render_scene_to_image(&replay, extent)?, "replay changed the image");
        self.sample.set(Some(Sample { key: keys.remove(0), before, after }));
        Ok(image)
    }
}

fn verify<R: PlatformHeadlessRenderer + 'static>(
    create: fn() -> Result<R>,
    stats: fn(&R) -> BackdropCacheStats,
) -> Result<()> {
    let sample = Rc::new(Cell::new(None));
    let mut cx = HeadlessAppContext::with_platform(Arc::new(NoopTextSystem::new()), Arc::new(()), {
        let sample = Rc::clone(&sample);
        move || Ok(Some(Box::new(Readback { renderer: create()?, stats, sample: Rc::clone(&sample) })))
    });
    let blur = BackdropBlur::new(px(2.))?;
    let window = cx.open_window(size(px(96.), px(48.)), |_, cx| cx.new(|_| AnimatedSvg { blur, renders: 0 }))?;
    cx.simulate_window_scale_factor_change(window.into(), 1.);
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))?;
    let renders = window.read_with(&cx, |view, _| view.renders)?;

    // The square's center travels from x=16 to x=56 in the first half second.
    let first = cx.capture_screenshot(window.into())?;
    let initial = sample.take().expect("initial readback");
    assert!(first.get_pixel(16, 24)[0] > 180 && first.get_pixel(56, 24)[0] < 30);

    cx.advance_clock(Duration::from_millis(500));
    let second = cx.capture_screenshot(window.into())?;
    let moved = sample.take().expect("animated readback");
    assert_ne!(moved.key, initial.key, "changed SVG pose must invalidate the backdrop");
    assert_eq!(moved.after.captures, moved.before.captures + 1);
    assert_eq!(moved.after.hits, moved.before.hits);
    assert!(second.get_pixel(16, 24)[0] < 30 && second.get_pixel(56, 24)[0] > 180);

    ensure!(cx.capture_screenshot(window.into())? == second, "same pose changed pixels");
    let repeated = sample.take().expect("repeated readback");
    assert_eq!(repeated.key, moved.key);
    assert_eq!(repeated.after.captures, repeated.before.captures);
    assert_eq!(repeated.after.hits, repeated.before.hits + 1);
    assert_eq!(window.read_with(&cx, |view, _| view.renders)?, renders, "animation rebuilt the view");
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn metal_svg_animation_invalidates_backdrop() -> Result<()> {
    use gpui_apple::metal_renderer::MetalHeadlessRenderer as Renderer;
    verify(Renderer::new, Renderer::backdrop_cache_stats)
}

#[cfg(target_os = "windows")]
#[test]
fn dx11_svg_animation_invalidates_backdrop() -> Result<()> {
    use gpui_windows::Dx11HeadlessRenderer as Renderer;
    verify(Renderer::new, Renderer::backdrop_cache_stats)
}

#[cfg(any(target_os = "linux", feature = "grid-wgpu", feature = "waves-wgpu"))]
#[test]
fn wgpu_svg_animation_invalidates_backdrop() -> Result<()> {
    use gpui_wgpu::WgpuHeadlessRenderer as Renderer;
    verify(Renderer::new, Renderer::backdrop_cache_stats)
}
