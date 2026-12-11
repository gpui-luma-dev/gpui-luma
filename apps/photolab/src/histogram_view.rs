//! A histogram painted from its 256-bin counts. Not interactive, so it is a painted element and not a
//! control: it only draws what the engine measured.
use std::sync::Arc;

use gpui::{Bounds, IntoElement, PathBuilder, Pixels, Window, canvas, div, hsla, point, prelude::*, px};
use xgpui_luma_look_radix::Look;

use crate::engine::histogram::{BINS, Histogram};
use crate::theme::PhotolabLookExt;

/// The Develop panel's histogram height.
pub(crate) const HEIGHT: f32 = 96.0;

/// A point on the plot: bin `bin` of a channel at height `count`, scaled by square root so that
/// small populations stay visible next to a tall peak.
fn plot_point(bounds: Bounds<Pixels>, bin: usize, count: u32, peak: u32) -> gpui::Point<Pixels> {
    let height = (count as f32 / peak as f32).sqrt().min(1.0);
    point(
        bounds.origin.x + bounds.size.width * (bin as f32 / (BINS - 1) as f32),
        bounds.origin.y + bounds.size.height * (1.0 - height),
    )
}

fn paint_channel(
    histogram: &Histogram,
    channel: usize,
    bounds: Bounds<Pixels>,
    color: gpui::Hsla,
    stroke: bool,
    window: &mut Window,
) {
    let peak = histogram.plot_peak();
    if peak == 0 {
        return;
    }
    let bins = &histogram.channels[channel];
    let mut path = if stroke {
        PathBuilder::stroke(px(1.0))
    } else {
        PathBuilder::fill()
    };
    if stroke {
        path.move_to(plot_point(bounds, 0, bins[0], peak));
    } else {
        path.move_to(point(bounds.origin.x, bounds.bottom()));
        path.line_to(plot_point(bounds, 0, bins[0], peak));
    }
    for (bin, count) in bins.iter().enumerate().skip(1) {
        path.line_to(plot_point(bounds, bin, *count, peak));
    }
    if !stroke {
        path.line_to(point(bounds.right(), bounds.bottom()));
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The plot across its parent's width at `height`.
pub(crate) fn histogram_view(look: &Look, histogram: Option<Arc<Histogram>>, height: f32) -> impl IntoElement {
    plot(look, histogram)
        .debug_selector(|| "photolab-histogram".into())
        // A fixed height: in a short, scrolling column a flex child would otherwise shrink to nothing.
        .h(px(height))
        .w_full()
}

/// The same plot at thumbnail size, for a panel header.
pub(crate) fn histogram_thumbnail(look: &Look, histogram: Option<Arc<Histogram>>) -> impl IntoElement {
    plot(look, histogram)
        .debug_selector(|| "photolab-histogram-thumbnail".into())
        .w(px(90.0))
        .h(px(24.0))
}

fn plot(look: &Look, histogram: Option<Arc<Histogram>>) -> gpui::Div {
    let chrome = look.chrome();
    let outline = chrome.body_text;
    div()
        .flex_none()
        .rounded(px(6.0))
        .border_1()
        .border_color(chrome.border)
        .bg(chrome.content_background)
        .overflow_hidden()
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |_, bounds, window, _| {
                    let Some(histogram) = &histogram else { return };
                    // Overlapping translucent fills for red, green and blue, then the luma outline.
                    for (channel, hue) in [(0, 0.0), (1, 0.36), (2, 0.62)] {
                        paint_channel(&histogram, channel, bounds, hsla(hue, 0.8, 0.55, 0.45), false, window);
                    }
                    paint_channel(&histogram, 3, bounds, hsla(outline.h, outline.s, outline.l, 0.75), true, window);
                },
            )
            .size_full(),
        )
}
