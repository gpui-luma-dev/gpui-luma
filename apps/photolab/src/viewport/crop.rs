//! The crop editor: handles over the whole frame, and the viewport's rotate, flip and ratio edits.
use super::*;

/// How much of the viewport the whole frame fills while cropping, leaving room around the handles.
pub(super) const CROP_FIT: f32 = 0.9;
/// How near, in logical pixels, a press must be to a crop edge to take hold of it.
const HANDLE_REACH: f32 = 14.0;
const HANDLE_SIZE: f32 = 10.0;

/// A crop handle being dragged, with where it started.
#[derive(Clone, Copy)]
pub(super) struct CropDrag {
    handle: Handle,
    from: Point<Pixels>,
    start: Rect,
    ratio: Option<f32>,
}

impl Viewport {
    pub fn is_cropping(&self) -> bool {
        self.cropping.is_some()
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu_open
    }

    pub fn set_menu_open(&mut self, open: bool) {
        self.menu_open = open;
    }

    /// The locked crop ratio, long side over short side.
    pub fn crop_ratio(&self) -> Option<f32> {
        self.crop_ratio
    }

    pub fn toggle_crop(&mut self, cx: &mut Context<Self>) {
        if self.cropping.is_some() {
            self.finish_crop(cx);
        } else if self.image.is_some() {
            self.show_original = false;
            self.cropping = Some(self.adjust.geometry);
            self.crop_changed_mode(cx);
        }
    }

    /// Keep the crop and close the editor.
    pub fn finish_crop(&mut self, cx: &mut Context<Self>) {
        if self.cropping.take().is_some() {
            self.crop_changed_mode(cx);
        }
    }

    /// Close the editor and put back the geometry it opened with.
    pub fn cancel_crop(&mut self, cx: &mut Context<Self>) {
        let Some(before) = self.cropping.take() else { return };
        self.adjust.geometry = before;
        self.crop_changed_mode(cx);
    }

    pub(super) fn crop_changed_mode(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.crop_drag = None;
        self.layout(true);
        self.apply_denoise();
        self.render_frame(cx);
        self.request_histogram(cx);
        cx.notify();
    }

    pub(super) fn edit_geometry(&mut self, edit: impl FnOnce(&mut Geometry), cx: &mut Context<Self>) {
        if self.image.is_none() {
            return;
        }
        let mut adjust = self.adjust;
        edit(&mut adjust.geometry);
        self.set_adjustments(adjust, cx);
    }

    pub fn rotate_right(&mut self, cx: &mut Context<Self>) {
        self.edit_geometry(Geometry::rotate_right, cx);
    }

    pub fn rotate_left(&mut self, cx: &mut Context<Self>) {
        self.edit_geometry(Geometry::rotate_left, cx);
    }

    pub fn flip_horizontal(&mut self, cx: &mut Context<Self>) {
        self.edit_geometry(Geometry::flip_horizontal, cx);
    }

    pub fn flip_vertical(&mut self, cx: &mut Context<Self>) {
        self.edit_geometry(Geometry::flip_vertical, cx);
    }

    /// `long_over_short` in the orientation the crop has now.
    pub(super) fn oriented_ratio(&self, long_over_short: f32) -> f32 {
        if self.adjust.geometry.crop_ratio(self.source) >= 1.0 {
            long_over_short
        } else {
            1.0 / long_over_short
        }
    }

    /// Lock the crop to a ratio (long side over short side), or free it.
    pub fn set_crop_ratio(&mut self, ratio: Option<f32>, cx: &mut Context<Self>) {
        self.crop_ratio = ratio;
        if let Some(ratio) = ratio {
            let (ratio, source) = (self.oriented_ratio(ratio), self.source);
            self.edit_geometry(|geometry| geometry.crop = geometry.with_ratio(source, ratio), cx);
        }
        cx.notify();
    }

    /// Turn the crop from landscape to portrait or back.
    pub fn swap_crop_ratio(&mut self, cx: &mut Context<Self>) {
        let source = self.source;
        self.edit_geometry(
            |geometry| geometry.crop = geometry.with_ratio(source, 1.0 / geometry.crop_ratio(source)),
            cx,
        );
    }

    /// The crop rectangle on screen, in window coordinates, while cropping.
    pub(super) fn crop_bounds(&self) -> Option<Bounds<Pixels>> {
        let image = self.image.filter(|_| self.cropping.is_some())?;
        let crop = self.adjust.geometry.effective_crop(self.source);
        let center = self.bounds.center();
        let to_screen = |x: f32, y: f32| {
            let offset = |at: f32, axis: usize| {
                px((at * image[axis] as f32 - self.camera.center[axis]) * self.camera.zoom / self.scale)
            };
            point(center.x + offset(x, 0), center.y + offset(y, 1))
        };
        Some(Bounds::from_corners(to_screen(crop.x, crop.y), to_screen(crop.x + crop.w, crop.y + crop.h)))
    }

    /// Which part of the crop rectangle is at `position`.
    pub(super) fn handle_at(&self, position: Point<Pixels>) -> Option<Handle> {
        let crop = self.crop_bounds()?;
        let reach = px(HANDLE_REACH);
        if !crop.dilate(reach).contains(&position) {
            return None;
        }
        let side = |at: Pixels, near: Pixels, far: Pixels| {
            let (to_near, to_far) = ((at - near).abs(), (at - far).abs());
            if to_near <= reach && to_near <= to_far {
                -1
            } else if to_far <= reach {
                1
            } else {
                0
            }
        };
        Some(Handle { x: side(position.x, crop.left(), crop.right()), y: side(position.y, crop.top(), crop.bottom()) })
    }

    /// A press while cropping takes hold of the handle under it, if any.
    pub(super) fn press_crop(&mut self, position: Point<Pixels>) {
        self.crop_drag = self.handle_at(position).map(|handle| CropDrag {
            handle,
            from: position,
            start: self.adjust.geometry.effective_crop(self.source),
            ratio: self.crop_ratio.map(|ratio| self.oriented_ratio(ratio)),
        });
    }

    /// The pointer moved with a handle held: drag it, or let go if the button is up.
    pub(super) fn move_crop(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.crop_drag else { return };
        if event.pressed_button == Some(MouseButton::Left) {
            self.drag_crop(drag, event.position, cx);
        } else {
            self.crop_drag = None;
        }
    }

    fn drag_crop(&mut self, drag: CropDrag, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(image) = self.image else { return };
        let fraction = |by: Pixels, side: u32| by.as_f32() * self.scale / self.camera.zoom / side as f32;
        let delta = [fraction(position.x - drag.from.x, image[0]), fraction(position.y - drag.from.y, image[1])];
        let source = self.source;
        self.edit_geometry(
            |geometry| geometry.crop = geometry.drag(source, drag.start, drag.handle, delta, drag.ratio),
            cx,
        );
    }
}

/// Dim what the crop leaves out, then draw its edge, thirds and handles.
pub(super) fn paint_crop(crop: Bounds<Pixels>, viewport: Bounds<Pixels>, window: &mut Window) {
    let mut quad = |left: Pixels, top: Pixels, right: Pixels, bottom: Pixels, color: gpui::Hsla| {
        if right > left && bottom > top {
            window.paint_quad(gpui::fill(Bounds::from_corners(point(left, top), point(right, bottom)), color));
        }
    };
    let dim = gpui::black().opacity(0.55);
    quad(viewport.left(), viewport.top(), viewport.right(), crop.top(), dim);
    quad(viewport.left(), crop.bottom(), viewport.right(), viewport.bottom(), dim);
    quad(viewport.left(), crop.top(), crop.left(), crop.bottom(), dim);
    quad(crop.right(), crop.top(), viewport.right(), crop.bottom(), dim);

    let (line, third) = (gpui::white().opacity(0.85), gpui::white().opacity(0.35));
    let one = px(1.0);
    for step in 1..3 {
        let x = crop.left() + crop.size.width * (step as f32 / 3.0);
        let y = crop.top() + crop.size.height * (step as f32 / 3.0);
        quad(x, crop.top(), x + one, crop.bottom(), third);
        quad(crop.left(), y, crop.right(), y + one, third);
    }
    quad(crop.left(), crop.top(), crop.right(), crop.top() + one, line);
    quad(crop.left(), crop.bottom() - one, crop.right(), crop.bottom(), line);
    quad(crop.left(), crop.top(), crop.left() + one, crop.bottom(), line);
    quad(crop.right() - one, crop.top(), crop.right(), crop.bottom(), line);

    let half = px(HANDLE_SIZE / 2.0);
    let (center, middle) = (crop.center().x, crop.center().y);
    for x in [crop.left(), center, crop.right()] {
        for y in [crop.top(), middle, crop.bottom()] {
            if x != center || y != middle {
                quad(x - half, y - half, x + half, y + half, gpui::white());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crop_editor_shows_the_whole_frame_and_cancel_restores_it() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (viewport, cx) = app.add_window_view(|_, _| Viewport::new(crate::theme::default_look()));
        viewport.update(cx, |viewport, cx| {
            viewport.pretend_image([600, 400]);
            viewport.rotate_right(cx);
            assert_eq!(viewport.shown_size(), Some([400, 600]));
            viewport.toggle_crop(cx);
            viewport.set_crop_ratio(Some(1.0), cx);
            assert_eq!(viewport.shown_size(), Some([400, 600]), "the whole frame while cropping");
            viewport.finish_crop(cx);
            assert_eq!(viewport.shown_size(), Some([400, 400]));
            viewport.toggle_crop(cx);
            viewport.set_crop_ratio(Some(1.5), cx);
            viewport.swap_crop_ratio(cx);
            viewport.cancel_crop(cx);
            assert_eq!(viewport.shown_size(), Some([400, 400]), "cancel keeps the earlier crop");
            viewport.reset_adjustments(cx);
            assert_eq!((viewport.shown_size(), viewport.crop_ratio()), (Some([600, 400]), None));
        });
    }
}
