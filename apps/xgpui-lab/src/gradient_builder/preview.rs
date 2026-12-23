//! Window overlay shared by the gradient workshops.
use crate::{
    language::{LabLabel as _, ui},
    theme::{ColorVizLookExt, Look, icon_button},
};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, Entity, Focusable, Pixels, Render, Size, Window, anchored, deferred,
    div, point, prelude::*, px, size,
};
use lucide_svg_static::Icon;
use xgpui_luma::controls::button::Button;
use xgpui_luma_look_radix as radix;

/// Leave room above the artwork for the close button even at the minimum window size.
pub(crate) fn preview_size(viewport: Size<Pixels>) -> Size<Pixels> {
    let inset = (viewport.width.min(viewport.height) * 0.07).clamp(px(52.), px(80.));
    size(viewport.width - inset * 2., viewport.height - inset * 2.)
}

pub(crate) struct GradientPreview<M> {
    pub(crate) button: Entity<Button>,
    close: Entity<Button>,
    set_open: fn(&mut M, bool, &mut Context<M>),
}

impl<M: Render> GradientPreview<M> {
    pub(crate) fn new(
        id: &'static str,
        look: &Look,
        cx: &mut Context<M>,
        set_open: fn(&mut M, bool, &mut Context<M>),
    ) -> Self {
        let button = radix::Button::new(id)
            .look(look)
            .outline()
            .lab_label("Preview")
            .with_template_modifier(move |row, _| row.debug_selector(move || id.into()))
            .on_activate(cx, move |lab, cx| {
                set_open(lab, true, cx);
                cx.notify();
            })
            .spawn(cx);
        let close = icon_button("gradient-close-preview", Icon::X)
            .look(look)
            .gray()
            .solid()
            .radius(radix::Radius::Full)
            .size(radix::ButtonSize::Two)
            .icon_size(18.)
            .with_template_modifier(|row, _| row.debug_selector(|| "gradient-close-preview".into()))
            .on_activate(cx, move |lab, cx| {
                set_open(lab, false, cx);
                cx.notify();
            })
            .spawn(cx);
        close.update(cx, |button, cx| button.set_aria_label(Some(ui("Close")), cx));
        Self { button, close, set_open }
    }

    pub(crate) fn restore_focus(&self, window: &mut Window, cx: &mut Context<M>) {
        if self.close.focus_handle(cx).is_focused(window) {
            window.focus(&self.button.focus_handle(cx), cx);
        }
    }

    pub(crate) fn overlay(
        &self,
        surface: impl IntoElement,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<M>,
    ) -> AnyElement {
        self.overlay_in_frame(surface, preview_size(window.viewport_size()), look, window, cx)
    }

    pub(crate) fn overlay_in_frame(
        &self,
        surface: impl IntoElement,
        frame: Size<Pixels>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<M>,
    ) -> AnyElement {
        let viewport = window.viewport_size();
        let right = (viewport.width - frame.width) * 0.5;
        let top = (viewport.height - frame.height) * 0.5;
        let set_open = self.set_open;
        window.focus(&self.close.focus_handle(cx), cx);
        let overlay = div()
            .id("gradient-preview-overlay")
            .debug_selector(|| "gradient-preview-overlay".into())
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .bg(gpui::rgba(0x000000ad))
            .capture_key_down(cx.listener(move |lab, event: &gpui::KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        set_open(lab, false, cx);
                        cx.notify();
                    }
                    "tab" => {}
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("gradient-preview-backdrop")
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |lab, _, _, cx| {
                        set_open(lab, false, cx);
                        cx.notify();
                        cx.stop_propagation();
                    }))
                    // An opaque backing keeps translucent stops independent of the UI behind them.
                    .child(
                        div()
                            .w(frame.width)
                            .h(frame.height)
                            .bg(look.chrome().content_background)
                            .shadow_lg()
                            .child(surface),
                    ),
            )
            .child(div().absolute().top_0().right(right).h(top).flex().items_center().child(self.close.clone()))
            .with_animation("gradient-reveal", Animation::new(std::time::Duration::from_millis(140)), |view, t| {
                view.opacity(0.92 + 0.08 * t)
            });
        deferred(anchored().position(point(px(0.), px(0.))).child(overlay))
            .with_priority(2)
            .into_any_element()
    }
}
