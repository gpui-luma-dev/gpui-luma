//! Concept 02, "2D vector & scrubbers": the photo fills a framed canvas with a readout over its corner,
//! and a slim inspector on the right: the histogram, single values on scrubbers, and paired values on
//! XY pads.
//!
//! The scrubbers and the white-balance field (Luma's colour field) edit the photo. The other pads are
//! read-only placeholders that follow the viewport's adjustments, and the looks are a radio group whose
//! choice is not applied to the photo yet.
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, Div, Entity, Hsla, IntoElement, Rgba, PathBuilder, Pixels, Render, Subscription, Window,
    canvas, div, hsla, linear_color_stop, linear_gradient, point, prelude::*, px, relative,
};
use xgpui_luma::controls::control_group::{
    ControlGroupItemRenderModel, ControlGroupItemTemplate, make_control_group_item_template,
};
use xgpui_luma::controls::radio_group::{self, RadioGroup, RadioGroupItem};
use xgpui_luma_color::color_field::model::ColorFieldModelKind;
use xgpui_luma_color::color_field::{ColorFieldEvent, ColorFieldModel2D, ColorFieldState};
use xgpui_luma_color::color_slider::color_spec::Hsv;
use xgpui_luma_look_radix::{Badge, BadgeVariant, Look, Tone};

use super::chrome::{MONO, Palette, glass, grid_template, outlined, photo_frame, tag};
use super::scrubber::{ScrubSpec, Scrubber, ScrubberEvent};

use crate::develop_panel::param::Param;
use crate::engine::adjust::{Adjustments, TEMPERATURE_RANGE, TINT_RANGE, UNIT_RANGE, WhiteBalance};
use crate::viewport::Viewport;

/// The inspector's width, as in the mockup.
pub(crate) const INSPECTOR_WIDTH: f32 = 276.0;
/// A pad of the vectors row: half the inspector's inner width, less half the gap.
const PAD_SIZE: f32 = (INSPECTOR_WIDTH - 2.0 * SECTION_INSET - PAD_GAP) / 2.0;
const PAD_GAP: f32 = 8.0;
const SECTION_INSET: f32 = 10.0;
const PUCK: f32 = 12.0;
/// The histogram heading the inspector.
const HISTOGRAM_HEIGHT: f32 = 150.0;
/// The film looks: a name, and the Radix scale and step of its swatch.
const LOOKS: [(&str, &str, usize); 6] = [
    ("RAW Linear", "gray", 9),
    ("Portra 400", "amber", 9),
    ("CineStill 800", "sky", 9),
    ("Kodachrome", "red", 9),
    ("Nordic Slate", "slate", 9),
    ("Tri-X Mono", "gray", 12),
];

/// One scrubber of the tone section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scrub {
    Exposure,
    Contrast,
    Vignette,
    Saturation,
}

impl Scrub {
    pub(crate) const ALL: [Scrub; 4] = [Self::Exposure, Self::Contrast, Self::Vignette, Self::Saturation];

    /// The adjustment it edits, as the Develop panel's slider does; `None` where the engine has no such
    /// adjustment yet.
    fn param(self) -> Option<Param> {
        match self {
            Self::Exposure => Some(Param::Exposure),
            Self::Contrast => Some(Param::Contrast),
            Self::Saturation => Some(Param::Saturation),
            Self::Vignette => None,
        }
    }

    pub(crate) fn spec(self) -> ScrubSpec {
        let (id, label, format): (_, _, fn(f32) -> String) = match self {
            Self::Exposure => ("photolab-darkroom-exposure", "EXP", |value| Param::Exposure.display(value)),
            Self::Contrast => ("photolab-darkroom-contrast", "CONT", |value| Param::Contrast.display(value)),
            Self::Saturation => ("photolab-darkroom-saturation", "SAT", |value| Param::Saturation.display(value)),
            Self::Vignette => ("photolab-darkroom-vignette", "VIG", |_| "—".into()),
        };
        let neutral = Adjustments::default();
        let (range, step, default) = self
            .param()
            .map_or((UNIT_RANGE, 0.01, 0.0), |param| (param.range(), param.step(), param.get(&neutral, 0)));
        // As the Develop panel shows them: exposure in EV, the unit-range values as -100 to +100.
        let (scale, precision) = if self == Self::Exposure { (1.0, 2) } else { (100.0, 0) };
        ScrubSpec { id, label, range, step, default, bipolar: range.0 < 0.0, format, scale, precision }
    }
}

/// Where `value` sits in `range`, from 0 to 1.
fn fraction(value: f32, (low, high): (f32, f32)) -> f32 {
    ((value - low) / (high - low)).clamp(0.0, 1.0)
}

/// A puck's position on a pad, as fractions of its width and height from the top left.
pub(crate) type PadPoint = (f32, f32);

/// The value `t` (0 to 1) of the way through `range`.
fn lerp((low, high): (f32, f32), t: f32) -> f32 {
    low + (high - low) * t.clamp(0.0, 1.0)
}

/// A pad: Luma's colour field bound to two of the photo's adjustments, the first across and the second
/// up, kept in the field's saturation and value as the saturation-value square keeps its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pad {
    /// Temperature across, cool to warm, and tint up, green to magenta.
    WhiteBalance,
    /// Clarity across and texture up.
    Presence,
}

impl Pad {
    const ALL: [Self; 2] = [Self::WhiteBalance, Self::Presence];

    fn axes(self) -> (Param, Param) {
        match self {
            Self::WhiteBalance => (Param::Temperature, Param::Tint),
            Self::Presence => (Param::Clarity, Param::Texture),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::WhiteBalance => "photolab-darkroom-white-balance-field",
            Self::Presence => "photolab-darkroom-presence-field",
        }
    }

    pub(crate) fn get(self, adjust: &Adjustments) -> (f32, f32) {
        let (x, y) = self.axes();
        (x.get(adjust, 0), y.get(adjust, 0))
    }

    fn set(self, adjust: &mut Adjustments, (a, b): (f32, f32)) {
        let (x, y) = self.axes();
        x.set(adjust, 0, a);
        y.set(adjust, 0, b);
    }

    /// Where the photo's values sit on the pad, from its top left.
    pub(crate) fn point(self, adjust: &Adjustments) -> PadPoint {
        let ((x, y), (a, b)) = (self.axes(), self.get(adjust));
        (fraction(a, x.range()), 1.0 - fraction(b, y.range()))
    }

    /// The values at a point of the field, as the field keeps it (saturation across, value up),
    /// snapped to the Develop panel's steps.
    pub(crate) fn values(self, saturation: f32, value: f32) -> (f32, f32) {
        let snap = |param: Param, t: f32| (lerp(param.range(), t) / param.step()).round() * param.step();
        let (x, y) = self.axes();
        (snap(x, saturation), snap(y, value))
    }
}

/// A pad's point in the field's terms: across in saturation, and up in value.
fn apply_pad_uv(hsv: &mut Hsv, (u, v): (f32, f32)) {
    hsv.s = u.clamp(0.0, 1.0);
    hsv.v = (1.0 - v).clamp(0.0, 1.0);
}

fn pad_uv(hsv: &Hsv) -> (f32, f32) {
    (hsv.s.clamp(0.0, 1.0), (1.0 - hsv.v).clamp(0.0, 1.0))
}

/// The white-balance plane on Luma's colour field: temperature across, cool to warm, and tint up, green
/// to magenta. It keeps its point in the field's saturation and value, as the saturation-value square
/// does, and paints the wireframes' crossed gradients over the void.
struct WhiteBalanceModel {
    void: Hsla,
    cool: Hsla,
    warm: Hsla,
    magenta: Hsla,
    green: Hsla,
    /// The highest real tint across the field, at evenly spaced temperatures: worked out once, since
    /// each check is a full white-point conversion and the field is painted a cell at a time.
    real_tint: [f32; REAL_TINT_SAMPLES],
}

const REAL_TINT_SAMPLES: usize = 65;

impl WhiteBalanceModel {
    fn new(palette: Palette) -> Self {
        Self {
            void: palette.void,
            cool: palette.scale("sky", 9),
            warm: palette.scale("amber", 9),
            magenta: palette.scale("plum", 9),
            green: palette.scale("green", 9),
            real_tint: std::array::from_fn(|index| {
                let temperature = lerp(TEMPERATURE_RANGE, index as f32 / (REAL_TINT_SAMPLES - 1) as f32);
                WhiteBalance { temperature, tint: TINT_RANGE.1 }.limited().tint
            }),
        }
    }

    /// The highest real tint `u` of the way across, between the samples.
    fn real_tint_at(&self, u: f32) -> f32 {
        let at = u.clamp(0.0, 1.0) * (REAL_TINT_SAMPLES - 1) as f32;
        let index = (at as usize).min(REAL_TINT_SAMPLES - 2);
        let t = at - index as f32;
        self.real_tint[index] + (self.real_tint[index + 1] - self.real_tint[index]) * t
    }
}

/// `a` mixed `t` of the way to `b`, in RGB.
fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let channel = |a: f32, b: f32| a + (b - a) * t;
    Rgba { r: channel(a.r, b.r), g: channel(a.g, b.g), b: channel(a.b, b.b), a: 1.0 }.into()
}

impl ColorFieldModel2D for WhiteBalanceModel {
    fn apply_uv(&self, hsv: &mut Hsv, uv: (f32, f32)) {
        apply_pad_uv(hsv, uv);
    }

    fn uv_from_hsv(&self, hsv: &Hsv) -> (f32, f32) {
        pad_uv(hsv)
    }

    fn color_at_uv(&self, _: &Hsv, (u, v): (f32, f32)) -> Hsla {
        let across = mix(self.cool, self.warm, u);
        let down = mix(self.magenta, self.green, v);
        let color = mix(mix(self.void, across, 0.35), down, 0.28);
        // No light is this white (warm and strongly tinted): a drag there stops at its edge.
        if lerp(TINT_RANGE, 1.0 - v) <= self.real_tint_at(u) {
            color
        } else {
            mix(color, self.void, 0.8)
        }
    }

    fn cache_key_part(&self) -> u64 {
        u64::from_be_bytes(*b"photo-wb")
    }

    /// Kept as the saturation-value square does, at a hue that never changes. The field keys its
    /// cached picture on what its kind's picture depends on; a generic model would be keyed on the
    /// point too and painted again on every step of a drag. This picture depends on nothing.
    fn kind(&self) -> ColorFieldModelKind {
        ColorFieldModelKind::SvAtHue
    }

    fn thumb_color(&self, _: &Hsv) -> Hsla {
        self.void
    }
}

/// The presence plane: the void with the wireframes' dashed crosshair and guide circle, a pixel wide.
struct PresenceModel {
    void: Hsla,
    line: Hsla,
    circle: Hsla,
    puck: Hsla,
}

/// The guide circle's radius, as a fraction of the pad, as in the wireframes.
const GUIDE_RADIUS: f32 = 0.28;

impl PresenceModel {
    fn new(palette: Palette) -> Self {
        Self {
            void: palette.void,
            line: mix(palette.void, palette.dim, 0.4),
            circle: mix(palette.void, palette.dim, 0.3),
            puck: palette.accent,
        }
    }
}

impl ColorFieldModel2D for PresenceModel {
    fn apply_uv(&self, hsv: &mut Hsv, uv: (f32, f32)) {
        apply_pad_uv(hsv, uv);
    }

    fn uv_from_hsv(&self, hsv: &Hsv) -> (f32, f32) {
        pad_uv(hsv)
    }

    fn color_at_uv(&self, _: &Hsv, (u, v): (f32, f32)) -> Hsla {
        let half_pixel = 0.5 / PAD_SIZE;
        // Two pixels on, two off.
        let dashed = |along: f32| ((along * PAD_SIZE / 2.0) as u32).is_multiple_of(2);
        if ((u - 0.5).abs() < half_pixel && dashed(v)) || ((v - 0.5).abs() < half_pixel && dashed(u)) {
            return self.line;
        }
        if ((u - 0.5).hypot(v - 0.5) - GUIDE_RADIUS).abs() < half_pixel {
            return self.circle;
        }
        self.void
    }

    fn cache_key_part(&self) -> u64 {
        u64::from_be_bytes(*b"photo-ct")
    }

    /// As the white-balance plane: a picture that never changes, cached once.
    fn kind(&self) -> ColorFieldModelKind {
        ColorFieldModelKind::SvAtHue
    }

    fn thumb_color(&self, _: &Hsv) -> Hsla {
        self.puck
    }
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
    scrubbers: [Entity<Scrubber>; 4],
    /// The pads, in [`Pad::ALL`]'s order.
    pads: [Entity<ColorFieldState>; 2],
    /// The values each pad last showed or set, so a sync doesn't move one under the pointer.
    pads_synced: [(f32, f32); 2],
    looks: RadioGroup<RadioGroupItem>,
    _subscriptions: Vec<Subscription>,
}

impl VectorView {
    pub fn new(look: &Arc<Look>, viewport: Entity<Viewport>, cx: &mut Context<Self>) -> Self {
        let palette = Palette::new(look);
        let scrubbers = Scrub::ALL.map(|scrub| cx.new(|cx| Scrubber::new(scrub.spec(), look, false, cx)));
        let mut subscriptions: Vec<Subscription> = Scrub::ALL
            .into_iter()
            .zip(&scrubbers)
            .map(|(scrub, scrubber)| {
                cx.subscribe(scrubber, move |this, _, event: &ScrubberEvent, cx| {
                    let ScrubberEvent::Changed(value) = event;
                    this.scrubbed(scrub, *value, cx);
                })
            })
            .collect();
        let pads = Pad::ALL.map(|pad| {
            let (model, thumb): (Arc<dyn ColorFieldModel2D>, f32) = match pad {
                Pad::WhiteBalance => (Arc::new(WhiteBalanceModel::new(palette)), 14.0),
                Pad::Presence => (Arc::new(PresenceModel::new(palette)), PUCK),
            };
            cx.new(|_| {
                ColorFieldState::saturation_value_rect(pad.id(), Hsv { h: 0.0, s: 0.5, v: 0.5, a: 1.0 }, thumb)
                    .with_model(model)
                    .inside_field()
                    .enabled(false)
            })
        });
        for (pad, field) in Pad::ALL.into_iter().zip(&pads) {
            subscriptions.push(cx.subscribe(field, move |this, _, event: &ColorFieldEvent, cx| {
                if let ColorFieldEvent::ValueChanged(hsv) | ColorFieldEvent::Commit(hsv) = event {
                    this.pad_moved(pad, hsv.s, hsv.v, cx);
                }
            }));
        }
        subscriptions.push(cx.observe(&viewport, |this, _, cx| {
            this.sync(cx);
            cx.notify();
        }));
        let looks = radio_group::horizontal("photolab-darkroom-look-choice")
            .single_required()
            .items(LOOKS.map(|(name, ..)| RadioGroupItem::new(name).label(name)))
            .selected(LOOKS[0].0)
            .template(grid_template(3))
            .item_template(look_tile(palette))
            .spawn(cx);
        let mut view = Self {
            look: look.clone(),
            viewport,
            blueprint: false,
            scrubbers,
            pads,
            pads_synced: [(f32::NAN, f32::NAN); 2],
            looks,
            _subscriptions: subscriptions,
        };
        view.sync(cx);
        view
    }

    /// A scrubber moved: write its value into the photo's adjustments.
    fn scrubbed(&mut self, scrub: Scrub, value: f32, cx: &mut Context<Self>) {
        let Some(param) = scrub.param() else { return };
        let mut adjust = self.viewport.read(cx).adjustments();
        param.set(&mut adjust, 0, value);
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
    }

    /// A pad moved: write its two values into the photo's adjustments.
    fn pad_moved(&mut self, pad: Pad, saturation: f32, value: f32, cx: &mut Context<Self>) {
        let values = pad.values(saturation, value);
        self.pads_synced[pad as usize] = values;
        let mut adjust = self.viewport.read(cx).adjustments();
        pad.set(&mut adjust, values);
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
    }

    /// Show the photo's adjustments on the scrubbers and the pads, and enable those the engine has once
    /// a photo is open: white balance needs the raw's as-shot white, as in Develop.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let (adjust, has_image, has_white) = {
            let viewport = self.viewport.read(cx);
            (viewport.adjustments(), viewport.has_image(), viewport.as_shot_white().is_some())
        };
        for (pad, field) in Pad::ALL.into_iter().zip(&self.pads) {
            let values = pad.get(&adjust);
            let moved = values != self.pads_synced[pad as usize];
            self.pads_synced[pad as usize] = values;
            let enabled = has_image && (pad != Pad::WhiteBalance || has_white);
            let (u, y) = pad.point(&adjust);
            field.update(cx, |field, cx| {
                field.set_enabled(enabled, cx);
                if moved {
                    field.set_hsv_components(0.0, u, 1.0 - y, cx);
                }
            });
        }
        for (scrub, scrubber) in Scrub::ALL.into_iter().zip(&self.scrubbers) {
            let param = scrub.param();
            scrubber.update(cx, |scrubber, cx| {
                scrubber.set_enabled(has_image && param.is_some(), cx);
                if let Some(value) = param.map(|param| param.get(&adjust, 0))
                    && (scrubber.value(cx) - value).abs() > f32::EPSILON
                {
                    scrubber.set_value(value, cx);
                }
            });
        }
    }

    pub fn set_blueprint(&mut self, blueprint: bool, cx: &mut Context<Self>) {
        self.blueprint = blueprint;
        cx.notify();
    }
}

/// The inspector's own pieces, drawn in the Darkroom's palette.
impl Palette {
    /// A numbered section: its title and a note on the right, then its content.
    fn section(&self, id: &'static str, title: &'static str, note: impl IntoElement) -> Div {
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
                    .child(note),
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

impl VectorView {
    fn inspector(&self, palette: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (adjust, histogram) = {
            let viewport = self.viewport.read(cx);
            (viewport.adjustments(), viewport.histogram().cloned())
        };
        let header = div()
            .flex_none()
            .p(px(SECTION_INSET))
            .bg(palette.void.opacity(0.6))
            .border_b_1()
            .border_color(palette.hairline)
            .child(crate::histogram_view::histogram_view(&self.look, histogram, HISTOGRAM_HEIGHT));

        let tone = palette
            .section(
                "photolab-darkroom-tone",
                "01 // SCRUBBABLE TONE",
                tag(Badge::new(&self.look, "↔ DRAG / DBL-CLICK").tone(Tone::Gray)),
            )
            .child(div().grid().grid_cols(2).gap(px(6.0)).children(self.scrubbers.iter().cloned()));

        let white_balance = palette
            .section(
                "photolab-darkroom-white-balance",
                "02 // WHITE BALANCE XY",
                div()
                    .text_size(px(9.0))
                    .text_color(palette.accent)
                    .child(format!("{:.0}K / {:.0}", adjust.temperature, adjust.tint)),
            )
            .child(
                div()
                    .debug_selector(|| "photolab-darkroom-white-balance-pad".into())
                    .h(px(96.0))
                    .w_full()
                    .child(self.pads[Pad::WhiteBalance as usize].clone()),
            );

        let global = adjust.grading.global;
        let vector = if global.saturation < 0.04 {
            "NEUTRAL".to_string()
        } else {
            format!("VEC {:.0}%", global.saturation * 100.0)
        };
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
                            .size(px(PAD_SIZE))
                            .child(self.pads[Pad::Presence as usize].clone()),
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
                        .child(palette.puck(color_vector_point(&adjust), PUCK, palette.amber)),
                ),
            );

        let looks = palette
            .section(
                "photolab-darkroom-looks",
                "04 // LIVE HOVER LOOKS",
                tag(Badge::new(&self.look, "HOVER PREVIEW").variant(BadgeVariant::Soft)),
            )
            .child(self.looks.clone());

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
        let row = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(10.0))
            .py(px(4.0))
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
        let readout = glass(&self.look, 4.0)
            .child(row)
            .into_element()
            .debug_selector(|| "photolab-darkroom-readout".into())
            .absolute()
            .left(px(12.0))
            .top(px(12.0));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(12.0))
            .child(photo_frame(&self.look, &self.viewport, self.blueprint).child(readout))
    }
}

/// A film look as a tile: its swatch over its name, outlined in the accent when chosen.
fn look_tile(palette: Palette) -> ControlGroupItemTemplate<RadioGroupItem> {
    make_control_group_item_template(
        move |model: &ControlGroupItemRenderModel<'_, RadioGroupItem>, _: &mut Window, _: &mut App| {
            let (name, family, step) = LOOKS.get(model.index).copied().unwrap_or(("", "gray", 9));
            let swatch = palette.scale(family, step);
            let edge = if model.selected {
                palette.accent
            } else if model.state.hovered {
                palette.wire
            } else {
                palette.hairline
            };
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(edge)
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
                        .child(div().absolute().right(px(4.0)).bottom(px(4.0)).size(px(6.0)).rounded_full().bg(swatch)),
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
        },
    )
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
            ("neutral", neutral, Pad::WhiteBalance.point(&neutral), (0.5, 0.5), (0.5, 0.5)),
            (
                "warm, magenta, clear",
                Adjustments { temperature: 12000.0, tint: 150.0, clarity: 1.0, texture: -1.0, ..neutral },
                (1.0, 0.0),
                (1.0, 1.0),
                (0.5, 0.5),
            ),
            ("tinted straight up", tint, Pad::WhiteBalance.point(&tint), (0.5, 0.5), (0.5, 0.0)),
        ];
        let close = |a: PadPoint, b: PadPoint| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5;
        for (name, adjust, white, presence, vector) in cases {
            assert!(close(Pad::WhiteBalance.point(&adjust), white), "{name}: white balance");
            assert!(close(Pad::Presence.point(&adjust), presence), "{name}: presence");
            assert!(close(color_vector_point(&adjust), vector), "{name}: color vector");
        }
        let shown = Scrub::ALL.map(|scrub| {
            let spec = scrub.spec();
            ((spec.format)(-0.38), spec.bipolar, spec.range)
        });
        assert_eq!(
            shown.clone().map(|(text, ..)| text),
            ["-0.38 EV".to_string(), "-38".into(), "—".into(), "-38".into()],
            "the scrubbers read as the Develop panel's sliders"
        );
        assert!(shown.iter().all(|(_, bipolar, _)| *bipolar), "every tone scrubber fills from zero");
        assert_eq!(shown[0].2, crate::engine::adjust::EXPOSURE_RANGE);
    }

    #[test]
    fn each_pad_maps_its_first_value_across_and_its_second_up() {
        // (pad, field saturation and value, the values there)
        let cases = [
            (Pad::Presence, (0.5, 0.5), (0.0, 0.0)),
            (Pad::Presence, (1.0, 1.0), (1.0, 1.0)),
            (Pad::Presence, (0.0, 0.0), (-1.0, -1.0)),
            (Pad::Presence, (0.8, 0.25), (0.6, -0.5)),
            (Pad::WhiteBalance, (0.5, 0.5), (7000.0, 0.0)),
        ];
        for (pad, (saturation, value), want) in cases {
            let got = pad.values(saturation, value);
            assert!(
                (got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4,
                "{pad:?} at {saturation},{value}: {got:?}"
            );
            // And back: the photo's values show where a drag sets them.
            let mut adjust = Adjustments::default();
            pad.set(&mut adjust, got);
            let (u, y) = pad.point(&adjust);
            assert!((u - saturation).abs() < 1e-3 && (1.0 - y - value).abs() < 1e-3, "{pad:?}: {u},{y}");
        }
        // The presence picture: the void, with the dashed crosshair and the guide circle over it.
        let model = PresenceModel::new(Palette::new(&crate::darkroom::darkroom_look()));
        let hsv = Hsv { h: 0.0, s: 0.5, v: 0.5, a: 1.0 };
        let pixel = 1.0 / PAD_SIZE;
        let pictured = [
            ((0.2, 0.2), model.void),
            ((0.5, 0.25 * pixel), model.line),
            ((0.5, 2.5 * pixel), model.void),
            ((0.5 + GUIDE_RADIUS, 0.4), model.void),
            ((0.5 + GUIDE_RADIUS, 0.5 + 0.25 * pixel), model.line),
            ((0.5 + GUIDE_RADIUS, 0.5 + 3.0 * pixel), model.circle),
        ];
        for (uv, want) in pictured {
            assert_eq!(model.color_at_uv(&hsv, uv), want, "{uv:?}");
        }
        assert_eq!(model.kind(), ColorFieldModelKind::SvAtHue, "the picture is cached whatever the point");
    }

    #[test]
    fn dragging_the_presence_pad_sets_clarity_across_and_texture_up() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (view, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            VectorView::new(&look, viewport, cx)
        });
        let viewport = cx.update(|_, cx| view.read(cx).viewport.clone());
        viewport.update(cx, |viewport, cx| {
            viewport.pretend_image([600, 400]);
            cx.notify();
        });
        cx.simulate_resize(gpui::size(px(1000.0), px(1000.0)));
        cx.run_until_parked();
        let pad = cx.debug_bounds("photolab-darkroom-presence-pad").expect("the presence pad is laid out");
        let at = |x: f32, y: f32| gpui::point(pad.origin.x + pad.size.width * x, pad.origin.y + pad.size.height * y);
        let none = gpui::Modifiers::default();
        cx.simulate_mouse_down(at(0.5, 0.5), gpui::MouseButton::Left, none);
        cx.simulate_mouse_move(at(0.8, 0.25), gpui::MouseButton::Left, none);
        cx.simulate_mouse_up(at(0.8, 0.25), gpui::MouseButton::Left, none);
        cx.run_until_parked();
        let adjust = cx.update(|_, cx| viewport.read(cx).adjustments());
        assert!(adjust.clarity > 0.3 && adjust.texture > 0.3, "right and up: {}, {}", adjust.clarity, adjust.texture);
        assert_eq!(adjust.temperature, Adjustments::default().temperature, "the white balance is left alone");
    }

    #[test]
    fn the_white_balance_field_maps_temperature_across_and_tint_up() {
        let palette = Palette::new(&crate::darkroom::darkroom_look());
        let model = WhiteBalanceModel::new(palette);
        let cases = [
            ("center", (0.5, 0.5), (7000.0, 0.0)),
            ("warm, magenta at the top right", (1.0, 1.0), (12000.0, 150.0)),
            ("cool, green at the bottom left", (0.0, 0.0), (2000.0, -150.0)),
            ("snapped to 50 K and whole tint", (0.1234, 0.5049), (3250.0, 1.0)),
        ];
        for (name, (saturation, value), want) in cases {
            assert_eq!(Pad::WhiteBalance.values(saturation, value), want, "{name}");
        }
        // The field's point and the pad's point agree: a photo's white balance shows where a drag sets it.
        let adjust = Adjustments { temperature: 9500.0, tint: -60.0, ..Default::default() };
        let (u, y) = Pad::WhiteBalance.point(&adjust);
        let mut hsv = Hsv { h: 0.0, s: 0.0, v: 0.0, a: 1.0 };
        model.apply_uv(&mut hsv, (u, y));
        assert_eq!(Pad::WhiteBalance.values(hsv.s, hsv.v), (9500.0, -60.0));
        assert_eq!(model.uv_from_hsv(&hsv), (u, y));
        assert_ne!(model.color_at_uv(&hsv, (0.0, 0.5)), model.color_at_uv(&hsv, (1.0, 0.5)), "cool differs from warm");
        // The top-left corner, 2000 K at tint +150, is no real white: it is shaded toward the void.
        let lightness = |uv| model.color_at_uv(&hsv, uv).l;
        assert!(lightness((0.0, 0.0)) < lightness((0.0, 0.5)) * 0.5, "the unreal corner is shaded");
        assert!((lightness((1.0, 0.0)) - lightness((1.0, 0.02))).abs() < 0.02, "a real edge is not");

        // The edge table agrees with the full check away from the edge itself, where a sample can fall
        // either side of the line between two table entries.
        for column in 0..=40 {
            let u = column as f32 / 40.0;
            let temperature = lerp(TEMPERATURE_RANGE, u);
            let edge = model.real_tint_at(u);
            for tint in [edge - 3.0, edge + 3.0].into_iter().filter(|tint| *tint <= TINT_RANGE.1) {
                let real = WhiteBalance { temperature, tint }.is_real();
                assert_eq!(real, tint <= edge, "{temperature} K at tint {tint}, edge {edge}");
            }
        }
        assert_eq!(model.kind(), ColorFieldModelKind::SvAtHue, "the picture is cached whatever the point");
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
            "photolab-histogram",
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
