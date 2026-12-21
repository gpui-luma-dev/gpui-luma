//! Basic layouts: icon only, text then icon, and icon then text.
//!
//! The icon-only face is the Radix `Icon` role. The other two are presenters laying an icon and a label
//! out on one row, in either order.
use std::sync::Arc;

use gpui::{Context, IntoElement, ParentElement, Styled, div};
use lucide_svg_static::Icon;
use xgpui_luma_l10n::L10nExt;
use xgpui_luma_look_radix::{self as radix, Look};

use crate::custom_controls::kit::type_scale::sample_header;
use crate::custom_controls::kit::{CardSize, Gallery, Rung, Sample};
use crate::custom_controls::samples::button::{activates, icon};
use crate::language::{self, Named, messages::*};

pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let icon_only = radix::Button::new("custom-controls-button-icon-only")
        .look(look)
        .role(xgpui_luma::controls::button_family::ButtonFamilyRole::Icon)
        .icon(Icon::FaceGrinning)
        .spawn(cx)
        .named(language::text(msg_cc_button_emoji), cx);
    let text_icon = radix::Button::new("custom-controls-button-text-icon")
        .look(look)
        .spawn(cx)
        .named(language::text(msg_cc_button_label), cx);
    text_icon.update(cx, |button, cx| {
        button.set_presenter(
            Arc::new(|model, _| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(language::label(msg_cc_button_label))
                    .child(icon(Icon::FaceGrinning, model.foreground()))
                    .into_any_element()
            }),
            cx,
        );
    });
    let icon_text = radix::Button::new("custom-controls-button-icon-text")
        .look(look)
        .spawn(cx)
        .named(language::text(msg_cc_button_label), cx);
    icon_text.update(cx, |button, cx| {
        button.set_presenter(
            Arc::new(|model, _| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(Icon::FaceGrinning, model.foreground()))
                    .child(language::label(msg_cc_button_label))
                    .into_any_element()
            }),
            cx,
        );
    });
    activates(&icon_only, index, cx);
    activates(&text_icon, index, cx);
    activates(&icon_text, index, cx);
    Sample {
        name: msg_cc_button_layouts_name,
        rung: Rung::Builder,
        size: CardSize::WIDE,
        body: Box::new(move |look, cx| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .w_full()
                .child(sample_header(
                    look,
                    cx.tr_message(msg_cc_button_layouts_title()),
                    cx.tr_message(msg_cc_button_layouts_subtitle()),
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .items_center()
                        .gap_3()
                        .child(icon_only.clone())
                        .child(text_icon.clone())
                        .child(icon_text.clone()),
                )
                .into_any_element()
        }),
    }
}
