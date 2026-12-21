//! Button Styles: what a button's label, content, data and layout can do without a new template.
use std::sync::Arc;

use gpui::Context;
use xgpui_luma_look_radix::Look;

use crate::custom_controls::kit::{Gallery, PageSpec, Sample};
use crate::custom_controls::samples::button::{content, counter, layouts, text};
use crate::language::messages::*;

/// How a sample is built: from the look, its place on the page, and the gallery it belongs to.
type Build = fn(&Arc<Look>, usize, &mut Context<Gallery>) -> Sample;

pub(crate) fn page(look: &Arc<Look>, cx: &mut Context<Gallery>) -> PageSpec {
    let builds: [Build; 4] = [text::sample, content::sample, counter::sample, layouts::sample];
    PageSpec {
        id: "custom-controls-button-styles",
        title: msg_cc_page_buttons,
        lede: msg_cc_buttons_lede,
        samples: builds.iter().enumerate().map(|(index, build)| build(look, index, cx)).collect(),
        active: Some(0),
        attributed: false,
    }
}
