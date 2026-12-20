//! Text labels in the track: words of different widths, so the track has to size to the longer (#311).

use std::sync::Arc;

use xgpui_luma_l10n::Message;
use gpui::{prelude::*, *};
use xgpui_luma_look_radix::{self as radix, Look, SwitchSize};

use crate::language::{self, messages::*};
use xgpui_luma_l10n::L10nExt;
use crate::custom_controls::kit::type_scale::*;
use crate::custom_controls::kit::{Body, CardSize, Gallery, Rung, Sample};

pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    // (off label, on label): the second pair's labels differ in width.
    type Words = fn() -> Message<'static>;
    // The first item is the id key.
    let rows: [(&str, Words, Words, Words); 2] =
        [("OFF", msg_cc_off, msg_cc_on, msg_cc_power), ("DAY", msg_cc_day, msg_cc_night, msg_cc_day_night)];
    let rows = rows.map(|(key, off, on, spoken)| {
        [false, true].map(|checked| {
            let switch = radix::Switch::new(format!("custom-controls-labels-{key}-{checked}"))
                .look(look)
                .size(SwitchSize::Three)
                .checked(checked)
                .aria_label(language::text(spoken))
                .on_value_changed(cx, move |this: &mut Gallery, _, cx| this.activate_index(index, cx))
                .spawn(cx);
            switch.update(cx, |switch, cx| {
                switch.set_switch_track_content(
                    move |model, _| {
                        div()
                            .px(px(5.))
                            .whitespace_nowrap()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(model.foreground())
                            .child(language::label(if model.data.checked { on } else { off }))
                            .into_any_element()
                    },
                    cx,
                );
            });
            switch
        })
    });
    let body: Body = Box::new(move |look, cx| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .w_full()
            .child(sample_header(look, cx.tr_message(msg_cc_labels_title()), cx.tr_message(msg_cc_labels_subtitle())))
            .children(rows.clone().map(|row| div().flex().items_center().gap_4().children(row)))
            .into_any_element()
    });
    Sample { name: msg_cc_labels_name, rung: Rung::Builder, size: CardSize::STANDARD, body }
}
