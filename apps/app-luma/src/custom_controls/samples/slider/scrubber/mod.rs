//! The Scrubber sample.

use std::sync::Arc;

use gpui::{prelude::*, *};
use lucide_svg_static::Icon;
use xgpui_luma::infra::icon::lucide_icon;
use xgpui_luma_look_radix::{self as radix, Look};

use crate::language::{self, messages::*};
use xgpui_luma_l10n::{L10nExt, LayoutDirection};
use crate::custom_controls::kit::type_scale::*;
use crate::custom_controls::kit::{Body, CardSize, Gallery, Rung, Sample};
use crate::theme::ColorVizLookExt;

/// The Scrubber design's length in seconds.
const DURATION: f32 = 240.;

/// `m:ss` for a time in seconds.
fn clock(seconds: f32) -> String {
    let total = seconds.max(0.).round() as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Scrubber: a media timeline with a preview card while hovered or pressed. A template modifier
/// over the themed template.
fn body(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Body {
    let chrome = look.chrome();
    let (card_border, card_text) = (chrome.body_text, chrome.body_text);
    // The SDK builder, with the Radix template, because the Radix builder has no accessible name.
    let slider = xgpui_luma::controls::slider::new("custom-controls-scrubber")
        .template(radix::slider_template_for(look, Default::default(), Default::default()))
        .motion_defaults(look.motion_defaults().slider)
        .aria_label(language::text(msg_cc_scrubber_position))
        .value_text(clock)
        .range(0.0..DURATION)
        .step(1.0)
        .value(118.0)
        .on_value_changed(cx, move |this: &mut Gallery, _, _, cx| this.activate_index(index, cx))
        .with_template_modifier(move |root, model| {
            let Some(thumb) = model.thumbs.first() else { return root };
            let position = thumb.position.clamp(0., 1.);
            let time = clock(model.range.value_at(position));
            // A preview card above the handle while it is hovered or pressed: a frame from the
            // video with its time, like a video player's scrub preview.
            // Positions are logical; a right-to-left slider draws them mirrored.
            let position = if model.reversed { 1. - position } else { position };
            root.when(model.state.pressed || model.state.hovered, |root| {
                root.child(
                    div().absolute().left(px(0.)).right(px(0.)).top(px(-58.)).child(
                        div()
                            .absolute()
                            .left(relative(position))
                            .ml(px(-31.))
                            .w(px(62.))
                            .h(px(46.))
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(card_border)
                            .bg(linear_gradient(
                                150.,
                                linear_color_stop(hsla(0.74, 0.55, 0.42, 1.), 0.),
                                linear_color_stop(hsla(0.6, 0.55, 0.22, 1.), 1.),
                            ))
                            .flex()
                            .items_end()
                            .justify_center()
                            .child(div().pb_1().text_size(px(FIELD_VALUE)).text_color(card_text).child(time)),
                    ),
                )
            })
        })
        .spawn(cx);
    Box::new(move |look, cx| {
        let chrome = look.chrome();
        let seconds = slider.read(cx).value();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(sample_header(
                look,
                cx.tr_message(msg_cc_scrubber_title()),
                cx.tr_message(msg_cc_scrubber_subtitle()),
            ))
            .child(
                div()
                    .w_full()
                    .h(px(56.))
                    .rounded_lg()
                    .bg(linear_gradient(
                        160.,
                        linear_color_stop(chrome.border, 0.),
                        linear_color_stop(chrome.content_background, 1.),
                    ))
                    .border_1()
                    .border_color(chrome.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(lucide_icon(Icon::Play, chrome.muted_text, 18.)),
            )
            .child(div().w_full().pt_2().child(slider.clone()))
            .child(
                div()
                    .w_full()
                    .flex()
                    // The elapsed time sits at the end of the track where the slider starts.
                    .when(cx.layout_direction() == LayoutDirection::Rtl, |row| row.flex_row_reverse())
                    .justify_between()
                    .text_size(px(FIELD_VALUE))
                    .text_color(chrome.muted_text)
                    .child(clock(seconds))
                    .child(clock(DURATION)),
            )
            .into_any_element()
    })
}

/// The sample the page lists.
pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    Sample {
        name: msg_cc_scrubber_name,
        rung: Rung::Modifier,
        size: CardSize::STANDARD,
        body: body(look, index, cx),
    }
}
