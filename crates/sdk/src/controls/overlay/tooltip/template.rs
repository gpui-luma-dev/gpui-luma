use std::sync::Arc;
use gpui::{AnyElement, IntoElement, div, prelude::*, px};
use super::TooltipRenderModel;
use crate::controls::display::Message;
use crate::style::lss::InlinePosition;

/// Presentation-only renderer; lifecycle and positioning are managed by the SDK.
pub type TooltipTemplate = Arc<dyn Fn(&TooltipRenderModel) -> AnyElement + Send + Sync>;

pub fn bubble(model: &TooltipRenderModel) -> AnyElement {
    div()
        .debug_selector(|| "tooltip-bubble".into())
        .block_mouse_except_scroll()
        .flex()
        .items_center()
        .when(model.shortcut_position == InlinePosition::Left, |row| row.flex_row_reverse())
        .gap(px(model.shortcut_gap))
        .max_w(px(model.max_width))
        .px(px(model.padding))
        .py(px(model.padding_y))
        .rounded(px(model.radius))
        .shadow(model.shadow.clone())
        .bg(model.background)
        .text_color(model.foreground)
        .text_size(px(model.text_size))
        .line_height(px(model.line_height))
        .child(div().debug_selector(|| "tooltip-text".into()).min_w_0().child(Message(model.text.clone().into())))
        .when_some(model.shortcut.clone(), |root, shortcut| {
            root.child(
                div()
                    .debug_selector(|| "tooltip-shortcut".into())
                    .flex_shrink_0()
                    .opacity(model.shortcut_opacity)
                    .text_size(px(model.shortcut_font_size))
                    .child(shortcut),
            )
        })
        .into_any_element()
}
