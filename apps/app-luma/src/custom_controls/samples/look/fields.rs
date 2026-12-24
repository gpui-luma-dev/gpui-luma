//! Field looks: the text field, the text area, the selector and the slider.
use std::sync::Arc;

use gpui::{Context, IntoElement, ParentElement, Styled, div, px};
use xgpui_luma::controls::selector::{SelectorBuilder, SelectorItem};
use xgpui_luma::controls::textarea::TextAreaBuilder;

use super::{row, sample};
use crate::custom_controls::kit::{CardSize, Gallery, Sample};
use crate::language::{self, messages::*};
use crate::theme::Look;

pub(crate) fn text_field(look: &Arc<Look>, _index: usize, cx: &mut Context<Gallery>) -> Sample {
    let field = xgpui_luma::controls::textfield::new("look-textfield")
        .template(look.textfield_template())
        .placeholder(language::text(msg_cc_look_placeholder))
        .aria_label(language::text(msg_cc_look_textfield_name))
        .full_width(true)
        .spawn(cx);
    sample(msg_cc_look_textfield_name, msg_cc_look_textfield_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().w(px(180.)).child(field.clone())).into_any_element()
    })
}

pub(crate) fn text_area(look: &Arc<Look>, _index: usize, cx: &mut Context<Gallery>) -> Sample {
    let area = TextAreaBuilder::new("look-textarea")
        .theme(look.textarea_theme())
        .placeholder(language::text(msg_cc_look_notes_placeholder))
        .aria_label(language::text(msg_cc_look_textarea_name))
        .rows(3)
        .full_width(true)
        .spawn(cx);
    sample(msg_cc_look_textarea_name, msg_cc_look_textarea_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().w(px(180.)).child(area.clone())).into_any_element()
    })
}

pub(crate) fn selector(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let selector = SelectorBuilder::new("look-selector")
        .template(look.selector_template())
        .items([
            SelectorItem::new("day").label(language::text(msg_cc_look_day)),
            SelectorItem::new("week").label(language::text(msg_cc_look_week)),
            SelectorItem::new("month").label(language::text(msg_cc_look_month)),
        ])
        .selected_id("week")
        .aria_label(language::text(msg_cc_look_selector_name))
        .on_selection_changed(cx, move |this: &mut Gallery, _, _, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_selector_name, msg_cc_look_selector_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().w(px(160.)).child(selector.clone())).into_any_element()
    })
}

pub(crate) fn slider(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let slider = xgpui_luma::controls::slider::new("look-slider")
        .template(look.slider_template())
        .range(0.0..100.0)
        .step(1.0)
        .value(40.0)
        .aria_label(language::text(msg_cc_look_slider_name))
        .on_value_changed(cx, move |this: &mut Gallery, _, _, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_slider_name, msg_cc_look_slider_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().w(px(180.)).child(slider.clone())).into_any_element()
    })
}
