//! Concept 02, "2D vector & scrubbers": the photo fills a framed canvas with a readout over its corner,
//! and a slim inspector on the right puts paired values on XY pads and single values on scrubbable
//! readouts instead of sliders.
//!
//! Every inspector region is a read-only placeholder that follows the viewport's adjustments; the
//! scrubbers, pads and looks become controls in later steps.
use std::sync::Arc;

use gpui::{
    Bounds, Context, Div, Entity, Hsla, IntoElement, PathBuilder, Pixels, Render, SharedString, Subscription, Window,
    canvas, div, fill, hsla, linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgb, size,
};
use xgpui_luma_look_radix::{Look, ScaleFamily};

use crate::engine::adjust::{Adjustments, TEMPERATURE_RANGE, TINT_RANGE, UNIT_RANGE};
use crate::viewport::Viewport;

/// The inspector's width, as in the mockup.
pub(crate) const INSPECTOR_WIDTH: f32 = 276.0;
/// A pad of the vectors row: half the inspector's inner width, less half the gap.
const PAD_SIZE: f32 = (INSPECTOR_WIDTH - 2.0 * SECTION_INSET - PAD_GAP) / 2.0;
const PAD_GAP: f32 = 8.0;
const SECTION_INSET: f32 = 10.0;
const PUCK: f32 = 12.0;
pub(super) const MONO: &str = "Menlo";
pub(super) const SANS: &str = "System UI";
/// The color-vector puck and the swatch of each film look; fixed hues rather than theme roles.
const AMBER: u32 = 0xf59e0b;
const LOOKS: [(&str, u32); 6] = [
    ("RAW Linear", 0x71717a),
    ("Portra 400", 0xf59e0b),
    ("CineStill 800", 0x38bdf8),
    ("Kodachrome", 0xef4444),
    ("Nordic Slate", 0x64748b),
    ("Tri-X Mono", 0xe4e4e7),
];

/// One scrubbable readout: a short label and how it shows its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scrub {
    Exposure,
    Contrast,
    Vignette,
    Saturation,
}

impl Scrub {
    pub(crate) const ALL: [Scrub; 4] = [Self::Exposure, Self::Contrast, Self::Vignette, Self::Saturation];

    fn id(self) -> &'static str {
        match self {
            Self::Exposure => "photolab-darkroom-exposure",
            Self::Contrast => "photolab-darkroom-contrast",
            Self::Vignette => "photolab-darkroom-vignette",
            Self::Saturation => "photolab-darkroom-saturation",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Exposure => "Exp",
            Self::Contrast => "Cont",
            Self::Vignette => "Vig",
            Self::Saturation => "Sat",
        }
    }

    /// The value as the readout shows it; `None` where the engine has no such adjustment yet.
    pub(crate) fn display(self, adjust: &Adjustments) -> Option<String> {
        match self {
            Self::Exposure => Some(format!("{:+.2}", adjust.exposure)),
            Self::Contrast => Some(format!("{:.0}", adjust.contrast * 100.0)),
            Self::Saturation => Some(format!("{:.0}", adjust.saturation * 100.0)),
            Self::Vignette => None,
        }
    }
}

/// Where `value` sits in `range`, from 0 to 1.
fn fraction(value: f32, (low, high): (f32, f32)) -> f32 {
    ((value - low) / (high - low)).clamp(0.0, 1.0)
}

/// A puck's position on a pad, as fractions of its width and height from the top left.
pub(crate) type PadPoint = (f32, f32);

/// White balance: cool to warm across, and magenta (positive tint) at the top to green at the bottom.
pub(crate) fn white_balance_point(adjust: &Adjustments) -> PadPoint {
    (fraction(adjust.temperature, TEMPERATURE_RANGE), 1.0 - fraction(adjust.tint, TINT_RANGE))
}

/// Clarity across, texture up.
pub(crate) fn presence_point(adjust: &Adjustments) -> PadPoint {
    (fraction(adjust.clarity, UNIT_RANGE), 1.0 - fraction(adjust.texture, UNIT_RANGE))
}

/// The global grade's tint: hue as the angle (0° to the right, counter-clockwise, as the wheel is
/// painted), saturation as the distance from the center.
pub(crate) fn color_vector_point(adjust: &Adjustments) -> PadPoint {
    let tint = adjust.grading.global;
    let (sin, cos) = tint.hue.to_radians().sin_cos();
    let radius = tint.saturation.clamp(0.0, 1.0) * 0.5;
    (0.5 + cos * radius, 0.5 - sin * radius)
}

pub(crate) struct VectorView {
    look: Arc<Look>,
    viewport: Entity<Viewport>,
    /// Outline the regions, as the mockup's blueprint annotations do.
    blueprint: bool,
    _observe: Subscription,
}

impl VectorView {
    pub fn new(look: &Arc<Look>, viewport: Entity<Viewport>, cx: &mut Context<Self>) -> Self {
        Self {
            look: look.clone(),
            blueprint: false,
            _observe: cx.observe(&viewport, |_, _, cx| cx.notify()),
            viewport,
        }
    }

    pub fn set_blueprint(&mut self, blueprint: bool, cx: &mut Context<Self>) {
        self.blueprint = blueprint;
        cx.notify();
    }
}

/// The mockup's surfaces, resolved from the Radix gray and sky scales.
#[derive(Clone, Copy)]
pub(super) struct Palette {
    /// Deepest: the workspace and the readouts over the photo.
    pub void: Hsla,
    /// The inspector.
    pub panel: Hsla,
    /// Readout pills and tiles.
    pub surface: Hsla,
    pub hairline: Hsla,
    /// Pad outlines.
    pub wire: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub dim: Hsla,
    pub accent: Hsla,
}

impl Palette {
    pub fn new(look: &Look) -> Self {
        let gray = |step| look.resolve_step(ScaleFamily::Gray, step).hsla();
        Self {
            void: gray(1),
            panel: gray(2),
            surface: gray(3),
            hairline: gray(4),
            wire: gray(6),
            text: gray(12),
            muted: gray(11),
            dim: gray(9),
            accent: look.resolve_step(ScaleFamily::Color, 11).hsla(),
        }
    }

    /// A numbered section: its title and a note on the right, then its content.
    fn section(&self, id: &'static str, title: &'static str, note: impl Into<SharedString>, note_color: Hsla) -> Div {
        div()
            .debug_selector(move || id.into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(SECTION_INSET))
            .border_b_1()
            .border_color(self.hairline)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_size(px(10.0)).text_color(self.muted).child(title))
                    .child(div().text_size(px(9.0)).text_color(note_color).child(note.into())),
            )
    }

    /// A small heading over one of the two side-by-side pads.
    fn pad_heading(&self, title: &'static str, value: String) -> Div {
        div()
            .flex()
            .justify_between()
            .text_size(px(9.0))
            .child(div().text_color(self.muted).child(title))
            .child(div().text_color(self.text).child(value))
    }

    fn scrub(&self, scrub: Scrub, adjust: &Adjustments, enabled: bool) -> Div {
        let value = scrub.display(adjust).filter(|_| enabled).unwrap_or_else(|| "—".into());
        div()
            .debug_selector(move || scrub.id().into())
            .flex()
            .justify_between()
            .items_center()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .bg(self.surface)
            .border_1()
            .border_color(self.hairline)
            .text_size(px(11.0))
            .child(div().font_family(SANS).text_color(self.muted).child(scrub.label()))
            .child(div().font_weight(gpui::FontWeight::MEDIUM).text_color(self.text).child(value))
    }

    /// Crosshair lines through the middle of a pad.
    fn crosshair(&self, color: Hsla) -> [Div; 2] {
        [
            div().absolute().top_0().bottom_0().left(relative(0.5)).w(px(1.0)).bg(color),
            div().absolute().left_0().right_0().top(relative(0.5)).h(px(1.0)).bg(color),
        ]
    }

    fn puck(&self, (x, y): PadPoint, size: f32, fill: Hsla) -> Div {
        div()
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .ml(px(-size / 2.0))
            .mt(px(-size / 2.0))
            .size(px(size))
            .rounded_full()
            .border_2()
            .border_color(gpui::white())
            .bg(fill)
    }
}

/// The blueprint grid behind the workspace: a fine 20 px grid, and a tinted 100 px one over it.
pub(super) fn blueprint_grid(fine: Hsla, coarse: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            for (step, color) in [(20.0, fine), (100.0, coarse)] {
                let mut x = 0.0;
                while px(x) < bounds.size.width {
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.origin.x + px(x), bounds.origin.y), size(px(1.0), bounds.size.height)),
                        color,
                    ));
                    x += step;
                }
                let mut y = 0.0;
                while px(y) < bounds.size.height {
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.origin.x, bounds.origin.y + px(y)), size(bounds.size.width, px(1.0))),
                        color,
                    ));
                    y += step;
                }
            }
        },
    )
    .absolute()
    .size_full()
}

/// A hue wheel in the puck's convention, fading toward a dark center.
fn hue_wheel() -> impl IntoElement {
    const WEDGES: usize = 48;
    const RINGS: usize = 8;
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width.min(bounds.size.height).as_f32() / 2.0;
            let at = |angle: f32, r: f32| {
                let (sin, cos) = angle.sin_cos();
                point(center.x + px(cos * r), center.y - px(sin * r))
            };
            for wedge in 0..WEDGES {
                let (a0, a1) = (
                    wedge as f32 / WEDGES as f32 * std::f32::consts::TAU,
                    (wedge + 1) as f32 / WEDGES as f32 * std::f32::consts::TAU,
                );
                let hue = (wedge as f32 + 0.5) / WEDGES as f32;
                for ring in 0..RINGS {
                    let (r0, r1) = (ring as f32 / RINGS as f32 * radius, (ring + 1) as f32 / RINGS as f32 * radius);
                    let outer = (ring + 1) as f32 / RINGS as f32;
                    let mut path = PathBuilder::fill();
                    path.move_to(at(a0, r0));
                    path.line_to(at(a0, r1));
                    path.line_to(at(a1, r1));
                    path.line_to(at(a1, r0));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, hsla(hue, 0.7, 0.5, 0.08 + 0.4 * outer * outer));
                    }
                }
            }
        },
    )
    .absolute()
    .size_full()
}

/// A region's outline while the blueprint annotations are on.
pub(super) fn outlined(region: Div, blueprint: bool, accent: Hsla) -> Div {
    if blueprint {
        region.border_1().border_dashed().border_color(accent.opacity(0.55))
    } else {
        region
    }
}

impl VectorView {
    fn inspector(&self, palette: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (adjust, histogram, enabled) = {
            let viewport = self.viewport.read(cx);
            (viewport.adjustments(), viewport.histogram().cloned(), viewport.has_image())
        };
        let header = div()
            .flex_none()
            .flex()
            .justify_between()
            .items_center()
            .gap(px(8.0))
            .p(px(SECTION_INSET))
            .bg(palette.void.opacity(0.6))
            .border_b_1()
            .border_color(palette.hairline)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(palette.text)
                    .child("VECTOR INSPECTOR"),
            )
            .child(crate::histogram_view::histogram_thumbnail(&self.look, histogram));

        let tone = palette
            .section("photolab-darkroom-tone", "01 // SCRUBBABLE TONE", "↔ DRAG / DBL-CLICK", palette.dim)
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(6.0))
                    .children(Scrub::ALL.map(|scrub| palette.scrub(scrub, &adjust, enabled))),
            );

        let white_balance = palette
            .section(
                "photolab-darkroom-white-balance",
                "02 // WHITE BALANCE XY",
                format!("{:.0}K / {:.0}", adjust.temperature, adjust.tint),
                palette.accent,
            )
            .child(
                div()
                    .debug_selector(|| "photolab-darkroom-white-balance-pad".into())
                    .relative()
                    .h(px(96.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(palette.wire)
                    .overflow_hidden()
                    // Cool to warm across, then magenta to green down over it.
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(Hsla::from(rgb(0x38bdf8)).opacity(0.35), 0.0),
                        linear_color_stop(Hsla::from(rgb(0xfbbf24)).opacity(0.38), 1.0),
                    ))
                    .child(div().absolute().size_full().bg(linear_gradient(
                        180.0,
                        linear_color_stop(Hsla::from(rgb(0xe879f9)).opacity(0.28), 0.0),
                        linear_color_stop(Hsla::from(rgb(0x34d399)).opacity(0.28), 1.0),
                    )))
                    .children(palette.crosshair(gpui::white().opacity(0.15)))
                    .child(palette.puck(white_balance_point(&adjust), 14.0, palette.void)),
            );

        let global = adjust.grading.global;
        let vector = if global.saturation < 0.04 {
            "NEUTRAL".to_string()
        } else {
            format!("VEC {:.0}%", global.saturation * 100.0)
        };
        let guide = palette.dim.opacity(0.5);
        let vectors = div()
            .debug_selector(|| "photolab-darkroom-vectors".into())
            .flex_none()
            .grid()
            .grid_cols(2)
            .gap(px(PAD_GAP))
            .p(px(SECTION_INSET))
            .border_b_1()
            .border_color(palette.hairline)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(palette.pad_heading(
                        "CLARITY/TEX",
                        format!("{:.0},{:.0}", adjust.clarity * 100.0, adjust.texture * 100.0),
                    ))
                    .child(
                        div()
                            .debug_selector(|| "photolab-darkroom-presence-pad".into())
                            .relative()
                            .size(px(PAD_SIZE))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(palette.wire)
                            .bg(palette.void)
                            .overflow_hidden()
                            .children(palette.crosshair(guide))
                            .child(
                                div()
                                    .absolute()
                                    .left(relative(0.22))
                                    .top(relative(0.22))
                                    .size(relative(0.56))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(guide),
                            )
                            .child(palette.puck(presence_point(&adjust), PUCK, palette.accent)),
                    ),
            )
            .child(
                div().flex().flex_col().gap(px(4.0)).child(palette.pad_heading("COLOR VECTOR", vector)).child(
                    div()
                        .debug_selector(|| "photolab-darkroom-color-pad".into())
                        .relative()
                        .size(px(PAD_SIZE))
                        .rounded_full()
                        .border_1()
                        .border_color(palette.wire)
                        .bg(palette.void)
                        .child(hue_wheel())
                        .child(palette.puck(color_vector_point(&adjust), PUCK, rgb(AMBER).into())),
                ),
            );

        let looks = palette
            .section("photolab-darkroom-looks", "04 // LIVE HOVER LOOKS", "HOVER PREVIEW", palette.accent)
            .child(div().grid().grid_cols(3).gap(px(6.0)).children(LOOKS.map(|(name, swatch)| {
                let swatch = Hsla::from(rgb(swatch));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(4.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(palette.hairline)
                    .bg(palette.void)
                    .child(
                        div()
                            .relative()
                            .h(px(22.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(palette.hairline)
                            .bg(linear_gradient(
                                135.0,
                                linear_color_stop(swatch.opacity(0.35), 0.0),
                                linear_color_stop(palette.surface, 1.0),
                            ))
                            .child(
                                div().absolute().right(px(4.0)).bottom(px(4.0)).size(px(6.0)).rounded_full().bg(swatch),
                            ),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(9.0))
                            .text_color(palette.text)
                            .child(name),
                    )
            })));

        outlined(div().flex_none().w(px(INSPECTOR_WIDTH)).h_full(), self.blueprint, palette.accent).child(
            div()
                .id("photolab-darkroom-inspector")
                .debug_selector(|| "photolab-darkroom-inspector".into())
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .bg(palette.panel)
                .border_l_1()
                .border_color(palette.hairline)
                .child(header)
                .child(tone)
                .child(white_balance)
                .child(vectors)
                .child(looks),
        )
    }

    /// The photo in its frame, with the view and white balance read out over its corner.
    fn canvas_frame(&self, palette: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (adjust, original) = {
            let viewport = self.viewport.read(cx);
            (viewport.adjustments(), viewport.showing_original())
        };
        let readout = div()
            .debug_selector(|| "photolab-darkroom-readout".into())
            .absolute()
            .left(px(12.0))
            .top(px(12.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .bg(palette.void.opacity(0.85))
            .border_1()
            .border_color(palette.hairline)
            .text_size(px(11.0))
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .text_color(palette.muted)
                    .child("VIEW:")
                    .child(div().text_color(palette.text).child(if original { "ORIGINAL" } else { "EDIT" })),
            )
            .child(div().text_color(palette.dim).child("|"))
            .child(div().text_color(palette.accent).child(format!(
                "{:.0}K · TINT {:.0} · CLR {:.0}",
                adjust.temperature,
                adjust.tint,
                adjust.clarity * 100.0
            )));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(12.0))
            .child(photo_frame(&self.viewport, palette, self.blueprint).child(readout))
    }
}

/// The photo in its rounded frame, ready for overlays; the caller places it.
pub(super) fn photo_frame(viewport: &Entity<Viewport>, palette: Palette, blueprint: bool) -> Div {
    let frame = div()
        .debug_selector(|| "photolab-darkroom-frame".into())
        .relative()
        .size_full()
        .rounded(px(12.0))
        .border_1()
        .border_color(palette.hairline)
        .bg(gpui::black())
        .overflow_hidden()
        .child(viewport.clone());
    if blueprint {
        frame.border_dashed().border_color(palette.accent.opacity(0.55))
    } else {
        frame
    }
}

impl Render for VectorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(&self.look);
        div()
            .size_full()
            .flex()
            .font_family(MONO)
            .text_color(palette.text)
            .child(self.canvas_frame(palette, cx))
            .child(self.inspector(palette, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::grading::Tint;

    #[test]
    fn the_placeholders_place_their_pucks_and_readouts_from_the_adjustments() {
        let neutral = Adjustments::default();
        let mut tint = neutral;
        tint.grading.global = Tint { hue: 90.0, saturation: 1.0, ..Default::default() };
        let cases: [(&str, Adjustments, PadPoint, PadPoint, PadPoint); 3] = [
            ("neutral", neutral, white_balance_point(&neutral), (0.5, 0.5), (0.5, 0.5)),
            (
                "warm, magenta, clear",
                Adjustments { temperature: 12000.0, tint: 150.0, clarity: 1.0, texture: -1.0, ..neutral },
                (1.0, 0.0),
                (1.0, 1.0),
                (0.5, 0.5),
            ),
            ("tinted straight up", tint, white_balance_point(&tint), (0.5, 0.5), (0.5, 0.0)),
        ];
        let close = |a: PadPoint, b: PadPoint| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5;
        for (name, adjust, white, presence, vector) in cases {
            assert!(close(white_balance_point(&adjust), white), "{name}: white balance");
            assert!(close(presence_point(&adjust), presence), "{name}: presence");
            assert!(close(color_vector_point(&adjust), vector), "{name}: color vector");
        }
        let shown = Scrub::ALL.map(|scrub| scrub.display(&Adjustments { exposure: -0.38, contrast: 0.25, ..neutral }));
        assert_eq!(shown, [Some("-0.38".into()), Some("25".into()), None, Some("0".into())]);
    }

    #[test]
    fn the_inspector_sits_right_of_the_framed_photo_and_holds_every_section() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (_, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            VectorView::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(px(1000.0), px(1000.0)));
        cx.run_until_parked();
        let inspector = cx.debug_bounds("photolab-darkroom-inspector").expect("the inspector is laid out");
        let frame = cx.debug_bounds("photolab-darkroom-frame").expect("the frame is laid out");
        assert_eq!(inspector.size.width, px(INSPECTOR_WIDTH));
        assert_eq!(inspector.right(), px(1000.0), "the inspector docks right: {inspector:?}");
        assert!(frame.right() <= inspector.left() && frame.size.width > px(600.0), "{frame:?}");
        let readout = cx.debug_bounds("photolab-darkroom-readout").expect("the readout is laid out");
        assert!(frame.contains(&readout.origin), "the readout sits over the photo: {readout:?}");
        for name in [
            "photolab-histogram-thumbnail",
            "photolab-darkroom-tone",
            "photolab-darkroom-white-balance-pad",
            "photolab-darkroom-presence-pad",
            "photolab-darkroom-color-pad",
            "photolab-darkroom-looks",
        ] {
            let bounds = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is laid out"));
            assert!(
                bounds.left() >= inspector.left() && bounds.right() <= inspector.right(),
                "{name}: {bounds:?} within {inspector:?}"
            );
        }
    }
}
