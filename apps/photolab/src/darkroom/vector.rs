//! Concept 02, "2D vector & scrubbers": the photo fills a framed canvas with a readout over its corner,
//! and a slim inspector on the right: the histogram, single values on scrubbers, and paired values on
//! XY pads.
//!
//! The scrubbers, the pads and the colour wheel (Luma's colour field) edit the photo. The wheel and its
//! luminance scrubber edit the global colour grade. The looks are a radio group of the wireframes' film
//! presets: hovering one draws the photo with it, and choosing it applies it.
use std::sync::Arc;

use gpui::{
    App, Context, Div, Entity, Hsla, IntoElement, Render, Rgba, Subscription, Window, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use xgpui_luma::controls::control_group::{
    ControlGroupItemRenderModel, ControlGroupItemTemplate, make_control_group_item_template,
};
use xgpui_luma::controls::radio_group::{self, RadioGroup, RadioGroupItem};
use xgpui_luma_color::color_field::model::ColorFieldModelKind;
use xgpui_luma_color::color_field::{
    CircleDomain, ColorFieldEvent, ColorFieldModel2D, ColorFieldState, HueSaturationWheelModel,
};
use xgpui_luma_color::color_slider::color_spec::Hsv;
use xgpui_luma_look_radix::{Badge, BadgeVariant, Look, Tone};

use super::chrome::{MONO, Palette, glass, grid_template, outlined, photo_frame, tag};
use super::scrubber::{ScrubSpec, Scrubber, ScrubberEvent};

use crate::develop_panel::param::Param;
use crate::engine::adjust::{Adjustments, TEMPERATURE_RANGE, TINT_RANGE, WhiteBalance};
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
/// The film looks: a name, the Radix scale and step of its swatch, and what choosing it sets. The
/// presets are the wireframes', on their scales: contrast of ±50 and saturation of ±100 become -1 to 1
/// here, and their temperature, where 5500 K is their default, becomes a shift from the photo's
/// as-shot white. Their vignette has no counterpart in the engine.
const LOOKS: [(&str, &str, usize, Preset); 6] = [
    ("RAW Linear", "gray", 9, Preset::new(0.0, 0, 5500.0, 0)),
    ("Portra 400", "amber", 9, Preset::new(0.25, -8, 6250.0, 12)),
    ("CineStill 800", "sky", 9, Preset::new(0.1, 18, 4300.0, 16)),
    ("Kodachrome", "red", 9, Preset::new(-0.05, 24, 6600.0, 26)),
    ("Nordic Slate", "slate", 9, Preset::new(0.15, 14, 4600.0, -35)),
    ("Tri-X Mono", "gray", 12, Preset::new(0.2, 36, 5500.0, -100)),
];

/// What a look sets, on the photo's own scales: exposure in EV, contrast and saturation from -1 to 1,
/// and warmth in kelvin from the as-shot white. As in the wireframes, these replace the photo's own
/// values; the tint and everything else are left as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Preset {
    exposure: f32,
    contrast: f32,
    warmth: f32,
    saturation: f32,
}

/// The wireframes' default temperature: their presets' temperature is a shift from it.
const WIREFRAME_NEUTRAL_K: f32 = 5500.0;

impl Preset {
    /// A preset from the wireframes' numbers: EV, contrast of ±50, kelvin, saturation of ±100.
    const fn new(exposure: f32, contrast: i8, kelvin: f32, saturation: i8) -> Self {
        Self {
            exposure,
            contrast: contrast as f32 / 50.0,
            warmth: kelvin - WIREFRAME_NEUTRAL_K,
            saturation: saturation as f32 / 100.0,
        }
    }

    /// The preset of the look named `name`.
    fn of(name: &str) -> Option<Self> {
        LOOKS.iter().find(|(look, ..)| *look == name).map(|(.., preset)| *preset)
    }

    /// `adjust` with the look: its temperature the photo's as-shot one shifted by the warmth, snapped
    /// to the temperature's step; with no as-shot white the temperature is left as it is.
    fn apply(self, adjust: Adjustments, as_shot: Option<WhiteBalance>) -> Adjustments {
        let temperature = as_shot.map_or(adjust.temperature, |white| {
            let step = Param::Temperature.step();
            let (low, high) = TEMPERATURE_RANGE;
            (((white.temperature + self.warmth) / step).round() * step).clamp(low, high)
        });
        Adjustments {
            exposure: self.exposure,
            contrast: self.contrast,
            saturation: self.saturation,
            temperature,
            ..adjust
        }
    }
}

/// The global grade, in the Develop panel's order of ranges (shadows, midtones, highlights, global):
/// the one the mockup's single wheel tints.
const GLOBAL: usize = 3;

/// One scrubber: the four of the tone section, dehaze under the presence pad, and the global grade's
/// luminance under the wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scrub {
    Exposure,
    Contrast,
    Vibrance,
    Saturation,
    Dehaze,
    Luminance,
}

impl Scrub {
    /// In the order of [`VectorView`]'s scrubbers.
    pub(crate) const ALL: [Scrub; 6] =
        [Self::Exposure, Self::Contrast, Self::Vibrance, Self::Saturation, Self::Dehaze, Self::Luminance];
    /// The tone section's, in its grid's order.
    const TONE: [Scrub; 4] = [Self::Exposure, Self::Contrast, Self::Vibrance, Self::Saturation];

    /// The adjustment it edits, as the Develop panel's slider does.
    fn param(self) -> Param {
        match self {
            Self::Exposure => Param::Exposure,
            Self::Contrast => Param::Contrast,
            Self::Vibrance => Param::Vibrance,
            Self::Saturation => Param::Saturation,
            Self::Dehaze => Param::Dehaze,
            Self::Luminance => Param::GradeLuminance,
        }
    }

    pub(crate) fn spec(self) -> ScrubSpec {
        let (id, label, format): (_, _, fn(f32) -> String) = match self {
            Self::Exposure => ("photolab-darkroom-exposure", "EXP", |value| Param::Exposure.display(value)),
            Self::Contrast => ("photolab-darkroom-contrast", "CONT", |value| Param::Contrast.display(value)),
            Self::Saturation => ("photolab-darkroom-saturation", "SAT", |value| Param::Saturation.display(value)),
            Self::Vibrance => ("photolab-darkroom-vibrance", "VIB", |value| Param::Vibrance.display(value)),
            Self::Dehaze => ("photolab-darkroom-dehaze", "DEHAZE", |value| Param::Dehaze.display(value)),
            Self::Luminance => {
                ("photolab-darkroom-color-luminance", "LUM", |value| Param::GradeLuminance.display(value))
            }
        };
        let neutral = Adjustments::default();
        let param = self.param();
        let (range, step, default) = (param.range(), param.step(), param.get(&neutral, GLOBAL));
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

pub(crate) struct VectorView {
    look: Arc<Look>,
    viewport: Entity<Viewport>,
    /// Outline the regions, as the mockup's blueprint annotations do.
    blueprint: bool,
    /// The scrubbers, in [`Scrub::ALL`]'s order.
    scrubbers: [Entity<Scrubber>; 6],
    /// The pads, in [`Pad::ALL`]'s order.
    pads: [Entity<ColorFieldState>; 2],
    /// The values each pad last showed or set, so a sync doesn't move one under the pointer.
    pads_synced: [(f32, f32); 2],
    /// The colour wheel: the global grade's hue and saturation.
    wheel: Entity<ColorFieldState>,
    wheel_synced: (f32, f32),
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
        let wheel = cx.new(|_| {
            ColorFieldState::new(
                "photolab-darkroom-color-field",
                Hsv { h: 0.0, s: 0.0, v: 1.0, a: 1.0 },
                Arc::new(CircleDomain),
                Arc::new(HueSaturationWheelModel),
            )
            .thumb_size(PUCK)
            .inside_field()
            .raster_image_prewarmed_square(PAD_SIZE)
            .enabled(false)
        });
        subscriptions.push(cx.subscribe(&wheel, |this, _, event: &ColorFieldEvent, cx| {
            if let ColorFieldEvent::ValueChanged(hsv) | ColorFieldEvent::Commit(hsv) = event {
                this.wheel_moved(hsv.h, hsv.s, cx);
            }
        }));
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
            .on_item_hover_changed(cx, |this: &mut Self, name, hovered, cx| this.look_hovered(name, hovered, cx))
            // Every press activates, the chosen look's too, so it can be applied again after edits.
            .on_activate(cx, |this: &mut Self, name, cx| this.look_chosen(name, cx))
            .spawn(cx);
        let mut view = Self {
            look: look.clone(),
            viewport,
            blueprint: false,
            scrubbers,
            pads,
            pads_synced: [(f32::NAN, f32::NAN); 2],
            wheel,
            wheel_synced: (f32::NAN, f32::NAN),
            looks,
            _subscriptions: subscriptions,
        };
        view.sync(cx);
        view
    }

    fn scrubber(&self, scrub: Scrub) -> Entity<Scrubber> {
        self.scrubbers[scrub as usize].clone()
    }

    /// A scrubber moved: write its value into the photo's adjustments (the luminance into the global
    /// grade; the others have no range).
    fn scrubbed(&mut self, scrub: Scrub, value: f32, cx: &mut Context<Self>) {
        let param = scrub.param();
        let mut adjust = self.viewport.read(cx).adjustments();
        param.set(&mut adjust, GLOBAL, value);
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
    }

    /// The pointer entered or left a look: draw the photo with its preset while over it.
    fn look_hovered(&mut self, name: &str, hovered: bool, cx: &mut Context<Self>) {
        let preset = Preset::of(name).filter(|_| hovered);
        self.viewport.update(cx, |viewport, cx| {
            let preview = preset.map(|preset| preset.apply(viewport.adjustments(), viewport.as_shot_white()));
            viewport.set_preview(preview, cx);
        });
    }

    /// A look was chosen: apply its preset to the photo.
    fn look_chosen(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(preset) = Preset::of(name) else { return };
        self.viewport.update(cx, |viewport, cx| {
            let adjust = preset.apply(viewport.adjustments(), viewport.as_shot_white());
            viewport.set_adjustments(adjust, cx);
        });
    }

    /// The wheel moved: write the hue and saturation into the global grade.
    fn wheel_moved(&mut self, hue: f32, saturation: f32, cx: &mut Context<Self>) {
        self.wheel_synced = (hue, saturation);
        let mut adjust = self.viewport.read(cx).adjustments();
        Param::GradeHue.set(&mut adjust, GLOBAL, hue);
        Param::GradeSaturation.set(&mut adjust, GLOBAL, saturation);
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
        let tint = (Param::GradeHue.get(&adjust, GLOBAL), Param::GradeSaturation.get(&adjust, GLOBAL));
        let moved = tint != self.wheel_synced;
        self.wheel_synced = tint;
        self.wheel.update(cx, |wheel, cx| {
            wheel.set_enabled(has_image, cx);
            if moved {
                wheel.set_hsv_components(tint.0, tint.1, 1.0, cx);
            }
        });
        for (scrub, scrubber) in Scrub::ALL.into_iter().zip(&self.scrubbers) {
            let param = scrub.param();
            scrubber.update(cx, |scrubber, cx| {
                scrubber.set_enabled(has_image, cx);
                let value = param.get(&adjust, GLOBAL);
                if (scrubber.value(cx) - value).abs() > f32::EPSILON {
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
    fn pad_heading(&self, title: impl IntoElement, value: String) -> Div {
        div()
            .flex()
            .justify_between()
            .gap(px(4.0))
            .text_size(px(9.0))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_color(self.muted).child(title))
            .child(div().flex_none().text_color(self.text).child(value))
    }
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
            .child(div().grid().grid_cols(2).gap(px(6.0)).children(Scrub::TONE.map(|scrub| self.scrubber(scrub))));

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

        let saturation = Param::GradeSaturation.get(&adjust, GLOBAL);
        let vector = if saturation < 0.04 {
            "NEUTRAL".to_string()
        } else {
            format!("VEC {:.0}%", saturation * 100.0)
        };
        let cell = |id: &'static str, child: Entity<Scrubber>| div().debug_selector(move || id.into()).child(child);
        // Two columns, row by row: the headings; the pad and the wheel; a scrubber under each.
        let vectors = div()
            .debug_selector(|| "photolab-darkroom-vectors".into())
            .flex_none()
            .grid()
            .grid_cols(2)
            .gap_x(px(PAD_GAP))
            .gap_y(px(6.0))
            .p(px(SECTION_INSET))
            .border_b_1()
            .border_color(palette.hairline)
            .child(
                palette
                    .pad_heading("CLARITY/TEX", format!("{:.0},{:.0}", adjust.clarity * 100.0, adjust.texture * 100.0)),
            )
            .child(palette.pad_heading("COLOR VECTOR", vector))
            .child(
                div()
                    .debug_selector(|| "photolab-darkroom-presence-pad".into())
                    .size(px(PAD_SIZE))
                    .child(self.pads[Pad::Presence as usize].clone()),
            )
            .child(
                div()
                    .debug_selector(|| "photolab-darkroom-color-pad".into())
                    .size(px(PAD_SIZE))
                    .child(self.wheel.clone()),
            )
            .child(cell("photolab-darkroom-dehaze-cell", self.scrubber(Scrub::Dehaze)))
            .child(cell("photolab-darkroom-luminance-cell", self.scrubber(Scrub::Luminance)));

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
            let (name, family, step) =
                LOOKS.get(model.index).map_or(("", "gray", 9), |(name, family, step, _)| (*name, *family, *step));
            let swatch = palette.scale(family, step);
            let index = model.index;
            let edge = if model.selected {
                palette.accent
            } else if model.state.hovered {
                palette.wire
            } else {
                palette.hairline
            };
            div()
                .debug_selector(move || format!("photolab-darkroom-look-{index}"))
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
    fn the_pads_and_scrubbers_read_the_adjustments() {
        let neutral = Adjustments::default();
        let cases: [(&str, Adjustments, PadPoint, PadPoint); 2] = [
            ("neutral", neutral, Pad::WhiteBalance.point(&neutral), (0.5, 0.5)),
            (
                "warm, magenta, clear",
                Adjustments { temperature: 12000.0, tint: 150.0, clarity: 1.0, texture: -1.0, ..neutral },
                (1.0, 0.0),
                (1.0, 1.0),
            ),
        ];
        let close = |a: PadPoint, b: PadPoint| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5;
        for (name, adjust, white, presence) in cases {
            assert!(close(Pad::WhiteBalance.point(&adjust), white), "{name}: white balance");
            assert!(close(Pad::Presence.point(&adjust), presence), "{name}: presence");
        }
        let shown = Scrub::ALL.map(|scrub| {
            let spec = scrub.spec();
            ((spec.format)(-0.38), spec.bipolar, spec.range)
        });
        assert_eq!(
            shown.clone().map(|(text, ..)| text),
            ["-0.38 EV".to_string(), "-38".into(), "-38".into(), "-38".into(), "-38".into(), "-38".into()],
            "the scrubbers read as the Develop panel's sliders"
        );
        assert!(shown.iter().all(|(_, bipolar, _)| *bipolar), "every scrubber fills from zero");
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
    fn the_wheel_and_luminance_edit_the_global_grade_and_dehaze_edits_the_photo() {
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

        // Drag the wheel from its centre most of the way out, and scrub the two pills.
        let none = gpui::Modifiers::default();
        let wheel = cx.debug_bounds("photolab-darkroom-color-pad").expect("the wheel is laid out");
        let edge = gpui::point(wheel.center().x + wheel.size.width * 0.4, wheel.center().y);
        cx.simulate_mouse_down(wheel.center(), gpui::MouseButton::Left, none);
        cx.simulate_mouse_move(edge, gpui::MouseButton::Left, none);
        cx.simulate_mouse_up(edge, gpui::MouseButton::Left, none);
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            view.scrubbed(Scrub::Luminance, 0.3, cx);
            view.scrubbed(Scrub::Dehaze, 0.25, cx);
        });
        cx.run_until_parked();
        let adjust = cx.update(|_, cx| viewport.read(cx).adjustments());
        let global = adjust.grading.global;
        assert!(global.saturation > 0.6, "the drag tints the photo: {global:?}");
        assert_eq!(global.luminance, 0.3, "the luminance scrubber edits the global grade");
        assert_eq!(adjust.grading.shadows, Tint::default(), "the other ranges are left alone");
        assert_eq!(adjust.dehaze, 0.25);

        // The wheel and the scrubber follow the global grade when the photo sets it elsewhere.
        viewport.update(cx, |viewport, cx| {
            let mut adjust = viewport.adjustments();
            adjust.grading.global = Tint { hue: 120.0, saturation: 0.5, luminance: -0.2 };
            viewport.set_adjustments(adjust, cx);
        });
        cx.run_until_parked();
        let (synced, luminance) =
            view.read_with(cx, |view, cx| (view.wheel_synced, view.scrubber(Scrub::Luminance).read(cx).value(cx)));
        assert_eq!(synced, (120.0, 0.5));
        assert!((luminance + 0.2).abs() < 1e-6, "the scrubber shows the global luminance: {luminance}");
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
            "photolab-darkroom-dehaze-cell",
            "photolab-darkroom-luminance-cell",
            "photolab-darkroom-looks",
        ] {
            let bounds = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is laid out"));
            assert!(
                bounds.left() >= inspector.left() && bounds.right() <= inspector.right(),
                "{name}: {bounds:?} within {inspector:?}"
            );
        }
    }

    #[test]
    fn each_look_sets_the_wireframes_values_on_the_photos_scales() {
        let as_shot = Some(WhiteBalance { temperature: 5000.0, tint: 4.0 });
        let edited = Adjustments { temperature: 6100.0, tint: 9.0, vibrance: 0.3, ..Default::default() };
        // (look, exposure, contrast, saturation, temperature from an as-shot 5000 K)
        let cases = [
            ("RAW Linear", 0.0, 0.0, 0.0, 5000.0),
            ("Portra 400", 0.25, -0.16, 0.12, 5750.0),
            ("CineStill 800", 0.1, 0.36, 0.16, 3800.0),
            ("Kodachrome", -0.05, 0.48, 0.26, 6100.0),
            ("Nordic Slate", 0.15, 0.28, -0.35, 4100.0),
            ("Tri-X Mono", 0.2, 0.72, -1.0, 5000.0),
        ];
        for (name, exposure, contrast, saturation, temperature) in cases {
            let got = Preset::of(name).expect("every look has a preset").apply(edited, as_shot);
            let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
            assert!(
                close(got.exposure, exposure) && close(got.contrast, contrast) && close(got.saturation, saturation),
                "{name}: {got:?}"
            );
            assert_eq!(got.temperature, temperature, "{name}");
            assert_eq!((got.tint, got.vibrance), (9.0, 0.3), "{name}: the rest of the edit is kept");
            // With no as-shot white the temperature is left as it is.
            assert_eq!(Preset::of(name).unwrap().apply(edited, None).temperature, 6100.0, "{name}");
        }
        let cool = Preset::of("CineStill 800")
            .unwrap()
            .apply(edited, Some(WhiteBalance { temperature: 2500.0, tint: 0.0 }));
        assert_eq!(cool.temperature, TEMPERATURE_RANGE.0, "held in the temperature's range");
    }

    #[test]
    fn hovering_tri_x_previews_it_and_choosing_it_applies_it() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (view, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            VectorView::new(&look, viewport, cx)
        });
        let viewport = cx.update(|_, cx| view.read(cx).viewport.clone());
        let edited = Adjustments { exposure: -0.5, contrast: 0.1, vibrance: 0.3, ..Default::default() };
        viewport.update(cx, |viewport, cx| {
            viewport.pretend_image([600, 400]);
            viewport.set_adjustments(edited, cx);
        });
        cx.simulate_resize(gpui::size(px(1000.0), px(1000.0)));
        cx.run_until_parked();
        let tile = |cx: &mut gpui::VisualTestContext, name: &str| {
            let index = LOOKS.iter().position(|(look, ..)| *look == name).expect("a look");
            const TILES: [&str; 6] = [
                "photolab-darkroom-look-0",
                "photolab-darkroom-look-1",
                "photolab-darkroom-look-2",
                "photolab-darkroom-look-3",
                "photolab-darkroom-look-4",
                "photolab-darkroom-look-5",
            ];
            cx.debug_bounds(TILES[index]).unwrap_or_else(|| panic!("{name} is laid out")).center()
        };
        let tri_x = Preset::of("Tri-X Mono").expect("Tri-X has a preset");
        let read = |cx: &mut gpui::VisualTestContext| {
            cx.read(|cx| (viewport.read(cx).preview(), viewport.read(cx).adjustments()))
        };

        // Over Tri-X: the photo is drawn with it; its own values stay.
        let at = tile(cx, "Tri-X Mono");
        cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
        cx.run_until_parked();
        let (preview, adjust) = read(cx);
        assert_eq!(preview, Some(tri_x.apply(edited, None)));
        assert_eq!(preview.map(|preview| preview.vibrance), Some(0.3), "the rest of the edit is kept");
        assert_eq!(adjust, edited, "hovering takes nothing");

        // Over another look: that one is drawn. Off the looks: nothing is previewed.
        let raw = tile(cx, "RAW Linear");
        cx.simulate_mouse_move(raw, None, gpui::Modifiers::default());
        cx.run_until_parked();
        let linear = Preset::of("RAW Linear").expect("a preset");
        assert_eq!(read(cx).0, Some(linear.apply(edited, None)));
        cx.simulate_mouse_move(gpui::point(px(10.0), px(10.0)), None, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(read(cx).0, None);

        // Choosing Tri-X applies it; choosing it again after an edit applies it again.
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        let (_, adjust) = read(cx);
        assert_eq!(adjust, tri_x.apply(edited, None));
        assert_eq!((adjust.exposure, adjust.contrast, adjust.saturation), (0.2, 0.72, -1.0));
        viewport.update(cx, |viewport, cx| {
            let mut adjust = viewport.adjustments();
            adjust.saturation = 0.0;
            viewport.set_adjustments(adjust, cx);
        });
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(read(cx).1.saturation, -1.0, "the chosen look applies again");
    }
}
