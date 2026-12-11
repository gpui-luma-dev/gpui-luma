//! The image viewport: loads a DNG, renders it through the engine and handles pan and zoom.
//!
//! The camera is plain data in physical pixels. Rendering happens in event handlers and when the
//! viewport's size changes, never in paint; paint only composites the latest surface.
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{
    Bounds, Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render,
    ScrollEvent, SharedString, Task, Window, canvas, div, point, prelude::*, px,
};
use xgpui_gpu_interop::EngineSurface;
use xgpui_luma_look_radix::Look;

use crate::engine::{
    adjust::{Adjustments, WhiteBalance},
    decode::{self, RawFrame},
    gpu::{DemosaicMethod, Develop, View},
    histogram::Histogram,
    present::Presenter,
};
use crate::theme::PhotolabLookExt;

const MAX_ZOOM: f32 = 16.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum State {
    Empty,
    Loading(SharedString),
    Ready { label: SharedString, size: [u32; 2] },
    Failed(SharedString),
}

/// A window onto the image: where it is centered (image pixels) and how large it is drawn
/// (physical pixels per image pixel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Camera {
    pub center: [f32; 2],
    pub zoom: f32,
}

impl Camera {
    /// The whole image, centered, as large as fits.
    pub fn fit(extent: [u32; 2], image: [u32; 2]) -> Self {
        let zoom = (extent[0] as f32 / image[0] as f32).min(extent[1] as f32 / image[1] as f32);
        Self { center: [image[0] as f32 / 2.0, image[1] as f32 / 2.0], zoom: zoom.max(f32::MIN_POSITIVE) }
    }

    /// Pan by a screen delta in physical pixels.
    pub fn pan(&mut self, delta: [f32; 2]) {
        self.center = [self.center[0] - delta[0] / self.zoom, self.center[1] - delta[1] / self.zoom];
    }

    /// Zoom by `factor`, keeping the image point under `offset` (physical pixels from the viewport
    /// center) fixed.
    pub fn zoom_at(&mut self, offset: [f32; 2], factor: f32, min_zoom: f32) {
        let zoom = (self.zoom * factor).clamp(min_zoom, MAX_ZOOM.max(min_zoom));
        let under = [self.center[0] + offset[0] / self.zoom, self.center[1] + offset[1] / self.zoom];
        self.center = [under[0] - offset[0] / zoom, under[1] - offset[1] / zoom];
        self.zoom = zoom;
    }
}

pub(crate) struct Viewport {
    look: Arc<Look>,
    develop: Option<Develop>,
    presenter: Presenter,
    surface: Arc<Mutex<Option<EngineSurface>>>,
    /// Set when every slot was in flight, so paint asks for another frame.
    retry: Arc<AtomicBool>,
    state: State,
    camera: Camera,
    /// Whether the camera still shows the whole image, so a resize refits it.
    fitted: bool,
    image: Option<[u32; 2]>,
    adjust: Adjustments,
    /// Show the file as it opened instead of with the current adjustments, for comparison.
    show_original: bool,
    as_shot: Option<WhiteBalance>,
    histogram: Option<Arc<Histogram>>,
    histogram_task: Option<Task<()>>,
    /// The adjustments changed while a histogram was in flight, so another is due.
    histogram_stale: bool,
    /// The viewport in physical pixels.
    extent: [u32; 2],
    bounds: Bounds<Pixels>,
    scale: f32,
    drag: Option<Point<Pixels>>,
    task: Option<Task<()>>,
}

impl Viewport {
    pub fn new(look: Arc<Look>) -> Self {
        Self {
            look,
            develop: None,
            presenter: Presenter::default(),
            surface: Arc::default(),
            retry: Arc::default(),
            state: State::Empty,
            camera: Camera { center: [0.0; 2], zoom: 1.0 },
            fitted: true,
            image: None,
            adjust: Adjustments::default(),
            show_original: false,
            as_shot: None,
            histogram: None,
            histogram_task: None,
            histogram_stale: false,
            extent: [0, 0],
            bounds: Bounds::default(),
            scale: 1.0,
            drag: None,
            task: None,
        }
    }

    pub fn has_image(&self) -> bool {
        self.image.is_some()
    }

    /// Whether the open file carries a lens correction the pipeline can apply.
    pub fn has_lens_correction(&self) -> bool {
        self.develop.as_ref().is_some_and(Develop::has_lens_correction)
    }

    pub fn adjustments(&self) -> Adjustments {
        self.adjust
    }

    /// The file's own white balance, when it can be expressed as a temperature and tint.
    pub fn as_shot_white(&self) -> Option<WhiteBalance> {
        self.as_shot
    }

    pub fn set_adjustments(&mut self, adjust: Adjustments, cx: &mut Context<Self>) {
        if adjust == self.adjust {
            return;
        }
        self.adjust = adjust;
        // An edit is judged on the edited image.
        self.show_original = false;
        self.apply_denoise();
        self.render_frame(cx);
        self.request_histogram(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub fn showing_original(&self) -> bool {
        self.show_original
    }

    /// Switch between the current adjustments and the file as it opened. The adjustments are kept.
    pub fn toggle_original(&mut self, cx: &mut Context<Self>) {
        if self.image.is_none() {
            return;
        }
        self.show_original = !self.show_original;
        self.apply_denoise();
        self.render_frame(cx);
        self.request_histogram(cx);
        cx.notify();
    }

    /// What the image is drawn with.
    fn shown_adjustments(&self) -> Adjustments {
        if !self.show_original {
            return self.adjust;
        }
        // Lens correction moves pixels, so it stays as set to keep the two images aligned.
        Adjustments { lens_correction: self.adjust.lens_correction, ..Adjustments::as_shot(self.as_shot) }
    }

    /// The histogram of the image as displayed, once one has been counted.
    pub fn histogram(&self) -> Option<&Arc<Histogram>> {
        self.histogram.as_ref()
    }

    /// Count the histogram for the current adjustments. Requests made while one is in flight
    /// coalesce into a single follow-up, so dragging a slider never queues a backlog.
    fn request_histogram(&mut self, cx: &mut Context<Self>) {
        if self.histogram_task.is_some() {
            self.histogram_stale = true;
            return;
        }
        let Some(develop) = &self.develop else { return };
        let job = match develop.start_histogram(self.shown_adjustments()) {
            Ok(job) => job,
            Err(error) => {
                log::warn!("histogram unavailable: {error:#}");
                return;
            }
        };
        self.histogram_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { job.wait() }).await;
            let _ = this.update(cx, |this, cx| {
                this.histogram_task = None;
                match result {
                    Ok(histogram) => this.histogram = Some(Arc::new(histogram)),
                    Err(error) => log::warn!("histogram readback failed: {error:#}"),
                }
                cx.notify();
                if std::mem::take(&mut this.histogram_stale) {
                    this.request_histogram(cx);
                }
            });
        }));
    }

    /// Back to the file as shot: as-shot white balance, no exposure or contrast.
    pub fn reset_adjustments(&mut self, cx: &mut Context<Self>) {
        self.set_adjustments(Adjustments::as_shot(self.as_shot), cx);
    }

    #[cfg(test)]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Decode on the background executor, then upload and demosaic on this thread.
    pub fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let name: SharedString = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()).into();
        self.state = State::Loading(name);
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { decode::decode(&path) }).await;
            let _ = this.update(cx, |this, cx| {
                this.task = None;
                match result.and_then(|frame| this.install(frame)) {
                    Ok(()) => {
                        this.render_frame(cx);
                        this.request_histogram(cx);
                    }
                    Err(error) => this.state = State::Failed(format!("{error:#}").into()),
                }
                cx.notify();
            });
        }));
    }

    fn install(&mut self, frame: RawFrame) -> anyhow::Result<()> {
        if self.develop.is_none() {
            self.develop = Some(Develop::new()?);
        }
        let develop = self.develop.as_mut().expect("created above");
        develop.load(&frame)?;
        // A comparison aid: `PHOTOLAB_DEMOSAIC=bilinear photolab file.dng` shows the simpler method.
        if std::env::var("PHOTOLAB_DEMOSAIC").is_ok_and(|method| method.eq_ignore_ascii_case("bilinear")) {
            develop.set_demosaic(DemosaicMethod::Bilinear)?;
        }
        let size = develop.image_size().expect("loaded above");
        self.image = Some(size);
        self.fitted = true;
        self.camera = Camera::fit(self.extent, size);
        self.as_shot = develop.as_shot_white();
        self.adjust = Adjustments::as_shot(self.as_shot);
        self.show_original = false;
        self.apply_denoise();
        self.state = State::Ready { label: frame.label.clone().into(), size };
        Ok(())
    }

    /// Noise reduction works on the sensor data, so a change develops the file again.
    fn apply_denoise(&mut self) {
        let strength = self.shown_adjustments().noise_reduction();
        let Some(develop) = &mut self.develop else { return };
        if let Err(error) = develop.set_denoise(strength) {
            log::warn!("noise reduction unavailable: {error:#}");
        }
    }

    fn min_zoom(&self) -> f32 {
        self.image.map_or(0.01, |image| Camera::fit(self.extent, image).zoom * 0.5)
    }

    fn render_frame(&mut self, _cx: &mut Context<Self>) {
        let adjust = self.shown_adjustments();
        let (Some(develop), true) = (&self.develop, self.image.is_some() && !self.extent.contains(&0)) else {
            return;
        };
        let view = View { viewport: self.extent, center: self.camera.center, zoom: self.camera.zoom, adjust };
        match self.presenter.render(develop, &view) {
            Ok(Some(surface)) => {
                *self.surface.lock().unwrap_or_else(|error| error.into_inner()) = Some(surface);
                self.retry.store(false, Ordering::Release);
            }
            Ok(None) => self.retry.store(true, Ordering::Release),
            Err(error) => self.state = State::Failed(format!("{error:#}").into()),
        }
    }

    /// Called from prepaint with the viewport's logical bounds.
    fn set_bounds(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        let extent = [
            (bounds.size.width.as_f32() * scale).round().max(0.0) as u32,
            (bounds.size.height.as_f32() * scale).round().max(0.0) as u32,
        ];
        self.bounds = bounds;
        self.scale = scale;
        let retry = self.retry.load(Ordering::Acquire);
        if extent == self.extent && !retry {
            return;
        }
        self.extent = extent;
        if self.fitted
            && let Some(image) = self.image
            && !extent.contains(&0)
        {
            self.camera = Camera::fit(extent, image);
        }
        self.render_frame(cx);
        cx.notify();
    }

    fn physical(&self, position: Point<Pixels>) -> [f32; 2] {
        let center = self.bounds.center();
        [(position.x - center.x).as_f32() * self.scale, (position.y - center.y).as_f32() * self.scale]
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(16.0));
        if self.image.is_none() {
            return;
        }
        let factor = (delta.y.as_f32() * 0.004).exp();
        let min = self.min_zoom();
        self.camera.zoom_at(self.physical(event.position), factor, min);
        self.fitted = false;
        self.render_frame(cx);
        cx.notify();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count >= 2
            && let Some(image) = self.image
        {
            self.camera = Camera::fit(self.extent, image);
            self.fitted = true;
            self.render_frame(cx);
            cx.notify();
            return;
        }
        self.drag = Some(event.position);
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(last) = self.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let delta = point(event.position.x - last.x, event.position.y - last.y);
        self.drag = Some(event.position);
        self.camera.pan([delta.x.as_f32() * self.scale, delta.y.as_f32() * self.scale]);
        self.fitted = false;
        self.render_frame(cx);
        cx.notify();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent) {
        self.drag = None;
    }
}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (entity, surface, retry) = (cx.entity(), self.surface.clone(), self.retry.clone());
        let chrome = self.look.chrome();
        let display = crate::color_status::describe(window.color_status());
        let message: Option<SharedString> = match &self.state {
            State::Empty => Some("Open a DNG with ⌘O or the folder button".into()),
            State::Loading(name) => Some(format!("Decoding {name}…").into()),
            State::Failed(error) => Some(error.clone()),
            State::Ready { .. } => None,
        };
        div()
            .id("photolab-viewport")
            .size_full()
            .relative()
            .bg(chrome.content_background)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.scroll(event, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.mouse_down(event, cx)),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.mouse_move(event, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, _, _| this.mouse_up(event)))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let scale = window.scale_factor();
                        entity.update(cx, |viewport, cx| viewport.set_bounds(bounds, scale, cx));
                    },
                    move |bounds, _, window, cx| {
                        let current = surface.lock().unwrap_or_else(|error| error.into_inner()).clone();
                        if let Some(current) = current {
                            current.paint(window, cx, bounds, Default::default());
                            if current.stats().waiting > 0 {
                                window.request_animation_frame();
                            }
                        }
                        if retry.load(Ordering::Acquire) {
                            window.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .debug_selector(|| "photolab-color-status".into())
                    .absolute()
                    .left(px(10.0))
                    .bottom(px(8.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(chrome.panel_background)
                    .border_1()
                    .border_color(chrome.border)
                    .text_size(px(11.0))
                    .text_color(chrome.muted_text)
                    .child(display),
            )
            .children(self.show_original.then(|| {
                div()
                    .debug_selector(|| "photolab-original-badge".into())
                    .absolute()
                    .left(px(10.0))
                    .top(px(8.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(chrome.panel_background)
                    .border_1()
                    .border_color(chrome.border)
                    .text_size(px(12.0))
                    .text_color(chrome.body_text)
                    .child("Original")
            }))
            .children(message.map(|message| {
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(24.0))
                    .text_size(px(13.0))
                    .text_color(chrome.muted_text)
                    .child(message)
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    #[test]
    fn fit_centers_and_contains_the_whole_image() {
        let camera = Camera::fit([1400, 900], [9520, 6336]);
        close(camera.center[0], 4760.0);
        close(camera.center[1], 3168.0);
        // The height limits a wide window: 900 / 6336.
        close(camera.zoom, 900.0 / 6336.0);
        let camera = Camera::fit([900, 1400], [9520, 6336]);
        close(camera.zoom, 900.0 / 9520.0);
    }

    #[test]
    fn opening_a_missing_file_reports_the_failure_and_keeps_the_viewport_usable() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (viewport, cx) = app.add_window_view(|_, _| Viewport::new(crate::theme::default_look()));
        assert_eq!(cx.update(|_, cx| viewport.read(cx).state().clone()), State::Empty);
        viewport.update(cx, |viewport, cx| viewport.open_path("/nonexistent/photolab-test.dng".into(), cx));
        cx.run_until_parked();
        let state = cx.update(|_, cx| viewport.read(cx).state().clone());
        let State::Failed(message) = state else {
            panic!("expected a failure, found {state:?}")
        };
        assert!(message.contains("photolab-test.dng"), "{message}");
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_fixed() {
        let mut camera = Camera { center: [4760.0, 3168.0], zoom: 0.2 };
        let offset = [120.0, -80.0];
        let before = [camera.center[0] + offset[0] / camera.zoom, camera.center[1] + offset[1] / camera.zoom];
        camera.zoom_at(offset, 3.0, 0.05);
        close(camera.zoom, 0.6);
        let after = [camera.center[0] + offset[0] / camera.zoom, camera.center[1] + offset[1] / camera.zoom];
        close(before[0], after[0]);
        close(before[1], after[1]);
    }

    #[test]
    fn zoom_is_clamped_and_pan_moves_with_the_cursor() {
        let mut camera = Camera { center: [100.0, 100.0], zoom: 1.0 };
        camera.zoom_at([0.0; 2], 1e6, 0.05);
        close(camera.zoom, MAX_ZOOM);
        camera.zoom_at([0.0; 2], 1e-9, 0.05);
        close(camera.zoom, 0.05);
        let mut camera = Camera { center: [100.0, 100.0], zoom: 2.0 };
        camera.pan([20.0, -10.0]);
        // Dragging the image right and up moves the center left and down, in image pixels.
        close(camera.center[0], 90.0);
        close(camera.center[1], 105.0);
    }
}
