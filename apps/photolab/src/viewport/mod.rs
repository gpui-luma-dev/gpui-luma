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
    Bounds, Context, CursorStyle, EventEmitter, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Render, ScrollEvent, SharedString, Task, Window, canvas, div, point, prelude::*, px,
};
use xgpui_gpu_interop::EngineSurface;
use xgpui_luma_look_radix::Look;

use crate::engine::{
    adjust::{Adjustments, WhiteBalance},
    decode::{self, RawFrame},
    geometry::{Geometry, Handle, Orientation, Rect},
    gpu::{DemosaicMethod, Develop, Overlay, Probe, View},
    histogram::Histogram,
    present::Presenter,
};
use crate::theme::PhotolabLookExt;

mod camera;
mod crop;

pub(crate) use camera::Camera;
use crop::{CROP_FIT, CropDrag, paint_crop};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum State {
    Empty,
    Loading(SharedString),
    Ready { label: SharedString, size: [u32; 2] },
    Failed(SharedString),
}

/// The image pixels a pick samples at least, so one noisy pixel doesn't set a target's hue.
const PICK_FOOTPRINT: f32 = 3.0;

pub(crate) enum ViewportEvent {
    /// A pick landed on the image: the color there, as a color target measures it.
    Picked(Probe),
}

pub(crate) struct Viewport {
    look: Arc<Look>,
    develop: Option<Develop>,
    presenter: Presenter,
    surface: Arc<Mutex<Option<EngineSurface>>>,
    /// Set when every slot was in flight, so paint asks for another frame.
    retry: Arc<AtomicBool>,
    state: State,
    /// The last frame failed to render: shown over the image until a frame renders again.
    render_error: Option<SharedString>,
    /// The name of the file last opened, kept once it has loaded.
    file_name: Option<SharedString>,
    /// Draw the display's color status in the corner. A layout that puts its own readouts there hides it.
    show_status: bool,
    camera: Camera,
    /// Whether the camera still shows the whole image, so a resize refits it.
    fitted: bool,
    /// The size of what is shown: the cropped, turned image, or the whole frame while cropping.
    image: Option<[u32; 2]>,
    /// The demosaiced image's size, and which way up its file says it is.
    source: [u32; 2],
    file_orientation: Orientation,
    /// Set while the crop editor is open: the geometry to go back to on cancel.
    cropping: Option<Geometry>,
    /// The locked crop ratio, as long side over short side; free when unset.
    crop_ratio: Option<f32>,
    crop_drag: Option<CropDrag>,
    /// A drop-down of the sidebar is open, so the keyboard belongs to it.
    menu_open: bool,
    adjust: Adjustments,
    /// Adjustments drawn in place of `adjust` without taking them: a look under the pointer.
    preview: Option<Adjustments>,
    /// Show the file as it opened instead of with the current adjustments, for comparison.
    show_original: bool,
    /// Show a color target's mask on the photo.
    overlay: Option<Overlay>,
    /// The next press on the image picks its color instead of panning.
    picking: bool,
    pick_task: Option<Task<()>>,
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
            render_error: None,
            file_name: None,
            show_status: true,
            camera: Camera { center: [0.0; 2], zoom: 1.0 },
            fitted: true,
            image: None,
            source: [1, 1],
            file_orientation: Orientation::default(),
            cropping: None,
            crop_ratio: None,
            crop_drag: None,
            menu_open: false,
            adjust: Adjustments::default(),
            preview: None,
            show_original: false,
            overlay: None,
            picking: false,
            pick_task: None,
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

    /// Take new adjustments. A white balance no light has is pulled to the nearest real one, so every
    /// editor (Develop's sliders, the Darkroom's field) snaps back instead of failing the frame.
    /// Any preview ends: what is taken is what is drawn.
    pub fn set_adjustments(&mut self, adjust: Adjustments, cx: &mut Context<Self>) {
        let asked = adjust;
        let adjust = asked.with_real_white();
        let previewed = self.preview.take().is_some();
        if adjust == self.adjust && !previewed {
            // The editor still shows the white it asked for: have it follow the viewport back.
            if adjust != asked {
                cx.notify();
            }
            return;
        }
        let orientation = self.adjust.geometry.orientation;
        self.adjust = adjust;
        // An edit is judged on the edited image.
        self.show_original = false;
        self.layout(orientation != adjust.geometry.orientation);
        self.apply_denoise();
        self.render_frame(cx);
        self.request_histogram(cx);
        cx.notify();
    }

    /// Draw `preview` in place of the adjustments without taking them, or stop with `None`: a look
    /// under the pointer. The adjustments, and every editor that shows them, stay as they are.
    pub fn set_preview(&mut self, preview: Option<Adjustments>, cx: &mut Context<Self>) {
        let preview = preview.map(Adjustments::with_real_white);
        if self.image.is_none() || preview == self.preview {
            return;
        }
        self.preview = preview;
        self.apply_denoise();
        self.render_frame(cx);
        self.request_histogram(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub fn preview(&self) -> Option<Adjustments> {
        self.preview
    }

    /// Stand in for an opened file in tests that have no GPU: nothing is drawn.
    #[cfg(test)]
    pub fn pretend_image(&mut self, size: [u32; 2]) {
        self.source = size;
        self.image = Some(size);
    }

    /// The shown photo's size, after the crop and turns.
    pub fn shown_size(&self) -> Option<[u32; 2]> {
        self.image
    }

    /// The point of the shown photo under window `position`, as fractions of its width and height
    /// (outside 0..1 off the photo); `None` with no photo.
    pub fn photo_point(&self, position: Point<Pixels>) -> Option<[f32; 2]> {
        let image = self.image?;
        let [x, y] = self.physical(position);
        let Camera { center, zoom } = self.camera;
        Some([(center[0] + x / zoom) / image[0] as f32, (center[1] + y / zoom) / image[1] as f32])
    }

    /// Where the point at these fractions of the shown photo's width and height is in the window;
    /// `None` with no photo.
    pub fn window_point(&self, photo: [f32; 2]) -> Option<Point<Pixels>> {
        let image = self.image?;
        let Camera { center, zoom } = self.camera;
        let physical =
            [(photo[0] * image[0] as f32 - center[0]) * zoom, (photo[1] * image[1] as f32 - center[1]) * zoom];
        let middle = self.bounds.center();
        Some(point(middle.x + px(physical[0] / self.scale), middle.y + px(physical[1] / self.scale)))
    }

    /// How long this many pixels of the shown photo are in the window.
    pub fn window_length(&self, photo: f32) -> Pixels {
        px(photo * self.camera.zoom / self.scale)
    }

    pub fn file_name(&self) -> Option<&SharedString> {
        self.file_name.as_ref()
    }

    pub fn set_show_status(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.show_status != show {
            self.show_status = show;
            cx.notify();
        }
    }

    pub fn showing_original(&self) -> bool {
        self.show_original
    }

    /// Switch between the current adjustments and the file as it opened. The adjustments are kept.
    pub fn toggle_original(&mut self, cx: &mut Context<Self>) {
        if self.image.is_none() {
            return;
        }
        // The comparison is of pictures, not of crop editors.
        self.finish_crop(cx);
        self.show_original = !self.show_original;
        self.apply_denoise();
        self.render_frame(cx);
        self.request_histogram(cx);
        cx.notify();
    }

    /// Show a color target's mask on the photo, or stop with `None`.
    pub fn set_overlay(&mut self, overlay: Option<Overlay>, cx: &mut Context<Self>) {
        if self.overlay != overlay {
            self.overlay = overlay;
            self.render_frame(cx);
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn overlay(&self) -> Option<Overlay> {
        self.overlay
    }

    /// Have the next press on the image pick its color, or stop waiting for one.
    pub fn set_picking(&mut self, picking: bool, cx: &mut Context<Self>) {
        let picking = picking && self.image.is_some();
        if self.picking != picking {
            self.picking = picking;
            cx.notify();
        }
    }

    pub fn picking(&self) -> bool {
        self.picking
    }

    /// Measure the color under `position` on the GPU and report it as [`ViewportEvent::Picked`].
    /// A press off the image keeps waiting for a pick.
    fn pick(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(image) = self.image else { return };
        let [x, y] = self.physical(position);
        let at = [self.camera.center[0] + x / self.camera.zoom, self.camera.center[1] + y / self.camera.zoom];
        if at[0] < 0.0 || at[1] < 0.0 || at[0] >= image[0] as f32 || at[1] >= image[1] as f32 {
            return;
        }
        let Some(develop) = &self.develop else { return };
        let footprint = (1.0 / self.camera.zoom).max(PICK_FOOTPRINT);
        let job = match develop.start_probe(self.drawn_adjustments(), at, footprint) {
            Ok(job) => job,
            Err(error) => {
                log::warn!("could not pick a color: {error:#}");
                return;
            }
        };
        self.set_picking(false, cx);
        self.pick_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { job.wait() }).await;
            let _ = this.update(cx, |this, cx| {
                this.pick_task = None;
                match result {
                    Ok(probe) => cx.emit(ViewportEvent::Picked(probe)),
                    Err(error) => log::warn!("the picked color did not come back: {error:#}"),
                }
            });
        }));
    }

    /// What the image is drawn with.
    fn shown_adjustments(&self) -> Adjustments {
        if !self.show_original {
            return self.preview.unwrap_or(self.adjust);
        }
        // Lens correction and the geometry move pixels, so they stay as set to keep the two images
        // aligned.
        Adjustments {
            lens_correction: self.adjust.lens_correction,
            geometry: self.adjust.geometry,
            ..Adjustments::as_shot(self.as_shot)
        }
    }

    /// What the viewport draws: the shown adjustments, with the whole frame while cropping.
    fn drawn_adjustments(&self) -> Adjustments {
        let mut adjust = self.shown_adjustments();
        adjust.geometry.whole_frame = self.cropping.is_some();
        adjust
    }

    /// The camera that shows all of `image`.
    fn fit(&self, image: [u32; 2]) -> Camera {
        let mut camera = Camera::fit(self.extent, image);
        if self.cropping.is_some() {
            camera.zoom *= CROP_FIT;
        }
        camera
    }

    /// Follow a change of the shown image's size. A fitted view stays fitted; `refit` fits any view,
    /// for changes after which its center means nothing.
    fn layout(&mut self, refit: bool) {
        if self.image.is_none() {
            return;
        }
        let size = self.drawn_adjustments().geometry.frame(self.source).size;
        let changed = self.image != Some(size);
        self.image = Some(size);
        if refit || (self.fitted && changed) {
            self.fitted = true;
            self.camera = self.fit(size);
        }
    }

    fn file_adjustments(&self) -> Adjustments {
        let mut adjust = Adjustments::as_shot(self.as_shot);
        adjust.geometry.orientation = self.file_orientation;
        adjust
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
        self.crop_ratio = None;
        self.set_adjustments(self.file_adjustments(), cx);
        cx.notify();
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Decode on the background executor, then upload and demosaic on this thread.
    pub fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let name: SharedString = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()).into();
        self.state = State::Loading(name.clone());
        self.render_error = None;
        self.file_name = Some(name.clone());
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
                    Err(error) => {
                        log::error!("opening {name}: {error:#}");
                        this.state = State::Failed(format!("{error:#}").into());
                    }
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
        self.source = size;
        self.file_orientation = develop.orientation();
        self.as_shot = develop.as_shot_white();
        self.adjust = self.file_adjustments();
        self.preview = None;
        self.show_original = false;
        self.cropping = None;
        self.crop_drag = None;
        self.crop_ratio = None;
        self.fitted = true;
        let shown = self.adjust.geometry.frame(size).size;
        self.image = Some(shown);
        self.camera = self.fit(shown);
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
        self.image.map_or(0.01, |image| self.fit(image).zoom * 0.5)
    }

    /// The current frame's render error, if it failed, for the overlay.
    #[cfg(test)]
    pub(crate) fn render_error(&self) -> Option<&SharedString> {
        self.render_error.as_ref()
    }

    /// Note how the last render went: log a new failure once, and clear the overlay once a frame renders.
    fn set_render_error(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        if self.render_error == error {
            return;
        }
        match (&self.render_error, &error) {
            (_, Some(error)) => log::error!("rendering the frame: {error}"),
            (Some(_), None) => log::info!("rendering recovered"),
            (None, None) => {}
        }
        self.render_error = error;
        cx.notify();
    }

    fn render_frame(&mut self, cx: &mut Context<Self>) {
        let adjust = self.drawn_adjustments();
        let (Some(develop), true) = (&self.develop, self.image.is_some() && !self.extent.contains(&0)) else {
            return;
        };
        // The comparison shows the file as it opened, with no mask over it.
        let overlay = self.overlay.filter(|_| !self.show_original);
        let view = View { viewport: self.extent, center: self.camera.center, zoom: self.camera.zoom, adjust, overlay };
        match self.presenter.render(develop, &view) {
            Ok(Some(surface)) => {
                *self.surface.lock().unwrap_or_else(|error| error.into_inner()) = Some(surface);
                self.retry.store(false, Ordering::Release);
                self.set_render_error(None, cx);
            }
            Ok(None) => self.retry.store(true, Ordering::Release),
            Err(error) => self.set_render_error(Some(format!("{error:#}").into()), cx),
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
            self.camera = self.fit(image);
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
        // The crop editor keeps the whole frame in view.
        if self.image.is_none() || self.cropping.is_some() {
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
        if self.picking {
            self.pick(event.position, cx);
            return;
        }
        if self.cropping.is_some() {
            self.press_crop(event.position);
            return;
        }
        if event.click_count >= 2
            && let Some(image) = self.image
        {
            self.camera = self.fit(image);
            self.fitted = true;
            self.render_frame(cx);
            cx.notify();
            return;
        }
        self.drag = Some(event.position);
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.crop_drag.is_some() {
            self.move_crop(event, cx);
            return;
        }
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
        self.crop_drag = None;
    }
}

impl EventEmitter<ViewportEvent> for Viewport {}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (entity, surface, retry) = (cx.entity(), self.surface.clone(), self.retry.clone());
        let chrome = self.look.chrome();
        let crop = self.crop_bounds();
        let display = crate::color_status::describe(window.color_status());
        let message: Option<SharedString> = match &self.state {
            State::Empty => Some("Open a DNG with ⌘O or the folder button".into()),
            State::Loading(name) => Some(format!("Decoding {name}…").into()),
            State::Failed(error) => Some(error.clone()),
            State::Ready { .. } => self.render_error.clone(),
        };
        div()
            .id("photolab-viewport")
            .size_full()
            .relative()
            .bg(chrome.content_background)
            .when(self.picking, |viewport| viewport.cursor(CursorStyle::Crosshair))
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
                            if let Some(crop) = crop {
                                paint_crop(crop, bounds, window);
                            }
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
            .children(self.show_status.then(|| {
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
                    .child(display)
            }))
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
                    .debug_selector(|| "photolab-viewport-message".into())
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
    fn a_failed_frame_shows_over_the_image_until_a_frame_renders_again() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (viewport, cx) = app.add_window_view(|_, _| Viewport::new(crate::theme::default_look()));
        let ready = State::Ready { label: "test".into(), size: [8, 8] };
        viewport.update(cx, |viewport, cx| {
            viewport.state = ready.clone();
            cx.notify();
        });
        let message_shown = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.debug_bounds("photolab-viewport-message").is_some()
        };
        assert!(!message_shown(cx), "a ready image has no message");

        viewport.update(cx, |viewport, cx| viewport.set_render_error(Some("the surface was invalidated".into()), cx));
        assert!(message_shown(cx), "a failed frame shows its error over the image");
        assert_eq!(cx.update(|_, cx| viewport.read(cx).state().clone()), ready, "the image stays loaded");
        assert_eq!(
            cx.update(|_, cx| viewport.read(cx).render_error().cloned()),
            Some("the surface was invalidated".into())
        );

        viewport.update(cx, |viewport, cx| viewport.set_render_error(None, cx));
        assert!(!message_shown(cx), "the next good frame clears it");
    }
    #[test]
    fn a_white_no_light_has_is_pulled_to_the_nearest_real_one() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (viewport, cx) = app.add_window_view(|_, _| Viewport::new(crate::theme::default_look()));
        let asked = Adjustments { temperature: 2000.0, tint: 150.0, ..Default::default() };
        viewport.update(cx, |viewport, cx| viewport.set_adjustments(asked, cx));
        let kept = cx.update(|_, cx| viewport.read(cx).adjustments());
        assert_eq!(kept, asked.with_real_white());
        assert!(kept.tint < 50.0 && kept.white_balance().is_real(), "{kept:?}");

        // Asking again changes nothing, but the editor that asked is told, so it follows back.
        let notified = std::rc::Rc::new(std::cell::Cell::new(false));
        let _observe = cx.update(|_, cx| {
            let notified = notified.clone();
            cx.observe(&viewport, move |_, _| notified.set(true))
        });
        viewport.update(cx, |viewport, cx| viewport.set_adjustments(asked, cx));
        cx.run_until_parked();
        assert!(notified.get(), "the editor is told its white was limited");
    }

    #[test]
    fn a_preview_is_drawn_without_taking_it_and_an_edit_ends_it() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (viewport, cx) = app.add_window_view(|_, _| Viewport::new(crate::theme::default_look()));
        let mono = Adjustments { saturation: -1.0, ..Default::default() };
        // With no photo there is nothing to preview.
        viewport.update(cx, |viewport, cx| viewport.set_preview(Some(mono), cx));
        assert_eq!(cx.read(|cx| viewport.read(cx).preview()), None);

        viewport.update(cx, |viewport, _| viewport.pretend_image([600, 400]));
        viewport.update(cx, |viewport, cx| viewport.set_preview(Some(mono), cx));
        let (preview, adjust, shown) = cx.read(|cx| {
            let viewport = viewport.read(cx);
            (viewport.preview(), viewport.adjustments(), viewport.shown_adjustments())
        });
        assert_eq!(preview, Some(mono));
        assert_eq!(adjust, Adjustments::default(), "the preview is not taken");
        assert_eq!(shown, mono, "it is what is drawn");

        viewport.update(cx, |viewport, cx| viewport.set_preview(None, cx));
        assert_eq!(cx.read(|cx| viewport.read(cx).shown_adjustments()), Adjustments::default(), "and stops");

        // An edit taken during a preview ends it, even an edit to the values already taken.
        viewport.update(cx, |viewport, cx| viewport.set_preview(Some(mono), cx));
        viewport.update(cx, |viewport, cx| viewport.set_adjustments(Adjustments::default(), cx));
        assert_eq!(cx.read(|cx| viewport.read(cx).preview()), None);
    }
}
