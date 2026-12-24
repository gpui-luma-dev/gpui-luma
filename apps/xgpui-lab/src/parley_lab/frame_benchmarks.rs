//! CPU frame comparisons adapted from text-lab's layout_cost and scrolling_table.
//! Every case gets a fresh test window, caches and the same Parley font configuration.
use super::{application_text_system, workload};
use crate::benchmarks::check_cancel;
use anyhow::{Result, ensure};
use gpui::{
    AnyElement, AvailableSpace, Context, FontFallbacks, Render, ScrollStrategy, SharedString, TestAppContext,
    TestDispatcher, UniformListScrollHandle, VisualTestContext, Window, div, point, prelude::*, px, size, uniform_list,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    ops::Range,
    rc::Rc,
    sync::{Arc, OnceLock, atomic::AtomicBool},
    time::Instant,
};

const WARMUP: usize = 5;
const LAYOUT_FRAMES: usize = 60;
const LABELS: usize = 100;
const PARAGRAPHS: usize = 40;
const CELLS: usize = 40;
const TABLE_FRAMES: usize = 120;
const ROWS: usize = 5000;
const VISIBLE: usize = 24;
const STEP: usize = 8;
const HEIGHT: f32 = 40.;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
enum Path {
    Flat,
    Provider,
    Typeset,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Row {
    pub scenario: &'static str,
    path: Path,
    pub p50_ms: f64,
    pub p90_ms: f64,
    pub p95_ms: f64,
}

impl Row {
    pub(super) fn path(&self) -> &'static str {
        match self.path {
            Path::Flat => "Flat",
            Path::Provider => "Provider",
            Path::Typeset => "Typeset",
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Report {
    backend: &'static str,
    measurement: &'static str,
    profile: &'static str,
    os: &'static str,
    arch: &'static str,
    warmup_frames: usize,
    measured_frames: usize,
    workload: Value,
    pub(super) results: Vec<Row>,
}

impl Report {
    fn new(measured_frames: usize, workload: Value) -> Self {
        Self {
            backend: "Parley",
            measurement: "Headless CPU draw time in milliseconds, nearest-rank percentiles",
            profile: if cfg!(debug_assertions) { "debug" } else { "release" },
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            warmup_frames: WARMUP,
            measured_frames,
            workload,
            results: Vec::new(),
        }
    }
}

// The error handler can be called from the backend, outside the drawing closure.
// Reject the entire case if shaping failed rather than timing a fallback.
fn measure(
    path: Path,
    scenario: &'static str,
    frames: usize,
    cancel: &AtomicBool,
    setup: impl FnOnce(&mut TestAppContext) -> &mut VisualTestContext,
    mut draw: impl FnMut(&mut VisualTestContext, usize) -> Result<f64>,
) -> Result<Row> {
    check_cancel(cancel)?;
    let backend = application_text_system()?;
    let error = Arc::new(OnceLock::new());
    let rejected = error.clone();
    backend.set_layout_error_handler(Arc::new(move |e| {
        rejected.get_or_init(|| format!("{e:#}"));
    }));
    let mut app = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend.clone());
    app.update(|cx| match path {
        Path::Flat => {}
        Path::Provider => xgpui_parley::install_text_layout(backend, cx),
        Path::Typeset => xgpui_parley::typeset::install(backend, cx),
    });
    let visual = setup(&mut app);
    let mut samples = Vec::with_capacity(frames);
    let result = (0..WARMUP + frames).try_for_each(|frame| -> Result<()> {
        check_cancel(cancel)?;
        let ms = draw(visual, frame)?;
        if let Some(error) = error.get() {
            anyhow::bail!("{scenario} {path:?} frame {frame}: {error}");
        }
        if frame >= WARMUP {
            samples.push(ms);
        }
        Ok(())
    });
    // Release the visual test context and window on errors and cancellation too.
    app.quit();
    result?;
    samples.sort_by(f64::total_cmp);
    let percentile = |p: usize| samples[(frames * p).div_ceil(100) - 1];
    Ok(Row { scenario, path, p50_ms: percentile(50), p90_ms: percentile(90), p95_ms: percentile(95) })
}

#[derive(Clone, Copy)]
enum Layout {
    Cold,
    Warm,
    Reflow,
}

impl Layout {
    fn inputs(self, frame: usize) -> (usize, f32) {
        match self {
            Self::Cold => (frame + 1, 220.),
            Self::Warm => (0, 220.),
            Self::Reflow => (0, if frame.is_multiple_of(2) { 220. } else { 260. }),
        }
    }
}

fn page(salt: usize, width: f32) -> gpui::Div {
    let paragraph = |i: usize| {
        let base = if i.is_multiple_of(2) {
            "Plain GPUI text wraps across lines when it is longer than the width of the box that holds it, like this sentence"
        } else {
            "טקסט רגיל של GPUI עובר לשורה הבאה כשהוא ארוך יותר מרוחב התיבה שמכילה אותו, כמו המשפט הזה בדיוק"
        };
        format!("{base} {i}.{salt}")
    };
    div()
        .flex()
        .flex_col()
        .font_family("IBM Plex Sans")
        .text_size(px(14.))
        .children((0..LABELS).map(|i| {
            let label = if i.is_multiple_of(2) {
                "Settings item"
            } else {
                "פריט הגדרות"
            };
            div().whitespace_nowrap().child(format!("{label} {i} · {salt}"))
        }))
        .children((0..PARAGRAPHS).map(|i| div().w(px(width)).child(paragraph(i))))
        .children((0..CELLS).map(|i| div().w(px(140.)).truncate().child(paragraph(i))))
}

// Creating a TestAppContext installs a thread-local foreground profiler journal.
// Installing one midway through a GPUI dispatch task leaves its end-turn unmatched.
// Keep test windows on their own thread, including when invoked from the CLI suite.
fn isolated(cancel: &AtomicBool, run: fn(&AtomicBool) -> Result<Report>) -> Result<Report> {
    check_cancel(cancel)?;
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("parley-frame-benchmark".into())
            .spawn_scoped(scope, || run(cancel))?
            .join()
            .map_err(|_| anyhow::anyhow!("Parley frame benchmark worker panicked"))?
    })
}

pub(crate) fn layout_cost(cancel: &AtomicBool) -> Result<Report> {
    isolated(cancel, measure_layout)
}

fn measure_layout(cancel: &AtomicBool) -> Result<Report> {
    let mut report = Report::new(
        LAYOUT_FRAMES,
        json!({
            "name": "layout-cost", "labels": LABELS, "paragraphs": PARAGRAPHS, "truncated_cells": CELLS,
            "width_px": 220, "reflow_width_px": 260
        }),
    );
    for (scenario, layout) in [("Cold", Layout::Cold), ("Warm", Layout::Warm), ("Reflow", Layout::Reflow)] {
        for path in [Path::Flat, Path::Provider] {
            report.results.push(measure(
                path,
                scenario,
                LAYOUT_FRAMES,
                cancel,
                TestAppContext::add_empty_window,
                |visual, frame| {
                    let (salt, width) = layout.inputs(frame);
                    let start = Instant::now();
                    visual.draw(
                        point(px(0.), px(0.)),
                        size(AvailableSpace::Definite(px(1200.)), AvailableSpace::MinContent),
                        |_, _| page(salt, width),
                    );
                    Ok(start.elapsed().as_secs_f64() * 1000.)
                },
            )?);
        }
    }
    Ok(report)
}

struct Table {
    rows: Rc<[[SharedString; 3]]>,
    path: Path,
    scroll: UniformListScrollHandle,
    visible: Rc<std::cell::Cell<Range<usize>>>,
}

impl Render for Table {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut font = gpui::font("IBM Plex Sans");
        font.fallbacks = Some(FontFallbacks::from_fonts(vec!["Noto Sans Hebrew".into(), "Noto Sans Arabic".into()]));
        let rows = self.rows.clone();
        let visible = self.visible.clone();
        let path = self.path;
        let cell = move |text: &SharedString| -> AnyElement {
            match path {
                Path::Flat | Path::Provider => text.clone().into_any_element(),
                Path::Typeset => xgpui_parley::typeset(text.clone()).into_any_element(),
            }
        };
        div().font(font).text_size(px(14.)).line_height(px(18.)).child(
            uniform_list("table", rows.len(), move |range, _, _| {
                visible.set(range.clone());
                range
                    .map(|i| {
                        let [id, description, summary] = &rows[i];
                        div()
                            .flex()
                            .h(px(HEIGHT))
                            .overflow_hidden()
                            .child(div().w(px(100.)).flex_none().whitespace_nowrap().child(cell(id)))
                            .child(div().w(px(220.)).flex_none().child(cell(description)))
                            .child(div().w(px(160.)).flex_none().truncate().child(cell(summary)))
                    })
                    .collect()
            })
            .track_scroll(&self.scroll)
            .w(px(480.))
            .h(px(HEIGHT * VISIBLE as f32)),
        )
    }
}

pub(crate) fn scrolling_table(cancel: &AtomicBool) -> Result<Report> {
    isolated(cancel, measure_table)
}

fn measure_table(cancel: &AtomicBool) -> Result<Report> {
    // Build the multilingual data once, outside timing. All three windows share the same strings.
    let rows: Rc<[[SharedString; 3]]> = workload::corpus(ROWS)
        .into_iter()
        .enumerate()
        .map(|(i, summary)| {
            let description = [
                "Revenue report for the northern region",
                "דוח הכנסות לאזור הצפון",
                "تقرير الإيرادات للمنطقة الشمالية",
            ][i % 3];
            [format!("ID {i:05}").into(), format!("{description} · {i}").into(), summary]
        })
        .collect();
    let mut report = Report::new(
        TABLE_FRAMES,
        json!({
            "name": "scrolling-table", "rows": ROWS, "visible_rows": VISIBLE, "step_rows": STEP, "row_height_px": HEIGHT
        }),
    );
    for path in [Path::Flat, Path::Provider, Path::Typeset] {
        let scroll = UniformListScrollHandle::new();
        let visible = Rc::new(std::cell::Cell::new(0..0));
        report.results.push(measure(
            path,
            "Scrolling",
            TABLE_FRAMES,
            cancel,
            |app| {
                app.add_window_view(|_, _| Table {
                    rows: rows.clone(),
                    path,
                    scroll: scroll.clone(),
                    visible: visible.clone(),
                })
                .1
            },
            |visual, frame| {
                let first = frame * STEP;
                scroll.scroll_to_item_strict(first, ScrollStrategy::Top);
                let ms = visual.update(|window, cx| {
                    window.refresh();
                    let start = Instant::now();
                    window.draw(cx).clear(cx);
                    start.elapsed().as_secs_f64() * 1000.
                });
                let actual = visible.take();
                ensure!(
                    actual == (first..first + VISIBLE),
                    "{path:?} frame {frame}: expected {VISIBLE} rows at {first}, got {actual:?}"
                );
                Ok(ms)
            },
        )?);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn a_profiled_worker_can_finish_its_task_after_benchmarking() {
        // Reproduce the GPUI dispatcher on a fresh worker without a foreground journal.
        std::thread::spawn(|| {
            let task = gpui::profiler::TaskTiming::placeholder();
            gpui::profiler::update_running_task(task.spawned, task.location);
            scrolling_table(&AtomicBool::new(false)).unwrap();
            gpui::profiler::save_task_timing();
        })
        .join()
        .unwrap();
    }

    #[::core::prelude::v1::test]
    fn frame_inputs_and_statistics_exclude_warmup() {
        for (frame, width) in [(0, 220.), (1, 260.), (2, 220.)] {
            assert_eq!(Layout::Cold.inputs(frame), (frame + 1, 220.));
            assert_eq!(Layout::Warm.inputs(frame), (0, 220.));
            assert_eq!(Layout::Reflow.inputs(frame), (0, width));
        }
        let cancel = AtomicBool::new(false);
        let result =
            measure(Path::Flat, "Test", 100, &cancel, TestAppContext::add_empty_window, |_, i| Ok((105 - i) as f64))
                .unwrap();
        assert_eq!((result.p50_ms, result.p90_ms, result.p95_ms), (50., 90., 95.));
        let cancelled = AtomicBool::new(true);
        assert!(layout_cost(&cancelled).is_err());
        assert!(scrolling_table(&cancelled).is_err());
    }
}
