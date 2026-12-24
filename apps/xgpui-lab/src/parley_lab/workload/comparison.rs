//! In-memory measurements for the embedded Scrolling screen. The native 600-frame
//! workload uses its own live window and never mounts these controls.
use super::ScrollLab;
use crate::{
    language::{display, ui},
    parley_lab::frame_benchmarks::{Report, Row, layout_cost, scrolling_table},
    screen::{LabScreen, PanelShell, TextRole, horizontal_scroll, text},
};
use gpui::{Context, Entity, div, prelude::*, px};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use xgpui_luma::controls::{button::Button, table::Table};
use xgpui_luma_look_radix as radix;

pub(super) struct Comparison {
    run: Entity<Button>,
    export: Entity<Button>,
    table: Table<Row>,
    reports: Option<[Report; 2]>,
    cancel: Option<Arc<AtomicBool>>,
    status: String,
}

const RUN: &str = "Compare CPU frames";

impl Comparison {
    pub(super) fn new(look: &radix::Look, cx: &mut Context<ScrollLab>) -> Self {
        let run = radix::Button::new("parley-compare-frames")
            .look(look)
            .outline()
            .on_activate(cx, ScrollLab::compare_frames)
            .spawn(cx);
        run.update(cx, |button, cx| button.set_label(ui(RUN), cx));
        let export = radix::Button::new("parley-export-frames")
            .look(look)
            .outline()
            .enabled(false)
            .on_activate(cx, ScrollLab::export_frames)
            .spawn(cx);
        export.update(cx, |button, cx| button.set_label(ui("Export JSON…"), cx));
        let number = |value: f64| div().w_full().flex().justify_end().child(format!("{value:.3}"));
        let table = radix::table_builder::<Row>(look, "parley-frame-times")
            .visible_rows(9)
            .visible_row_height(34_f32)
            .grid_columns()
            .column_fill(ui("Scenario"), |row| div().child(display(row.scenario)))
            .column_fixed(ui("Path"), 124., |row| div().child(display(row.path())))
            .column_fixed("p50 ms", 102., move |row| number(row.p50_ms))
            .column_fixed("p90 ms", 102., move |row| number(row.p90_ms))
            .column_fixed("p95 ms", 102., move |row| number(row.p95_ms))
            .finish()
            .spawn(cx);
        Self { run, export, table, reports: None, cancel: None, status: "Ready to run".into() }
    }

    pub(super) fn cancel(&self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn screen(&self, page: LabScreen, look: &radix::Look) -> LabScreen {
        let profile = if cfg!(debug_assertions) {
            "Debug build"
        } else {
            "Release build"
        };
        let mut panel = PanelShell::new("Parley CPU frame times")
            .subtitle(format!("{} · {} · {} · {}", self.status, profile, std::env::consts::OS, std::env::consts::ARCH))
            .child(text(look, TextRole::Detail, "Flat uses GPUI lines. Provider lays out plain text with Parley. Typeset uses explicit Parley elements. All paths use the same Parley backend."))
            .child(text(look, TextRole::Detail, "Layout draws 100 labels, 40 paragraphs and 40 truncated cells for 60 frames. Cold changes the text, warm repeats it and reflow alternates 220 and 260 px."))
            .child(text(look, TextRole::Detail, "Scrolling draws 24 of 5,000 rows, advancing 8 rows per frame for 120 frames. Each case skips 5 warm-up frames."));
        if self.reports.is_some() {
            panel = panel.child(horizontal_scroll(
                "parley-frame-results".into(),
                look,
                div()
                    .w_full()
                    .min_w_0()
                    .debug_selector(|| "parley-frame-results".into())
                    .child(div().w_full().min_w(px(570.)).child(self.table.clone())),
            ));
        }
        page.control(self.run.clone()).control(self.export.clone()).section_panel(panel)
    }
}

impl Drop for Comparison {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl ScrollLab {
    fn compare_frames(&mut self, cx: &mut Context<Self>) {
        let Some(comparison) = &mut self.comparison else { return };
        if comparison.cancel.is_some() {
            comparison.cancel();
            comparison.status = "Cancelling…".into();
            cx.notify();
            return;
        }
        self.running = false;
        self.pending_start = false;
        self.controls[0].update(cx, |button, cx| button.set_enabled(false, cx));
        comparison.run.update(cx, |button, cx| button.set_label(ui("Cancel"), cx));
        comparison.export.update(cx, |button, cx| button.set_enabled(false, cx));
        comparison.status = "Running".into();
        comparison.reports = None;
        let cancel = Arc::new(AtomicBool::new(false));
        comparison.cancel = Some(cancel.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { anyhow::Ok([layout_cost(&cancel)?, scrolling_table(&cancel)?]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(comparison) = &mut this.comparison else { return };
                this.controls[0].update(cx, |button, cx| button.set_enabled(true, cx));
                comparison.run.update(cx, |button, cx| button.set_label(ui(RUN), cx));
                comparison.status = if comparison.cancel.take().is_some_and(|token| token.load(Ordering::Relaxed)) {
                    "Cancelled".into()
                } else {
                    match result {
                        Ok(reports) => {
                            let rows = reports.iter().flat_map(|report| report.results.iter().cloned());
                            if let Err(error) = comparison.table.update(cx, |table, cx| table.set_items(rows, cx)) {
                                comparison.status = format!("Failed: {error}");
                                cx.notify();
                                return;
                            }
                            comparison.export.update(cx, |button, cx| button.set_enabled(true, cx));
                            comparison.reports = Some(reports);
                            "Finished".into()
                        }
                        Err(error) => format!("Failed: {error:#}"),
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn export_frames(&mut self, cx: &mut Context<Self>) {
        let Some(comparison) = &mut self.comparison else { return };
        let Some(reports) = &comparison.reports else { return };
        let bytes = serde_json::to_vec_pretty(reports);
        let directory = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let path = cx.prompt_for_new_path(&directory, Some("parley-frames.json"));
        for button in [&comparison.run, &comparison.export] {
            button.update(cx, |button, cx| button.set_enabled(false, cx));
        }
        cx.spawn(async move |this, cx| {
            let result: anyhow::Result<bool> = async {
                let Some(path) = path.await?? else { return Ok(false) };
                cx.background_spawn(async move { std::fs::write(path, bytes?) }).await?;
                Ok(true)
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                let Some(comparison) = &mut this.comparison else { return };
                for button in [&comparison.run, &comparison.export] {
                    button.update(cx, |button, cx| button.set_enabled(true, cx));
                }
                match result {
                    Ok(true) => comparison.status = "JSON exported".into(),
                    Ok(false) => {}
                    Err(error) => comparison.status = format!("Export failed: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{TestAppContext, size};
    use xgpui_luma::controls::button::ButtonEvent;

    #[::core::prelude::v1::test]
    fn comparison_cancels_on_leave_and_exports_only_when_requested() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|_, cx| {
            let mut page = ScrollLab::new("test".into(), super::super::corpus(50), gpui::font("System UI"), 0, false);
            page.init_controls(crate::theme::default_look(), cx);
            page.embed(cx);
            page
        });
        let (run, export) = cx.update(|_, cx| {
            let comparison = page.read(cx).comparison.as_ref().unwrap();
            (comparison.run.clone(), comparison.export.clone())
        });
        page.update(cx, |page, cx| {
            page.compare_frames(cx);
            page.suspend();
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(page.read(cx).comparison.as_ref().unwrap().status, "Cancelled");
            assert!(!export.read(cx).is_enabled());
        });
        run.update(cx, |_, cx| cx.emit(ButtonEvent::Activate));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let comparison = page.read(cx).comparison.as_ref().unwrap();
            assert_eq!(comparison.status, "Finished");
            let rows = comparison.table.read(cx).items();
            assert_eq!(rows.len(), 9);
            assert!(rows.iter().all(|row| row.p50_ms <= row.p90_ms && row.p90_ms <= row.p95_ms));
            assert!(export.read(cx).is_enabled());
        });
        assert!(!cx.did_prompt_for_new_path());
        cx.simulate_resize(size(px(720.), px(2000.)));
        cx.simulate_scale_factor_change(2.);
        cx.run_until_parked();
        assert!(cx.debug_bounds("parley-frame-results").is_some());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timings.json");
        export.update(cx, |_, cx| cx.emit(ButtonEvent::Activate));
        cx.run_until_parked();
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.run_until_parked();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(json[0]["measured_frames"], 60);
        assert_eq!(json[1]["measured_frames"], 120);
        assert_eq!(json[1]["workload"]["rows"], 5000);
        assert_eq!(json[1]["workload"]["visible_rows"], 24);
        assert_eq!(json[1]["workload"]["step_rows"], 8);
        assert_eq!(json[1]["results"][2]["path"], "Typeset");
    }
}
