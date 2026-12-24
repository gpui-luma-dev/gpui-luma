//! Continuous corners, adapted from xgpui paint-lab/src/corners.rs.
use super::palette as colors;
use crate::{
    language::LabLabel as _,
    mini_app::{MiniApp, Presentation},
    screen::{ComparePane, Hero, LabScreen, Number, PanelShell, ParametersPanel, TextRole, properties, text},
};
use gpui::{prelude::*, *};
use std::{sync::Arc, time::Duration};
use xgpui_curve::{
    geom::{self, Affine, Rect},
    gpui_paint,
    shape::Squircle,
};
use xgpui_luma::{
    controls::{button::Button, switch::Switch},
    infra::ElementExt,
};
use xgpui_luma_look_radix::{self as radix, Look};
use xgpui_media::{LoadStatus, MediaImage, MediaLoader, UploadStatus};
use xgpui_shader::{BackdropBlur, Brush, BrushStop, painted};

const HEIGHT: f32 = 260.;
const DEFAULTS: [f32; 3] = [64., 0.6, 3.];
const TOGGLES: [(&str, bool); 3] = [("Outline and curvature", true), ("Mixed radii", false), ("Dashes", false)];

pub(super) struct CornersPane {
    look: Arc<Look>,
    brush: Brush,
    values: [f32; 3],
    numbers: [Number; 3],
    switches: [Switch; 3],
    reset: Entity<Button>,
    photo: Option<anyhow::Result<Arc<MediaImage>>>,
    loading: Option<Task<()>>,
}

impl CornersPane {
    pub(super) fn new(look: Arc<Look>, cx: &mut Context<Self>) -> Self {
        let specs = [("Radius (px)", 160., 1.), ("Corner smoothing", 1., 0.01), ("Border (px)", 24., 1.)];
        let numbers = std::array::from_fn(|index| {
            let (label, max, step) = specs[index];
            let id = format!("corners-{index}");
            let slider = radix::Slider::new(id.clone())
                .look(&look)
                .range(0.0..max)
                .step(step)
                .value(DEFAULTS[index])
                .on_value_changed(cx, move |this: &mut Self, _, value, cx| {
                    this.values[index] = value;
                    cx.notify();
                })
                .spawn(cx);
            Number::attach(
                &id,
                label,
                (0., max, step),
                DEFAULTS[index],
                slider,
                &look,
                cx,
                move |this: &mut Self, value, _| {
                    this.values[index] = value;
                    value
                },
            )
        });
        let switches = std::array::from_fn(|index| {
            let (label, on) = TOGGLES[index];
            radix::Switch::new(format!("corners-switch-{index}"))
                .look(&look)
                .lab_label(label)
                .checked(on)
                .on_value_changed(cx, |_, _, cx| cx.notify())
                .spawn(cx)
        });
        let reset = radix::Button::new("corners-reset")
            .look(&look)
            .outline()
            .lab_label("Reset")
            .on_activate(cx, |this: &mut Self, cx| {
                this.values = DEFAULTS;
                for (number, value) in this.numbers.iter().zip(DEFAULTS) {
                    number.sync(value, cx);
                }
                for (switch, (_, on)) in this.switches.iter().zip(TOGGLES) {
                    switch.update(cx, |control, cx| control.set_data(on, cx));
                }
                cx.notify();
            })
            .spawn(cx);
        let stops = colors::CORNER_STOPS.map(|(offset, color)| BrushStop::new(offset, color));
        let brush = Brush::linear(145., stops.into()).expect("ordered corner brush stops");
        Self { look, brush, values: DEFAULTS, numbers, switches, reset, photo: None, loading: None }
    }

    fn sample(&self, smoothing: f32, [overlay, mixed, dashed]: [bool; 3], id: &'static str) -> Div {
        let [radius, _, width] = self.values;
        let radii = if mixed {
            [radius, 0., radius, radius * 0.35]
        } else {
            [radius; 4]
        };
        let [tl, tr, br, bl] = radii.map(px);
        let mut card = painted()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded_tl(tl)
            .rounded_tr(tr)
            .rounded_br(br)
            .rounded_bl(bl)
            .corner_smoothing(smoothing)
            .bg_brush(self.brush.clone())
            .border(px(width))
            .border_color(rgba(colors::CORNER_BORDER))
            .shadow(vec![
                BoxShadow::new(px(0.), px(12.), rgba(colors::CORNER_SHADOW).into()).blur_radius(px(14.)),
                BoxShadow::new(px(0.), px(-6.), rgba(colors::CORNER_INSET).into()).blur_radius(px(12.)).inset(),
            ]);
        if dashed {
            card = card.border_dashed();
        }
        let sample = div()
            .relative()
            .w(px(308.))
            .h(px(HEIGHT))
            .flex_shrink_0()
            .debug_selector(move || id.into())
            .child(
                card.child(
                    div()
                        .text_size(px(42.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(white())
                        .child(format!("{smoothing:.2}")),
                ),
            )
            .when(overlay, |view| {
                view.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            draw_reference(bounds, radii, smoothing, window);
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
            });
        div().flex().justify_center().py(px(30.)).rounded_md().bg(rgb(colors::CORNER_STAGE)).child(sample)
    }

    fn samples(&self) -> Div {
        let [radius, smoothing, _] = self.values;
        let tile = || painted().w(px(168.)).h(px(112.)).rounded(px(radius * 0.55)).corner_smoothing(smoothing);
        let photo = match &self.photo {
            Some(Ok(image)) if !matches!(image.upload_status(), UploadStatus::Failed(_)) => {
                let pending = image.upload_status() != UploadStatus::Ready;
                div().relative().child(tile().bg_paint(image.clone())).on_prepaint(move |bounds, window, _| {
                    // Offscreen images may stay idle until their first visible paint.
                    if pending && bounds.intersects(&window.content_mask().bounds) {
                        window.request_animation_frame();
                    }
                })
            }
            _ => div()
                .w(px(168.))
                .h(px(112.))
                .flex()
                .items_center()
                .justify_center()
                .child(crate::language::display(if self.photo.is_none() { "Loading" } else { "Failed" })),
        };
        let mut stripes = div().relative().w(px(168.)).h(px(112.)).flex();
        for i in 0..21 {
            stripes = stripes.child(div().w(px(8.)).h_full().bg(rgb(colors::gallery::BACKDROP_STRIPES[0][i % 2])));
        }
        let frost = stripes.child(
            painted()
                .absolute()
                .inset(px(8.))
                .rounded(px(radius * 0.55))
                .corner_smoothing(smoothing)
                .backdrop_blur(BackdropBlur::new(px(10.)).expect("bounded blur"))
                .bg(rgba(colors::gallery::FROST_FILL))
                .border_2()
                .border_color(rgba(colors::gallery::FROST_BORDER)),
        );
        let tiles = [
            ("Solid fill", tile().bg(rgb(colors::CORNER_FILL)).into_any_element()),
            (
                "Unequal borders",
                tile().border_2().border_b_8().border_color(rgb(colors::CORNER_UNEQUAL)).into_any_element(),
            ),
            (
                "Dashed border",
                tile().border_2().border_dashed().border_color(rgb(colors::CORNER_DASHES)).into_any_element(),
            ),
            ("Masked photo", photo.into_any_element()),
            ("Backdrop blur", frost.into_any_element()),
        ];
        div().flex().flex_wrap().justify_center().gap_4().children(tiles.into_iter().map(|(name, visual)| {
            div().flex().flex_col().items_center().gap_2().child(visual).child(text(
                &self.look,
                TextRole::Caption,
                name,
            ))
        }))
    }
}

// A 260 px short edge leaves 130 px per corner. Smoothing gives way before the radius does.
fn corner_metrics(radius: f32, smoothing: f32) -> (f32, f32) {
    let reach = (radius * (1. + smoothing)).min(HEIGHT * 0.5);
    let effective = if radius == 0. {
        0.
    } else {
        (reach / radius - 1.).max(0.)
    };
    (reach, effective)
}

fn draw_reference(bounds: Bounds<Pixels>, radii: [f32; 4], smoothing: f32, window: &mut Window) {
    let f = |p: Pixels| f32::from(p) as f64;
    let rect = Rect::new(f(bounds.left()), f(bounds.top()), f(bounds.right()), f(bounds.bottom()));

    let path = Squircle::with_radii(rect, radii.map(f64::from), smoothing.into())
        .expect("finite card geometry")
        .to_path(0.0001);
    let mut comb = PathBuilder::stroke(px(0.8));
    let pt = |p: geom::Point| point(px(p.x as f32), px(p.y as f32));
    for seg in path.segments() {
        let steps = (seg.eval(0.).distance(seg.eval(1.)) / 4.).ceil() as usize;
        for i in 0..steps {
            let t = i as f64 / steps as f64;
            let Some(tangent) = geom::tangent(seg, t) else {
                continue;
            };
            let len = (geom::curvature(seg, t).abs() * f64::from(radii[0]) * 14.).min(24.);
            if len < 0.1 {
                continue;
            }
            let p = seg.eval(t);
            comb.move_to(pt(p));
            comb.line_to(pt(p + geom::Vec2::new(tangent.y, -tangent.x) * len));
        }
    }
    if let Ok(lines) = comb.build() {
        window.paint_path(lines, rgba(colors::CORNER_COMB));
    }
    if let Some(edge) = gpui_paint::stroke_path(&path, Affine::IDENTITY, 1.) {
        window.paint_path(edge, rgb(colors::CORNER_OUTLINE));
    }
}

// MediaLoader accepts a path. Keep the bundled photo available until its worker finishes decoding.
fn start_photo() -> anyhow::Result<(tempfile::NamedTempFile, xgpui_media::ImageJob)> {
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), include_bytes!("../../assets/colorimetry/photos/Italy-sRGB.jpg"))?;
    let job = MediaLoader::default().load(file.path())?;
    Ok((file, job))
}

async fn load_photo(cx: &mut AsyncApp) -> anyhow::Result<Arc<MediaImage>> {
    let (_file, mut job) = cx.background_spawn(async { start_photo() }).await?;
    loop {
        match job.status() {
            LoadStatus::Loading => cx.background_executor().timer(Duration::from_millis(16)).await,
            LoadStatus::Ready => return job.try_take().map(Arc::new).ok_or_else(|| anyhow::anyhow!("Missing photo")),
            LoadStatus::Cancelled => anyhow::bail!("Photo load cancelled"),
            LoadStatus::Failed(error) => anyhow::bail!(error),
        }
    }
}

impl MiniApp for CornersPane {
    fn enter(&mut self, _: &'static str, cx: &mut Context<Self>) {
        if self.photo.is_none() && self.loading.is_none() {
            self.loading = Some(cx.spawn(async move |this, cx| {
                let result = load_photo(cx).await;
                let _ = this.update(cx, |this, cx| {
                    this.photo = Some(result);
                    cx.notify();
                });
            }));
        }
    }

    fn leave(&mut self, _: &mut Context<Self>) {
        self.loading = None;
    }

    fn presentation(&self, _: &App) -> Presentation {
        // The backdrop sample captures the frame.
        Presentation::SDR
    }

    fn ready_for_capture(&self, _: &App) -> bool {
        match &self.photo {
            None => false,
            Some(Err(_)) => true,
            Some(Ok(image)) => {
                matches!(image.upload_status(), UploadStatus::Idle | UploadStatus::Ready | UploadStatus::Failed(_))
            }
        }
    }
}

impl Render for CornersPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for (number, value) in self.numbers.iter().zip(self.values) {
            number.observe(value, cx);
        }
        let options = self.switches.each_ref().map(|switch| *switch.read(cx).data());
        let [radius, smoothing, _] = self.values;
        let (reach, effective) = corner_metrics(radius, smoothing);
        let mut screen = LabScreen::new("shader-corners", self.look.clone())
            .crumb("xgpui-shader", "Continuous Corners")
            .title("Continuous Corners")
            .lede("Adjust smoothing to see how a straight edge meets a rounded corner. At zero, both cards match.")
            .hero(Hero::compare(
                ComparePane::new("Circular", self.sample(0., options, "corners-circular")),
                ComparePane::new("Continuous", self.sample(smoothing, options, "corners-continuous")),
            ))
            .caption("The amber outline follows the CPU reference. Longer ticks indicate greater curvature.");
        for switch in &self.switches {
            screen = screen.control(switch.clone());
        }
        screen.action(self.reset.clone())
            .panels(ParametersPanel::new("Geometry").params(self.numbers.iter().map(Number::param)),
                PanelShell::new("Top left").child(properties(&self.look, [
                    ("Edge reach", format!("{reach:.1} px")),
                    ("Effective smoothing", format!("{effective:.2}")),
                    ("Half-edge limit", format!("{:.0} px", HEIGHT * 0.5)),
                ])))
            .section_panel(PanelShell::new("Surface samples").child(self.samples()))
            .note("The samples use 55% of the radius. Backdrop blur always uses circular corners, even at full smoothing.")
            .credits("Adapted from xgpui paint-lab. The outline uses xgpui-curve and the surfaces use xgpui-shader.")
    }
}

#[cfg(all(test, feature = "test-support"))]
mod readback;

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use xgpui_luma::{
        controls::{button::ButtonEvent, switch::SwitchEvent, textfield::TextFieldEvent},
        theme::ThemeMode,
    };

    #[::core::prelude::v1::test]
    fn smoothing_yields_to_the_half_edge_before_radius() {
        for (r, s, reach, effective) in [
            (0., 1., 0., 0.),
            (64., 0., 64., 0.),
            (64., 0.6, 102.4, 0.6),
            (64., 1., 128., 1.),
            (100., 1., 130., 0.3),
            (160., 1., 130., 0.),
        ] {
            let (actual, amount) = corner_metrics(r, s);
            assert!((actual - reach).abs() < 0.001 && (amount - effective).abs() < 0.001, "{r} / {s}");
        }
    }

    #[::core::prelude::v1::test]
    fn corner_comparison_wraps_and_controls_reset_together() {
        for (mode, locale) in [(ThemeMode::Dark, 0), (ThemeMode::Light, 1)] {
            let mut app = TestAppContext::single();
            app.update(|cx| {
                xgpui_luma::init(cx).unwrap();
                crate::language::install_messages(cx).unwrap();
                crate::language::set_language_index(locale, cx);
            });
            let look = crate::theme::default_look();
            look.set_mode(mode);
            let (page, cx) = app.add_window_view(|_, cx| CornersPane::new(look, cx));
            for width in [1280., 720.] {
                cx.simulate_resize(size(px(width), px(2200.)));
                cx.run_until_parked();
                let [a, b] = ["corners-circular", "corners-continuous"].map(|id| cx.debug_bounds(id).unwrap());
                assert_eq!(a.size, size(px(308.), px(HEIGHT)));
                assert_eq!(a.size, b.size);
                assert!(!a.intersects(&b) && b.right() <= px(width));
                assert_eq!(a.top() == b.top(), width == 1280.);
            }
            let (fields, switches, reset) = cx.update(|_, cx| {
                let pane = page.read(cx);
                (pane.numbers.each_ref().map(|n| n.field.clone()), pane.switches.clone(), pane.reset.clone())
            });
            for (field, value) in fields.iter().zip(["108", "1", "23"]) {
                field.update(cx, |field, cx| {
                    field.set_value(value, cx);
                    cx.emit(TextFieldEvent::ValueChanged { value: value.into() });
                });
            }
            for (switch, (_, default)) in switches.iter().zip(TOGGLES) {
                switch.update(cx, |switch, cx| {
                    switch.set_data(!default, cx);
                    cx.emit(SwitchEvent::ValueChanged { on: !default });
                });
            }
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(page.read(cx).values, [108., 1., 23.]));
            reset.update(cx, |_, cx| cx.emit(ButtonEvent::Activate));
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(page.read(cx).values, DEFAULTS);
                for (field, value) in fields.iter().zip(DEFAULTS) {
                    assert_eq!(field.read(cx).value().parse::<f32>().unwrap(), value);
                }
                for (switch, (_, default)) in switches.iter().zip(TOGGLES) {
                    assert_eq!(*switch.read(cx).data(), default);
                }
            });
        }
    }
}
