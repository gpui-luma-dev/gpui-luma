//! Concept 01, "Spatial canvas & HUD": the photo takes the whole workspace, and the tools float over it.
//! A glass pill at the top carries the file, a live histogram and the exposure; a key-light ring sits
//! on the image; a legend of the canvas gestures and the active mode run along the bottom.
//!
//! The pieces are read-only placeholders: the pill follows the viewport, the ring holds the mockup's
//! position, and the buttons do nothing yet.
use std::sync::Arc;

use gpui::{
    Context, Div, Entity, Hsla, IntoElement, Render, SharedString, Subscription, Window, div, prelude::*, px, relative,
    rgb,
};
use xgpui_luma::controls::button::Button;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma_look_radix::{self as radix, ButtonSize, Look};

use super::vector::{MONO, Palette, outlined, photo_frame};
use crate::viewport::{State, Viewport};

/// The key light's ring and the handle at its center.
const RING: f32 = 160.0;
const HANDLE: f32 = 32.0;
/// Where the key light starts, as fractions of the photo's width and height.
const KEY_LIGHT: (f32, f32) = (0.62, 0.34);
/// Fixed hues of the mockup's legend: the key light and the right-click hint.
const AMBER: u32 = 0xf59e0b;
const EMERALD: u32 = 0x34d399;

pub(crate) struct SpatialView {
    look: Arc<Look>,
    viewport: Entity<Viewport>,
    blueprint: bool,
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
            blueprint: false,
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
            State::Ready { label, .. } => (rgb(EMERALD).into(), Some(label.clone())),
            State::Loading(_) => (rgb(AMBER).into(), Some("DECODING…".into())),
            State::Failed(_) => (palette.dim, Some("FAILED".into())),
            State::Empty => (palette.dim, None),
        };
        let name = viewport.file_name().cloned().unwrap_or_else(|| "NO FILE".into());
        let exposure = format!("{:+.2} EV", viewport.adjustments().exposure);
        let histogram = viewport.histogram().cloned();
        let group = || div().flex().items_center().gap(px(8.0));
        let pill =
            div()
                .debug_selector(|| "photolab-darkroom-pill".into())
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(14.0))
                .py(px(6.0))
                .rounded_full()
                .bg(palette.void.opacity(0.8))
                .border_1()
                .border_color(palette.hairline)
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
        outlined(div().rounded_full(), self.blueprint, palette.accent).child(pill)
    }

    /// The key light: a dashed falloff ring around a draggable handle, labelled with its position.
    fn key_light(&self, palette: Palette) -> Div {
        let amber: Hsla = rgb(AMBER).into();
        let (x, y) = KEY_LIGHT;
        div()
            .debug_selector(|| "photolab-darkroom-key-light".into())
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .ml(px(-RING / 2.0))
            .mt(px(-RING / 2.0))
            .w(px(RING))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .size(px(RING))
                    .rounded_full()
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
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(palette.void.opacity(0.85))
                    .border_1()
                    .border_color(amber.opacity(0.4))
                    .text_size(px(10.0))
                    .text_color(amber)
                    .child(format!("KEY LIGHT {:.0}%, {:.0}%", x * 100.0, y * 100.0)),
            )
    }

    /// The canvas gestures, keyword first, and the tool the vertical drag scrubs.
    fn legend(&self, palette: Palette) -> Div {
        let chip = || {
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(palette.void.opacity(0.8))
                .border_1()
                .border_color(palette.hairline)
                .text_size(px(11.0))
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
            .child(
                chip()
                    .debug_selector(|| "photolab-darkroom-legend".into())
                    .child(hint("DRAG UP/DOWN", palette.accent, " on Sky/Ground: Targeted Exposure"))
                    .child(bar())
                    .child(hint("DRAG RING", rgb(AMBER).into(), ": Spatial Key Light"))
                    .child(bar())
                    .child(hint("RIGHT-CLICK", rgb(EMERALD).into(), ": Radial Pie HUD")),
            )
            .child(
                chip()
                    .debug_selector(|| "photolab-darkroom-active-mode".into())
                    .border_color(palette.wire)
                    .gap(px(6.0))
                    .child(div().text_color(palette.text).child("ACTIVE MODE:"))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.accent)
                            .child("TARGETED LUMINANCE"),
                    ),
            )
    }
}

impl Render for SpatialView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(&self.look);
        let frame = photo_frame(&self.viewport, palette, self.blueprint)
            .child(self.key_light(palette))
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
            let viewport = cx.new(|_| Viewport::new(look.clone()));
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
}
