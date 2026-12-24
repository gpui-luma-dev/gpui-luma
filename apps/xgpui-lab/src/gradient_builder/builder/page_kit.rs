//! Shared gradient settings rows and renderer benchmarks.
use gpui::{AnyElement, Div, Entity, IntoElement, ParentElement, Styled, div, px};
use xgpui_luma::controls::slider::SliderControl;

use super::view::compact_slider_row;
use crate::screen::{PanelShell, TextRole, text};
use crate::theme::{ColorVizLookExt, Look, TextSize};

/// The last measured cost of one renderer on a page.
#[derive(Clone, Copy, Default)]
pub(super) struct Stats {
    pub cpu_ms: f64,
    pub fps: Option<f64>,
    pub raster_ms: Option<f32>,
}

impl Stats {
    fn words(stats: Option<Self>) -> String {
        match stats {
            Some(stats) => {
                let fps = stats.fps.map(|fps| format!(" · {fps:.0}")).unwrap_or_default();
                let raster = stats.raster_ms.map(|ms| format!(" · raster {ms:.1} ms")).unwrap_or_default();
                format!("{:.2} ms{fps}{raster}", stats.cpu_ms)
            }
            None => "not drawn yet".into(),
        }
    }
}

/// A labeled control, the label left and the control right.
pub(super) fn setting(look: &Look, label: &'static str, control: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(text(look, TextRole::Label, label))
        .child(control)
        .into_any_element()
}

/// A labeled slider with its value at the right.
pub(super) fn slider_setting(
    look: &Look,
    label: &'static str,
    slider: &Entity<SliderControl>,
    value: String,
) -> AnyElement {
    compact_slider_row(label, slider.clone(), value, look.typography_scale(TextSize::Sm), look.chrome())
        .into_any_element()
}

/// One feature row of the matrix: its label, whether it describes what is on the canvas,
/// and per renderer the cell's words and whether that renderer supports it as asked.
pub(super) struct MatrixRow {
    pub label: &'static str,
    pub current: bool,
    pub cells: Vec<(&'static str, bool)>,
}

/// Renderers by features, with the renderer in use and the current feature marked,
/// and each renderer's last measured cost on the page.
pub(super) fn renderer_matrix(
    look: &Look,
    renderers: &[&'static str],
    active: usize,
    rows: Vec<MatrixRow>,
    costs: &[Option<Stats>],
    footer: &'static str,
) -> PanelShell {
    let chrome = look.chrome();
    let cell = |content: Div| div().flex_1().min_w(px(0.)).px_2().child(content);
    let row = |label: Div, cells: Vec<Div>| {
        div()
            .flex()
            .items_center()
            .py_2()
            .border_b_1()
            .border_color(chrome.border)
            .child(div().w(px(190.)).flex_shrink_0().child(label))
            .children(cells.into_iter().map(cell))
    };
    // One size throughout: foreground for what is supported or in use, muted otherwise,
    // and a dot on the renderer in use and the feature on the canvas.
    let shown = |on: bool, words: String| text(look, if on { TextRole::Detail } else { TextRole::Label }, words);
    let marked = |on: bool, words: &str| shown(on, if on { format!("● {words}") } else { words.to_string() });
    let header = row(
        text(look, TextRole::Label, "Feature"),
        renderers.iter().enumerate().map(|(index, name)| marked(index == active, name)).collect(),
    );
    let features = rows.into_iter().map(|feature| {
        row(
            marked(feature.current, feature.label),
            feature.cells.into_iter().map(|(words, supported)| shown(supported, words.to_string())).collect(),
        )
    });
    let cost = row(
        text(look, TextRole::Label, "CPU prep · fps"),
        costs
            .iter()
            .enumerate()
            .map(|(index, stats)| shown(index == active, Stats::words(*stats)))
            .collect(),
    );
    PanelShell::new("Renderers")
        .subtitle(
            "What each renderer can draw, and its last measured cost on this page. A dot marks the renderer in use \
             and the feature on the canvas.",
        )
        .child(div().flex().flex_col().child(header).children(features).child(cost))
        .footer(footer)
}
