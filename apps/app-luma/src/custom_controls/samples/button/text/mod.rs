//! Text button: a label that changes, set from the builder's own `set_label`.
//!
//! No template and no content closure: the button keeps the look's face and only its label moves.
use std::cell::Cell;
use std::rc::Rc;

use gpui::{Context, IntoElement, ParentElement, Styled, div};
use std::sync::Arc;
use xgpui_luma::controls::button::{ButtonEvent, ButtonEventExt};
use xgpui_luma::prelude::UiText;
use xgpui_luma_l10n::L10nExt;
use xgpui_luma_look_radix::{self as radix, Look};

use crate::custom_controls::kit::type_scale::sample_header;
use crate::custom_controls::kit::{CardSize, Gallery, Rung, Sample};
use crate::language::{self, Named, messages::*};

pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let button = radix::Button::new("custom-controls-button-text")
        .look(look)
        .spawn(cx)
        .named(language::text(msg_cc_button_new), cx);
    button.update(cx, |button, cx| button.set_label(language::text(msg_cc_button_new), cx));
    let clicks = Rc::new(Cell::new(0usize));
    let target = button.clone();
    button.clone().on_event(cx, move |this: &mut Gallery, event: &ButtonEvent, cx| {
        if !event.is_activate() {
            return;
        }
        this.activate_index(index, cx);
        clicks.set(clicks.get() + 1);
        let count = clicks.get();
        let label = UiText::localized(move |cx| cx.tr_message(msg_cc_button_new_count(count)));
        target.update(cx, |button, cx| {
            button.set_label(label.clone(), cx);
            button.set_aria_label(Some(label), cx);
        });
    });
    Sample {
        name: msg_cc_button_text_name,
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
                    cx.tr_message(msg_cc_button_text_title()),
                    cx.tr_message(msg_cc_button_text_subtitle()),
                ))
                .child(button.clone())
                .into_any_element()
        }),
    }
}
