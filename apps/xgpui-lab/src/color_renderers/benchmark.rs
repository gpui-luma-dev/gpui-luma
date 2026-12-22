//! Draw real SDK fields in isolation. Timings include synchronous raster generation,
//! and keep the platform's render + pixel readback separate from CPU frame preparation.
use super::*;
use crate::screen::{TextRole, panel_surface, text};
use anyhow::{Context as _, ensure};
use gpui::{App, Bounds, Div, Task, WindowBounds, WindowOptions, size};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SIDE: f32 = 192.;
const DRAGS: usize = 24;

#[derive(Clone, Copy)]
struct Frame {
    cpu: f64,
    readback: f64,
}

impl Frame {
    fn total(self) -> f64 {
        self.cpu + self.readback
    }
}

struct Report {
    scale: f32,
    first: Frame,
    cached: Vec<Frame>,
    rebuilt: Frame,
    drag: Vec<Frame>,
}

fn percentile(frames: &[Frame], p: usize, metric: impl Fn(Frame) -> f64) -> f64 {
    let mut times: Vec<_> = frames.iter().copied().map(metric).collect();
    times.sort_by(f64::total_cmp);
    times[(p * times.len()).div_ceil(100) - 1]
}

impl Report {
    fn metrics(&self) -> [f64; 7] {
        [
            self.first.total(),
            percentile(&self.cached, 50, Frame::total),
            self.rebuilt.total(),
            percentile(&self.drag, 50, Frame::total),
            percentile(&self.drag, 95, Frame::total),
            percentile(&self.drag, 50, |f| f.cpu),
            percentile(&self.drag, 50, |f| f.readback),
        ]
    }
}

// Mount only after opening the window so the first draw is part of the measurement.
struct Stage(Option<Entity<ColorFieldState>>);

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(SIDE)).children(self.0.clone())
    }
}

fn measure(
    model: Model,
    renderer: usize,
    space: Space,
    shader: Option<&FieldShader>,
    cx: &mut App,
) -> anyhow::Result<Report> {
    let failed = Arc::new(AtomicBool::new(false));
    ensure!(renderer != 2 || shader.is_some(), "Shader unavailable");
    let watch = |paint: ColorFieldBackgroundPainter| -> ColorFieldBackgroundPainter {
        let error = failed.clone();
        Arc::new(move |bounds, hsv, window, cx| {
            paint(bounds, hsv, window, cx).inspect_err(|_| error.store(true, Ordering::Relaxed))
        })
    };
    let state = FieldDemo::configured(model, model.initial(), renderer, space, shader, watch);
    let field = cx.new(|_| state);
    let bounds = Bounds::centered(None, size(px(SIDE), px(SIDE)), cx);
    let handle = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            show: false,
            focus: false,
            titlebar: None,
            ..Default::default()
        },
        |_, cx| cx.new(|_| Stage(None)),
    )?;
    let result = cx.update_window(handle.into(), |root, window, cx| -> anyhow::Result<Report> {
        // Negotiate the same output for all three columns before timing the first field draw.
        let mode = match space {
            Space::Srgb => gpui::WindowColorMode::Default,
            Space::P3 => gpui::WindowColorMode::WideGamutSdr,
        };
        window.set_color_mode(mode)?;
        window.refresh();
        window.draw(cx).clear(cx);
        ensure!(window.color_status().effective() == mode, "Requested benchmark output is unavailable");
        let stage = root.downcast::<Stage>().ok().context("Missing field benchmark stage")?;
        stage.update(cx, |stage, cx| {
            stage.0 = Some(field.clone());
            cx.notify();
        });
        let mut frame = |rebuild: bool, next: Option<Hsv>| -> anyhow::Result<Frame> {
            let start = Instant::now();
            field.update(cx, |state, cx| {
                if rebuild {
                    state.set_model(model.sdk(), cx);
                    // The P3 texture cache belongs to the Lab painter, outside the SDK state.
                    if renderer == 1 && space == Space::P3 {
                        state.set_background_painter(Some(watch(p3::raster(model))), cx);
                    }
                }
                if let Some(hsv) = next {
                    state.set_hsv(hsv, cx);
                }
                // Include image generation in CPU time and avoid timing a blank first frame.
                if rebuild || state.bounds.size.width == px(0.) {
                    state.prewarm_raster_cache_square_in_place(SIDE);
                }
                cx.notify();
            });
            window.refresh();
            window.draw(cx).clear(cx);
            let cpu = start.elapsed().as_secs_f64() * 1000.;
            ensure!(!failed.load(Ordering::Relaxed), "Field painting fell back to sRGB vector");
            let start = Instant::now();
            match space {
                Space::Srgb => ensure!(!window.render_to_image()?.is_empty(), "Empty readback"),
                Space::P3 => ensure!(!window.render_to_linear_p3()?.pixels.is_empty(), "Empty P3 readback"),
            }
            let readback = start.elapsed().as_secs_f64() * 1000.;
            Ok(Frame { cpu, readback })
        };
        let first = frame(false, None)?;
        let cached = (0..5).map(|_| frame(false, None)).collect::<anyhow::Result<_>>()?;
        let rebuilt = frame(true, None)?;
        let sdk = model.sdk();
        let mut drag = Vec::with_capacity(DRAGS);
        for i in 0..DRAGS {
            // The same path stays inside every domain, including the upright triangle.
            let t = i as f32 / (DRAGS - 1) as f32;
            let mut hsv = model.initial();
            sdk.apply_uv(&mut hsv, (0.30 + t * 0.4, 0.55 + 0.15 * (t * std::f32::consts::TAU).sin()));
            drag.push(frame(false, Some(hsv))?);
        }
        Ok(Report { scale: window.scale_factor(), first, cached, rebuilt, drag })
    });
    cx.update_window(handle.into(), |_, window, _| window.remove_window())?;
    result?
}

type Results = [Option<Result<Report, String>>; 3];

pub(super) struct Benchmarks {
    buttons: [Entity<Button>; 3],
    reports: [[Results; Model::ALL.len()]; 2],
    running: Option<Task<()>>,
    progress: String,
}

impl Benchmarks {
    pub fn new(look: &Look, cx: &mut Context<FieldDemo>) -> Self {
        let buttons = ["Run benchmark", "Run all", "Cancel"].map(|label| {
            radix::Button::new(format!("field-benchmark-{label}"))
                .look(look)
                .outline()
                .lab_label(label)
                .on_activate(cx, move |page, cx| {
                    if label == "Cancel" {
                        page.benchmarks.cancel(cx);
                    } else {
                        page.benchmarks.start(page.model, page.space, label == "Run all", cx);
                    }
                })
                .spawn(cx)
        });
        Self { buttons, reports: Default::default(), running: None, progress: String::new() }
    }

    fn start(&mut self, current: Model, space: Space, all: bool, cx: &mut Context<FieldDemo>) {
        if self.running.is_some() {
            return;
        }
        let models = if all { Model::ALL.to_vec() } else { vec![current] };
        for model in &models {
            self.reports[space as usize][*model as usize] = Default::default();
        }
        self.progress = "Preparing benchmark…".into();
        self.running = Some(cx.spawn(async move |this, cx| {
            let count = models.len() * RENDERERS.len();
            for (index, model) in models.into_iter().enumerate() {
                for (renderer, name) in RENDERERS.iter().enumerate() {
                    if this
                        .update(cx, |page, cx| {
                            page.benchmarks.progress =
                                format!("{} / {count} · {} · {name}", index * 3 + renderer + 1, model.label());
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                    // Give navigation and cancellation a turn between isolated runs.
                    cx.background_executor().timer(Duration::from_millis(20)).await;
                    if this
                        .update(cx, |page, cx| {
                            let result = measure(model, renderer, space, page.shader.as_ref().ok(), cx);
                            page.benchmarks.reports[space as usize][model as usize][renderer] =
                                Some(result.map_err(|e| format!("{e:#}")));
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
            let _ = this.update(cx, |page, cx| {
                page.benchmarks.running = None;
                let completed =
                    page.benchmarks.reports[space as usize].iter().flatten().flatten().filter(|r| r.is_ok()).count();
                page.benchmarks.progress = if all && completed < count {
                    format!("{completed} / {count} · Some measurements failed. Select a model for details.")
                } else if all {
                    "Run complete. Select a model to see its results.".into()
                } else {
                    String::new()
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn change_space(&mut self, cx: &mut Context<FieldDemo>) {
        self.cancel(cx);
        self.progress.clear();
    }

    pub fn cancel(&mut self, cx: &mut Context<FieldDemo>) {
        if self.running.take().is_some() {
            self.progress = "Benchmark cancelled".into();
            cx.notify();
        }
    }

    pub fn panel(&self, model: Model, space: Space, look: &Look) -> Div {
        let results = &self.reports[space as usize][model as usize];
        let mut heading = crate::screen::control_row()
            .child(text(look, TextRole::Name, "Field benchmark"))
            .child(div().flex_1());
        if self.running.is_some() {
            heading = heading.child(self.buttons[2].clone());
        } else {
            heading = heading.children(self.buttons[..2].iter().cloned());
        }
        let mut panel = panel_surface(look).child(heading);
        if !self.progress.is_empty() {
            panel = panel.child(text(look, TextRole::Caption, self.progress.clone()));
        }
        if results.iter().any(Option::is_some) {
            let row = |label: &str, values: [String; 3], role| {
                div()
                    .flex()
                    .gap_2()
                    .child(text(look, TextRole::Detail, label.to_owned()).flex_1())
                    .children(values.map(|v| text(look, role, v).flex_1().text_right()))
            };
            panel = panel.child(row("Milliseconds", space.headings().map(str::to_owned), TextRole::Label));
            let metrics =
                results.each_ref().map(|report| report.as_ref().and_then(|r| r.as_ref().ok()).map(Report::metrics));
            for (i, label) in [
                "First draw",
                "Cached redraw · median",
                "Rebuild",
                "Drag · median",
                "Drag · p95",
                "Drag CPU · median",
                "Drag render + readback · median",
            ]
            .iter()
            .enumerate()
            {
                panel = panel.child(row(
                    label,
                    metrics.map(|m| m.map_or_else(|| "—".into(), |v| format!("{:.3}", v[i]))),
                    TextRole::Value,
                ));
            }
            for (name, result) in RENDERERS.iter().zip(results) {
                if let Some(Err(error)) = result {
                    panel = panel.child(text(look, TextRole::Caption, format!("{name} · {error}")));
                }
            }
            if let Some(report) = results.iter().flatten().find_map(|r| r.as_ref().ok()) {
                let output = match space {
                    Space::Srgb => "sRGB · RGBA8",
                    Space::P3 => "Display P3 · RGBA16F",
                };
                let profile = if cfg!(debug_assertions) { "Debug" } else { "Release" };
                panel = panel.child(text(
                    look,
                    TextRole::Caption,
                    format!("{} · {SIDE} × {SIDE} · {}× · {output} · {profile}", model.label(), report.scale),
                ));
            }
        }
        panel.child(text(
            look,
            TextRole::Caption,
            "Totals include CPU preparation and render with pixel readback. Drag uses 24 simulated thumb positions.",
        ))
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[test]
    fn drag_percentiles_use_whole_frames_and_separate_components() {
        let frames = (1..=24).rev().map(|i| Frame { cpu: i as f64, readback: 25. - i as f64 }).collect::<Vec<_>>();
        assert_eq!(percentile(&frames, 50, |f| f.cpu), 12.);
        assert_eq!(percentile(&frames, 95, |f| f.readback), 23.);
        assert_eq!(percentile(&frames, 95, Frame::total), 25.);
    }

    #[test]
    fn failed_readback_closes_stage_and_leaving_cancels_the_queue() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|_, cx| FieldDemo::new(crate::theme::default_look(), cx));
        cx.run_until_parked();
        let before = cx.update(|_, cx| cx.windows().len());
        page.update(cx, |demo, cx| {
            // GPUI's test platform has no native readback.
            for renderer in 0..3 {
                assert!(measure(Model::HueValue, renderer, demo.space, demo.shader.as_ref().ok(), cx).is_err());
            }
            demo.benchmarks.start(demo.model, demo.space, true, cx);
            demo.leave(cx);
            assert!(demo.benchmarks.running.is_none());
            assert_eq!(demo.hsv(), demo.model.initial());
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(cx.windows().len(), before));
    }
}
