//! Concept 01, "Spatial canvas & HUD": the photo takes the whole workspace, and the tools float over it.
//! A glass pill at the top carries the file, a live histogram and the exposure; a key-light ring sits
//! on the image; a legend of the canvas gestures and the active mode run along the bottom.
//!
//! The pill follows the viewport. The key light's ring is pinned to a point of the photo, so it moves
//! with pan and zoom, and dragging it moves that point; it does not change the photo yet. The buttons
//! and the legend's other gestures do nothing yet. The pill and chips are the studio's glass cards.
use std::sync::Arc;

use gpui::{
    Bounds, Context, CursorStyle, Div, Entity, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, SharedString, Subscription, Window, canvas, div, point, prelude::*, px,
};
use xgpui_luma::controls::button::Button;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma_look_radix::{self as radix, Accent, Badge, BadgeVariant, ButtonSize, Look};

use super::chrome::{MONO, Palette, glass, hue_look, outlined, photo_frame, tag};
use crate::viewport::{State, Viewport};

/// The key light's ring and the handle at its center.
const RING: f32 = 160.0;
const HANDLE: f32 = 32.0;
/// Where the key light starts, as fractions of the photo's width and height.
const KEY_LIGHT: [f32; 2] = [0.62, 0.34];

pub(crate) struct SpatialView {
    look: Arc<Look>,
    /// The key light's own hue, for its tag.
    amber: Look,
    viewport: Entity<Viewport>,
    blueprint: bool,
    /// The key light's center, as fractions of the photo's width and height.
    key_light: [f32; 2],
    /// While the ring is dragged: the pointer's offset from the ring's center.
    grab: Option<Point<Pixels>>,
    /// The overlay layer's bounds in the window, where the ring is placed.
    layer: Bounds<Pixels>,
    actions: Entity<Button>,
    radial: Entity<Button>,
    _observe: Subscription,
}

impl SpatialView {
    pub fn new(look: &Arc<Look>, viewport: Entity<Viewport>, cx: &mut Context<Self>) -> Self {
        let actions = radix::Button::new("photolab-darkroom-actions")
            .look(look)
            .soft()
            .gray()
            .size(ButtonSize::One)
            .label("⌘K Actions")
            .spawn(cx);
        let radial = radix::Button::new("photolab-darkroom-radial")
            .look(look)
            .soft()
            .size(ButtonSize::One)
            .label("Radial HUD")
            .spawn(cx);
        Self {
            look: look.clone(),
            amber: hue_look(Accent::Amber),
            blueprint: false,
            key_light: KEY_LIGHT,
            grab: None,
            layer: Bounds::default(),
            actions,
            radial,
            _observe: cx.observe(&viewport, |_, _, cx| cx.notify()),
            viewport,
        }
    }

    pub fn set_blueprint(&mut self, blueprint: bool, cx: &mut Context<Self>) {
        self.blueprint = blueprint;
        cx.notify();
    }

    /// The glass pill: the file and its state, the histogram and exposure, then the HUD buttons.
    fn pill(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let viewport = self.viewport.read(cx);
        let (status, camera): (Hsla, Option<SharedString>) = match viewport.state() {
            State::Ready { label, .. } => (palette.green, Some(label.clone())),
            State::Loading(_) => (palette.amber, Some("DECODING…".into())),
            State::Failed(_) => (palette.dim, Some("FAILED".into())),
            State::Empty => (palette.dim, None),
        };
        let name = viewport.file_name().cloned().unwrap_or_else(|| "NO FILE".into());
        let exposure = format!("{:+.2} EV", viewport.adjustments().exposure);
        let histogram = viewport.histogram().cloned();
        let group = || div().flex().items_center().gap(px(8.0));
        let row =
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(14.0))
                .py(px(6.0))
                .child(
                    group()
                        .pr(px(8.0))
                        .border_r_1()
                        .border_color(palette.hairline)
                        .child(div().size(px(8.0)).rounded_full().bg(status))
                        .child(div().text_size(px(11.0)).font_weight(gpui::FontWeight::MEDIUM).child(name))
                        .children(camera.map(|camera| {
                            div().text_size(px(10.0)).text_color(palette.dim).child(camera.to_uppercase())
                        })),
                )
                .child(
                    group()
                        .pr(px(8.0))
                        .border_r_1()
                        .border_color(palette.hairline)
                        .child(crate::histogram_view::histogram_thumbnail(&self.look, histogram))
                        .child(
                            div()
                                .w(px(64.0))
                                .flex()
                                .justify_end()
                                .text_size(px(11.0))
                                .text_color(palette.accent)
                                .child(exposure),
                        ),
                )
                .child(group().gap(px(6.0)).child(self.actions.clone()).child(self.radial.clone()));
        let pill = glass(&self.look, 999.0)
            .child(row)
            .into_element()
            .debug_selector(|| "photolab-darkroom-pill".into());
        outlined(div().rounded_full(), self.blueprint, palette.accent).child(pill)
    }

    /// The ring is pressed: hold where on it, so it doesn't jump to the pointer.
    fn grab_ring(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(center) = self.viewport.read(cx).window_point(self.key_light) else {
            return;
        };
        self.grab = Some(point(event.position.x - center.x, event.position.y - center.y));
        cx.stop_propagation();
        cx.notify();
    }

    /// Follow the pointer while the ring is held, keeping its center on the photo.
    fn drag_ring(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(grab) = self.grab else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.release_ring(cx);
            return;
        }
        let center = point(event.position.x - grab.x, event.position.y - grab.y);
        let Some([x, y]) = self.viewport.read(cx).photo_point(center) else {
            return;
        };
        self.key_light = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
        cx.notify();
    }

    fn release_ring(&mut self, cx: &mut Context<Self>) {
        if self.grab.take().is_some() {
            cx.notify();
        }
    }

    /// The key light: a dashed falloff ring around a handle, pinned to its point of the photo and
    /// labelled with it. Nothing shows with no photo.
    fn key_light(&self, palette: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let center = self.viewport.read(cx).window_point(self.key_light)?;
        let amber = palette.amber;
        let [x, y] = self.key_light;
        let held = self.grab.is_some();
        let ring = div()
            .debug_selector(|| "photolab-darkroom-key-light".into())
            .absolute()
            .left(center.x - self.layer.origin.x - px(RING / 2.0))
            .top(center.y - self.layer.origin.y - px(RING / 2.0))
            .w(px(RING))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .debug_selector(|| "photolab-darkroom-key-light-ring".into())
                    .id("photolab-darkroom-key-light-ring")
                    .size(px(RING))
                    .rounded_full()
                    .when(held, |ring| ring.cursor(CursorStyle::ClosedHand))
                    .when(!held, |ring| ring.cursor(CursorStyle::OpenHand))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.grab_ring(event, cx)))
                    .border_1()
                    .border_dashed()
                    .border_color(amber.opacity(0.5))
                    .bg(amber.opacity(0.05))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(HANDLE))
                            .rounded_full()
                            .bg(palette.void.opacity(0.85))
                            .border_2()
                            .border_color(amber)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().size(px(8.0)).rounded_full().bg(amber)),
                    ),
            )
            .child(tag(Badge::new(&self.amber, format!("KEY LIGHT {:.0}%, {:.0}%", x * 100.0, y * 100.0))
                .variant(BadgeVariant::Surface)));
        Some(ring)
    }

    /// The layer over the photo that holds the key light: it measures where it sits in the window, and
    /// follows the pointer anywhere in the window while the ring is held, as the scrubbers do.
    fn overlay(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let entity = cx.entity();
        let held = self.grab.is_some();
        div().absolute().inset_0().children(self.key_light(palette, cx)).child(
            canvas(
                {
                    let entity = entity.clone();
                    move |bounds, _, cx| {
                        entity.update(cx, |this, cx| {
                            if this.layer != bounds {
                                this.layer = bounds;
                                cx.notify();
                            }
                        })
                    }
                },
                move |_, _, window, _| {
                    if held {
                        window.set_window_cursor_style(CursorStyle::ClosedHand);
                    }
                    let moving = entity.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase.bubble() {
                            moving.update(cx, |this, cx| this.drag_ring(event, cx));
                        }
                    });
                    let releasing = entity.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() {
                            releasing.update(cx, |this, cx| this.release_ring(cx));
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }

    /// The canvas gestures, keyword first, and the tool the vertical drag scrubs.
    fn legend(&self, palette: Palette) -> Div {
        let chip = |id: &'static str, row: Div| {
            glass(&self.look, 8.0)
                .child(row.flex().items_center().px(px(12.0)).py(px(6.0)).text_size(px(11.0)))
                .into_element()
                .debug_selector(move || id.into())
        };
        let hint = |key: &'static str, color: Hsla, text: &'static str| {
            div()
                .flex()
                .child(div().font_weight(gpui::FontWeight::BOLD).text_color(color).child(key))
                .child(div().text_color(palette.text).child(text))
        };
        let bar = || div().text_color(palette.dim).child("|");
        div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(12.0))
            .flex()
            .flex_wrap()
            .justify_between()
            .items_end()
            .gap(px(8.0))
            .child(chip(
                "photolab-darkroom-legend",
                div()
                    .gap(px(12.0))
                    .child(hint("DRAG UP/DOWN", palette.accent, " on Sky/Ground: Targeted Exposure"))
                    .child(bar())
                    .child(hint("DRAG RING", palette.amber, ": Spatial Key Light"))
                    .child(bar())
                    .child(hint("RIGHT-CLICK", palette.green, ": Radial Pie HUD")),
            ))
            .child(chip(
                "photolab-darkroom-active-mode",
                div().gap(px(6.0)).child(div().text_color(palette.text).child("ACTIVE MODE:")).child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(palette.accent)
                        .child("TARGETED LUMINANCE"),
                ),
            ))
    }
}

impl Render for SpatialView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(&self.look);
        let frame = photo_frame(&self.look, &self.viewport, self.blueprint)
            .child(self.overlay(palette, cx))
            .child(self.legend(palette))
            .child(
                div()
                    .absolute()
                    .top(px(16.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(self.pill(palette, cx)),
            );
        div().size_full().p(px(12.0)).font_family(MONO).text_color(palette.text).child(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hud_floats_over_the_photo_with_the_pill_centered_and_the_legend_at_the_bottom() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (_, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| {
                let mut viewport = Viewport::new(look.clone());
                viewport.pretend_image([6000, 4000]);
                viewport
            });
            SpatialView::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(px(1400.0), px(900.0)));
        cx.run_until_parked();
        let frame = cx.debug_bounds("photolab-darkroom-frame").expect("the photo frame is laid out");
        assert!(frame.size.width > px(1300.0), "the photo takes the whole workspace: {frame:?}");
        let pill = cx.debug_bounds("photolab-darkroom-pill").expect("the pill is laid out");
        assert!((pill.center().x - frame.center().x).abs() <= px(1.0), "the pill is centered: {pill:?}");
        assert!(pill.top() > frame.top() && pill.top() < frame.top() + px(40.0), "{pill:?}");
        let light = cx.debug_bounds("photolab-darkroom-key-light").expect("the key light is laid out");
        assert!(frame.contains(&light.origin) && frame.contains(&light.bottom_right()), "{light:?}");
        for name in ["photolab-darkroom-legend", "photolab-darkroom-active-mode"] {
            let chip = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is laid out"));
            assert!(chip.bottom() <= frame.bottom() && chip.bottom() > frame.bottom() - px(30.0), "{name}: {chip:?}");
        }
        assert!(
            cx.debug_bounds("photolab-darkroom-legend").unwrap().right()
                < cx.debug_bounds("photolab-darkroom-active-mode").unwrap().left()
        );
    }

    #[test]
    fn dragging_the_key_light_moves_its_point_of_the_photo_and_not_the_photo() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (view, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| {
                let mut viewport = Viewport::new(look.clone());
                viewport.pretend_image([6000, 4000]);
                viewport
            });
            SpatialView::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(px(1400.0), px(900.0)));
        cx.run_until_parked();
        let viewport = cx.read(|cx| view.read(cx).viewport.clone());
        let ring = |cx: &mut gpui::VisualTestContext| {
            cx.debug_bounds("photolab-darkroom-key-light-ring").expect("the ring is laid out")
        };
        // The viewport fits the photo while it is drawn; the test window draws the ring again only
        // when asked.
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let start = ring(cx);
        // The ring sits on its point of the photo.
        let pinned = cx.read(|cx| viewport.read(cx).window_point(KEY_LIGHT)).expect("a photo is open");
        assert!(
            (start.center().x - pinned.x).abs() <= px(1.5) && (start.center().y - pinned.y).abs() <= px(1.5),
            "{start:?} vs {pinned:?}"
        );
        let corner = cx.read(|cx| viewport.read(cx).photo_point(point(px(100.0), px(100.0))));

        // Grab it off center and drag: it moves with the pointer and the label follows.
        let from = start.center() + point(px(20.0), px(10.0));
        cx.simulate_mouse_down(from, MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_move(from + point(px(120.0), px(60.0)), MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_up(from + point(px(120.0), px(60.0)), MouseButton::Left, gpui::Modifiers::none());
        cx.run_until_parked();
        let moved = ring(cx);
        assert!((moved.left() - start.left() - px(120.0)).abs() <= px(1.5), "{start:?} -> {moved:?}");
        assert!((moved.top() - start.top() - px(60.0)).abs() <= px(1.5), "{start:?} -> {moved:?}");
        let [x, y] = cx.read(|cx| view.read(cx).key_light);
        assert!(x > KEY_LIGHT[0] && y > KEY_LIGHT[1], "{x}, {y}");
        assert_eq!(cx.read(|cx| viewport.read(cx).photo_point(point(px(100.0), px(100.0)))), corner, "the photo stays");

        // A move after the release leaves it where it is.
        cx.simulate_mouse_move(from, None, gpui::Modifiers::none());
        assert_eq!(cx.read(|cx| view.read(cx).key_light), [x, y]);

        // It stays on the photo: dragged far off, its center stops at the edge.
        let center = ring(cx).center();
        cx.simulate_mouse_down(center, MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_move(center + point(px(3000.0), px(3000.0)), MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_up(center + point(px(3000.0), px(3000.0)), MouseButton::Left, gpui::Modifiers::none());
        assert_eq!(cx.read(|cx| view.read(cx).key_light), [1.0, 1.0]);
    }
}
