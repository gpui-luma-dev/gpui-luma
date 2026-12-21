//! The Button samples: one folder per sample, each with its body and the content it gives the button.
use gpui::{AnyElement, Context, Entity, IntoElement, ParentElement, Styled, div, px};
use xgpui_luma::controls::button::{Button, ButtonEvent, ButtonEventExt};

use crate::custom_controls::kit::Gallery;

pub(crate) mod content;
pub(crate) mod counter;
pub(crate) mod layouts;
pub(crate) mod text;

/// Activates sample `index`'s card whenever `button` is activated.
pub(super) fn activates<D: Clone + 'static>(button: &Entity<Button<D>>, index: usize, cx: &mut Context<Gallery>) {
    button.clone().on_event(cx, move |this: &mut Gallery, event: &ButtonEvent, cx| {
        if event.is_activate() {
            this.activate_index(index, cx);
        }
    });
}

/// An icon at the size the samples use.
pub(super) fn icon(icon: lucide_svg_static::Icon, color: gpui::Hsla) -> AnyElement {
    div()
        .text_size(px(16.))
        .child(xgpui_luma::infra::icon::lucide_icon(icon, color, 16.))
        .into_any_element()
}
