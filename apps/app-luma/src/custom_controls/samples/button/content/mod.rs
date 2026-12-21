//! Custom content: an icon beside the text, from a presenter that replaces the button's content.
//!
//! Each click sets a new presenter, so the face can change in any way the closure can draw.
use std::sync::Arc;

use gpui::{AnyElement, App, Context, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px};
use lucide_svg_static::Icon;
use xgpui_luma::controls::button::{ButtonEvent, ButtonEventExt};
use xgpui_luma::prelude::UiText;
use xgpui_luma_l10n::L10nExt;
use xgpui_luma_look_radix::{self as radix, Look};

use crate::custom_controls::kit::type_scale::sample_header;
use crate::custom_controls::kit::{CardSize, Gallery, Rung, Sample};
use crate::language::{self, Named, messages::*};

/// The text after a click, resolved when it renders so it follows the language.
#[derive(IntoElement)]
struct Customized(usize);

impl RenderOnce for Customized {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        cx.tr_message(msg_cc_button_customized(self.0))
    }
}

pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let button = radix::Button::new("custom-controls-button-content")
        .look(look)
        .spawn(cx)
        .named(language::text(msg_cc_button_layout), cx);
    button.update(cx, |button, cx| {
        button.set_presenter(
            Arc::new(|model, _| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(xgpui_luma::infra::icon::lucide_icon(Icon::Check, model.foreground(), 16.))
                    .child(language::label(msg_cc_button_layout))
                    .into_any_element()
            }),
            cx,
        );
    });
    let clicks = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let target = button.clone();
    button.clone().on_event(cx, move |this: &mut Gallery, event: &ButtonEvent, cx| {
        if !event.is_activate() {
            return;
        }
        this.activate_index(index, cx);
        clicks.set(clicks.get() + 1);
        let count = clicks.get();
        target.update(cx, |button, cx| {
            button.set_presenter(
                Arc::new(move |model, _| -> AnyElement {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(xgpui_luma::infra::icon::lucide_icon(Icon::Check, model.foreground(), 16.))
                        .child(Customized(count))
                        .into_any_element()
                }),
                cx,
            );
            button
                .set_aria_label(Some(UiText::localized(move |cx| cx.tr_message(msg_cc_button_customized(count)))), cx);
        });
    });
    Sample {
        name: msg_cc_button_content_name,
        rung: Rung::Builder,
        size: CardSize::STANDARD,
        body: Box::new(move |look, cx| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .w_full()
                .child(sample_header(
                    look,
                    cx.tr_message(msg_cc_button_content_title()),
                    cx.tr_message(msg_cc_button_content_subtitle()),
                ))
                .child(button.clone())
                .into_any_element()
        }),
    }
}
