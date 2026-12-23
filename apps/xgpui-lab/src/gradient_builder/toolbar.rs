//! Compact sliders shared by the gradient workshops.
use crate::{
    screen::{TextRole, text},
    theme::Look,
};
use gpui::{Div, Entity, div, prelude::*, px};
use xgpui_luma::controls::slider::SliderControl;
use xgpui_luma_look_radix as radix;

pub(crate) fn saturation_slider(id: &'static str, look: &Look) -> radix::Slider {
    radix::Slider::new(id).look(look).range(-100.0..100.0).step(1.0).value(0.0)
}

pub(crate) fn saturation(look: &Look, track: &Entity<SliderControl>, value: f32, selector: &'static str) -> Div {
    let percent = if value == 0. {
        "0%".into()
    } else {
        format!("{value:+.0}%")
    };
    slider(look, "Saturation", track, percent, selector)
}

pub(crate) fn slider(
    look: &Look,
    label: &'static str,
    track: &Entity<SliderControl>,
    value: String,
    selector: &'static str,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(text(look, TextRole::Label, label))
        .child(div().w(px(100.)).debug_selector(move || selector.into()).child(track.clone()))
        .child(div().w(px(44.)).child(text(look, TextRole::Label, value)))
}
