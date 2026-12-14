//! Concept 01, "Spatial canvas & HUD": the photo takes the whole workspace, and the tools float over it.
//! A glass pill at the top carries the file, a live histogram and the exposure; a legend of the canvas
//! gestures and the active mode run along the bottom.
//!
//! The key light is a target on the photo: a radial local adjustment whose edits apply within its
//! dashed edge, which follows the photo as it zooms. Its controls keep their size whatever the zoom:
//!
//! - The handle at its center: drag it to move the target, click it (or right-click) for the pie, and
//!   scroll over it to resize the target. Drag the dashed edge to resize it too. Anywhere else, a drag
//!   pans and a scroll zooms the photo.
//! - The pie: its tools around a center of ESC, which closes it, and RESET, which puts every value back
//!   to no change. Each tool shows its value.
//! - The dial, for the chosen tool: drag anywhere to turn it, the farther out the finer, or scroll to
//!   nudge it. ✕ or Esc puts the value back as it was, ✓ or Return keeps it; either returns to the
//!   target.
//!
//! The ⌘K Actions button does nothing yet.
use std::sync::Arc;

use gpui::{
    Bounds, Context, CursorStyle, Div, Entity, Hsla, IntoElement, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Render, ScrollEvent, SharedString, Subscription, Window,
    canvas, div, point, prelude::*, px,
};
use xgpui_luma::controls::button::Button;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma_look_radix::{self as radix, Accent, Badge, BadgeVariant, ButtonSize, Look, Radius};

use super::chrome::{MONO, Palette, glass, hue_look, outlined, photo_frame, tag};
use crate::engine::adjust::{EXPOSURE_RANGE, UNIT_RANGE};
use crate::engine::mask::{KEY_LIGHT_FULL, KEY_TEMPERATURE_RANGE, KeyLight};
use crate::viewport::{State, Viewport};

/// The pie's outer radius, its segments' inner radius, and the gap between segments, which also parts
/// the center's ESC and RESET halves.
const OUTER: f32 = 150.0;
const INNER: f32 = 58.0;
const GAP: f32 = 6.0;
/// The dial's radius. Its arc runs clockwise from the lower left to the lower right, through the top.
const DIAL: f32 = 110.0;
const ARC_START: f32 = 135.0;
const ARC_SWEEP: f32 = 270.0;
/// The handle's diameter, and how far from its center a press still takes it.
const HANDLE: f32 = 32.0;
const HANDLE_REACH: f32 = 22.0;
/// How far from the dashed edge a press still takes it.
const EDGE_REACH: f32 = 8.0;
/// How far a press on the handle moves before it is a drag rather than a click, as the scrubbers'.
const DRAG_THRESHOLD: f32 = 3.0;
/// The target's radius, as a fraction of the photo's shorter side.
const RADIUS_RANGE: (f32, f32) = (0.02, 1.5);
/// How far a scroll resizes the target, and how far it nudges a value: pixels for the full range.
const RESIZE_PER_PIXEL: f32 = 0.004;
const NUDGE_FULL_RANGE_PX: f32 = 600.0;

/// A tool of the radial pie: one of the key light's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Exposure,
    Temperature,
    Contrast,
    Clarity,
    Vignette,
    Saturation,
}

impl Tool {
    /// Clockwise from the upper right, as the mockup lays them out.
    const ALL: [Tool; 6] =
        [Self::Exposure, Self::Temperature, Self::Contrast, Self::Clarity, Self::Vignette, Self::Saturation];

    /// Its segment's label.
    fn label(self) -> &'static str {
        match self {
            Self::Exposure => "EXP",
            Self::Temperature => "TEMP",
            Self::Contrast => "CONT",
            Self::Clarity => "CLAR",
            Self::Vignette => "VIG",
            Self::Saturation => "SAT",
        }
    }

    /// Its name on the dial and as the active mode.
    fn name(self) -> &'static str {
        match self {
            Self::Exposure => "EXPOSURE",
            Self::Temperature => "TEMPERATURE",
            Self::Contrast => "CONTRAST",
            Self::Clarity => "CLARITY",
            Self::Vignette => "VIGNETTE",
            Self::Saturation => "SATURATION",
        }
    }

    /// The Radix scale its label and dial are drawn in.
    fn color(self, palette: &Palette) -> Hsla {
        let family = match self {
            Self::Exposure => "sky",
            Self::Temperature => "orange",
            Self::Contrast => "purple",
            Self::Clarity => "jade",
            Self::Vignette => "crimson",
            Self::Saturation => "amber",
        };
        palette.scale(family, 11)
    }

    fn range(self) -> (f32, f32) {
        match self {
            Self::Exposure => EXPOSURE_RANGE,
            Self::Temperature => KEY_TEMPERATURE_RANGE,
            _ => UNIT_RANGE,
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Temperature => 50.0,
            _ => 0.01,
        }
    }

    /// `value` held to the range and snapped to the step.
    fn snapped(self, value: f32) -> f32 {
        let (low, high) = self.range();
        ((value / self.step()).round() * self.step()).clamp(low, high)
    }

    fn get(self, key: &KeyLight) -> f32 {
        match self {
            Self::Exposure => key.exposure,
            Self::Temperature => key.temperature,
            Self::Contrast => key.contrast,
            Self::Clarity => key.clarity,
            Self::Vignette => key.vignette,
            Self::Saturation => key.saturation,
        }
    }

    fn set(self, key: &mut KeyLight, value: f32) {
        let field = match self {
            Self::Exposure => &mut key.exposure,
            Self::Temperature => &mut key.temperature,
            Self::Contrast => &mut key.contrast,
            Self::Clarity => &mut key.clarity,
            Self::Vignette => &mut key.vignette,
            Self::Saturation => &mut key.saturation,
        };
        *field = value;
    }

    /// As the Develop panel shows values: EV, a shift in kelvin, or -100 to +100.
    fn display(self, value: f32) -> String {
        match self {
            Self::Exposure => format!("{value:+.2} EV"),
            Self::Temperature => format!("{value:+.0} K"),
            _ => format!("{:+.0}", value * 100.0),
        }
    }

    /// Where on the dial's arc `value` sits, in degrees clockwise from the right: a value in the middle
    /// of the range, such as no change, is at the top.
    fn arc_angle(self, value: f32) -> f32 {
        let (low, high) = self.range();
        ARC_START + ARC_SWEEP * ((value - low) / (high - low)).clamp(0.0, 1.0)
    }

    /// The change a turn of `degrees` makes, `distance` from the dial's center: at the dial's radius a
    /// turn along the whole arc spans the range; farther out it goes finer, nearer in no coarser.
    fn turned(self, degrees: f32, distance: f32, modifiers: Modifiers) -> f32 {
        let (low, high) = self.range();
        let gearing = (DIAL / distance.max(1.0)).clamp(0.1, 1.0) * if modifiers.shift { 0.1 } else { 1.0 };
        degrees / ARC_SWEEP * (high - low) * gearing
    }

    /// The middle of its segment, in degrees clockwise from the right (y grows downward).
    fn angle(self) -> f32 {
        -60.0 + 60.0 * self as usize as f32
    }
}

/// What the pie holds at a point: a tool's segment, or one half of its center.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Tool(Tool),
    /// The center's upper half: close the pie.
    Close,
    /// The center's lower half: put every value back to no change.
    Reset,
}

impl Pick {
    /// What holds `offset` from the pie's center; `None` off the pie.
    fn at(offset: Point<Pixels>) -> Option<Pick> {
        let (x, y) = (offset.x.as_f32(), offset.y.as_f32());
        let radius = x.hypot(y);
        if radius > OUTER {
            None
        } else if radius < INNER {
            Some(if y < 0.0 { Self::Close } else { Self::Reset })
        } else {
            let index = ((y.atan2(x).to_degrees() + 60.0) / 60.0).round().rem_euclid(6.0) as usize;
            Some(Self::Tool(Tool::ALL[index]))
        }
    }
}

/// A tool's value on the dial: the key light as it was before, for ✕ to put back.
#[derive(Clone, Copy)]
struct Editing {
    tool: Tool,
    before: KeyLight,
}

/// The target in the window: its center, and its edge's radius, which follows the zoom.
#[derive(Clone, Copy)]
struct Ring {
    center: Point<Pixels>,
    radius: Pixels,
    /// Window pixels per fraction of the photo's shorter side: the target's radius is one.
    scale: Pixels,
}

/// What a press on the photo took, and what it does as the pointer moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Press {
    /// The handle: a click opens the pie, and past the threshold a drag moves the target, keeping the
    /// pointer's offset from its center.
    Handle { start: Point<Pixels>, offset: Point<Pixels>, dragging: bool },
    /// The dashed edge: resize the target.
    Edge,
    /// The dial: the pointer's angle around its center, and the value turned so far, before the step.
    Dial { angle: f32, value: f32 },
}

/// The part of the target under the pointer, for the cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hover {
    Handle,
    /// The edge, at this angle from the center.
    Edge(f32),
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> Pixels {
    px((a.x - b.x).as_f32().hypot((a.y - b.y).as_f32()))
}

/// The angle of `offset`, in degrees clockwise from the right.
fn angle_of(offset: Point<Pixels>) -> f32 {
    offset.y.as_f32().atan2(offset.x.as_f32()).to_degrees()
}

/// The turn from angle `from` to `to`, the short way round, in degrees.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

/// The resize cursor that points across the edge at `angle`.
fn edge_cursor(angle: f32) -> CursorStyle {
    match ((angle + 22.5).rem_euclid(180.0) / 45.0) as usize {
        0 => CursorStyle::ResizeLeftRight,
        1 => CursorStyle::ResizeUpLeftDownRight,
        2 => CursorStyle::ResizeUpDown,
        _ => CursorStyle::ResizeUpRightDownLeft,
    }
}

pub(crate) struct SpatialView {
    look: Arc<Look>,
    /// The key light's own hue, for its tag.
    amber: Look,
    viewport: Entity<Viewport>,
    blueprint: bool,
    actions: Entity<Button>,
    radial: Entity<Button>,
    cancel: Entity<Button>,
    keep: Entity<Button>,
    /// Whether the pie is open on the target.
    pie: bool,
    /// What of the pie is under the pointer.
    hovered: Option<Pick>,
    /// What of the target is under the pointer.
    hover: Option<Hover>,
    editing: Option<Editing>,
    press: Option<Press>,
    /// The overlay layer's bounds in the window, where the target is placed.
    layer: Bounds<Pixels>,
    _observe: Subscription,
}

impl SpatialView {
    pub fn new(look: &Arc<Look>, viewport: Entity<Viewport>, cx: &mut Context<Self>) -> Self {
        let actions = radix::Button::new("photolab-darkroom-actions")
            .look(look)
            .soft()
            .gray()
            .size(ButtonSize::One)
            .label("⌘K Actions")
            .spawn(cx);
        let radial = radix::Button::new("photolab-darkroom-radial")
            .look(look)
            .soft()
            .size(ButtonSize::One)
            .label("Radial HUD")
            .on_activate(cx, |this: &mut Self, cx| this.open_pie(cx))
            .spawn(cx);
        let round = |id: &'static str, label: &'static str| {
            radix::Button::new(id)
                .look(look)
                .soft()
                .gray()
                .radius(Radius::Full)
                .size(ButtonSize::One)
                .label(label)
        };
        let cancel = round("photolab-darkroom-dial-cancel", "✕")
            .on_activate(cx, |this: &mut Self, cx| this.cancel(cx))
            .spawn(cx);
        let keep = round("photolab-darkroom-dial-keep", "✓")
            .on_activate(cx, |this: &mut Self, cx| this.keep(cx))
            .spawn(cx);
        Self {
            look: look.clone(),
            amber: hue_look(Accent::Amber),
            blueprint: false,
            actions,
            radial,
            cancel,
            keep,
            pie: false,
            hovered: None,
            hover: None,
            editing: None,
            press: None,
            layer: Bounds::default(),
            _observe: cx.observe(&viewport, |_, _, cx| cx.notify()),
            viewport,
        }
    }

    pub fn set_blueprint(&mut self, blueprint: bool, cx: &mut Context<Self>) {
        self.blueprint = blueprint;
        cx.notify();
    }

    fn key_light(&self, cx: &Context<Self>) -> KeyLight {
        self.viewport.read(cx).adjustments().key_light
    }

    fn set_key_light(&self, key_light: KeyLight, cx: &mut Context<Self>) {
        self.viewport.update(cx, |viewport, cx| {
            let adjust = viewport.adjustments();
            viewport.set_adjustments(crate::engine::adjust::Adjustments { key_light, ..adjust }, cx);
        });
    }

    /// The target in the window; `None` with no photo.
    fn ring(&self, cx: &Context<Self>) -> Option<Ring> {
        let viewport = self.viewport.read(cx);
        let key = viewport.adjustments().key_light;
        let center = viewport.window_point(key.center)?;
        let [width, height] = viewport.shown_size()?;
        let scale = viewport.window_length(width.min(height) as f32);
        Some(Ring { center, radius: scale * key.radius, scale })
    }

    /// Open the pie on the target, unless a value is being edited.
    fn open_pie(&mut self, cx: &mut Context<Self>) {
        if self.editing.is_none() && self.ring(cx).is_some() {
            self.pie = true;
            self.hovered = None;
            cx.notify();
        }
    }

    fn close_pie(&mut self, cx: &mut Context<Self>) {
        if self.pie {
            self.pie = false;
            self.hovered = None;
            cx.notify();
        }
    }

    /// Edit `tool`'s value on the dial.
    fn edit(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.close_pie(cx);
        self.editing = Some(Editing { tool, before: self.key_light(cx) });
        cx.notify();
    }

    /// RESET: every value back to no change, the target where it is and as large.
    fn reset(&mut self, cx: &mut Context<Self>) {
        let key = self.key_light(cx);
        self.set_key_light(KeyLight { center: key.center, radius: key.radius, ..KeyLight::default() }, cx);
        self.close_pie(cx);
    }

    /// ✕: put the value back as it was, and return to the target.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.take() else { return };
        self.press = None;
        self.set_key_light(editing.before, cx);
        cx.notify();
    }

    /// ✓: keep the value, and return to the target.
    pub fn keep(&mut self, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            self.press = None;
            cx.notify();
        }
    }

    /// The Esc key: put back the value being edited, or close the pie.
    pub fn escape(&mut self, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.cancel(cx);
        } else {
            self.close_pie(cx);
        }
    }

    /// What of the target is at `position`: the handle first, then the edge.
    fn target_at(ring: &Ring, position: Point<Pixels>) -> Option<Hover> {
        let from_center = distance(position, ring.center);
        if from_center <= px(HANDLE_REACH) {
            Some(Hover::Handle)
        } else if (from_center - ring.radius).abs() <= px(EDGE_REACH) {
            Some(Hover::Edge(angle_of(position - ring.center)))
        } else {
            None
        }
    }

    /// A left press: on the open pie it picks; while a value is edited it takes the dial, wherever it
    /// lands; on the handle or the edge it takes them. Anywhere else it is left for the viewport to pan.
    fn pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(ring) = self.ring(cx) else { return };
        let position = event.position;
        if self.pie {
            match Pick::at(position - ring.center) {
                Some(Pick::Tool(tool)) => self.edit(tool, cx),
                Some(Pick::Reset) => self.reset(cx),
                Some(Pick::Close) | None => self.close_pie(cx),
            }
            cx.stop_propagation();
            return;
        }
        if let Some(editing) = self.editing {
            let value = editing.tool.get(&self.key_light(cx));
            self.press = Some(Press::Dial { angle: angle_of(position - ring.center), value });
            cx.stop_propagation();
            return;
        }
        self.press = match Self::target_at(&ring, position) {
            Some(Hover::Handle) => {
                Some(Press::Handle { start: position, offset: position - ring.center, dragging: false })
            }
            Some(Hover::Edge(_)) => Some(Press::Edge),
            None => return,
        };
        cx.stop_propagation();
        cx.notify();
    }

    /// A right press on the handle opens the pie; elsewhere it closes an open pie.
    fn right_pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(ring) = self.ring(cx) else { return };
        if Self::target_at(&ring, event.position) == Some(Hover::Handle) {
            self.open_pie(cx);
            cx.stop_propagation();
        } else if self.pie {
            self.close_pie(cx);
            cx.stop_propagation();
        }
    }

    /// A scroll over the handle resizes the target, and while a value is edited one anywhere nudges it.
    /// Others are left for the viewport to zoom.
    fn scrolled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(ring) = self.ring(cx) else { return };
        let dy = event.delta.pixel_delta(px(16.0)).y.as_f32();
        let mut key = self.key_light(cx);
        if let Some(editing) = self.editing {
            let tool = editing.tool;
            let (low, high) = tool.range();
            let fine = if event.modifiers.shift { 0.1 } else { 1.0 };
            let value = tool.get(&key) - dy * (high - low) / NUDGE_FULL_RANGE_PX * fine;
            tool.set(&mut key, tool.snapped(value));
        } else if !self.pie && Self::target_at(&ring, event.position) == Some(Hover::Handle) {
            key.radius = (key.radius * (dy * RESIZE_PER_PIXEL).exp()).clamp(RADIUS_RANGE.0, RADIUS_RANGE.1);
        } else {
            return;
        }
        self.set_key_light(key, cx);
        cx.stop_propagation();
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(ring) = self.ring(cx) else { return };
        let position = event.position;
        if self.pie {
            let hovered = Pick::at(position - ring.center);
            if hovered != self.hovered {
                self.hovered = hovered;
                cx.notify();
            }
        }
        let hover = Self::target_at(&ring, position).filter(|_| !self.pie && self.editing.is_none());
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
        let Some(press) = self.press else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.released(cx);
            return;
        }
        let mut key = self.key_light(cx);
        match press {
            Press::Handle { start, offset, dragging } => {
                if !dragging && distance(position, start) < px(DRAG_THRESHOLD) {
                    return;
                }
                self.press = Some(Press::Handle { start, offset, dragging: true });
                let Some([x, y]) = self.viewport.read(cx).photo_point(position - offset) else {
                    return;
                };
                key.center = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
            }
            Press::Edge => {
                let radius = distance(position, ring.center) / ring.scale;
                key.radius = radius.clamp(RADIUS_RANGE.0, RADIUS_RANGE.1);
            }
            Press::Dial { angle, value } => {
                let Some(editing) = self.editing else { return };
                let offset = position - ring.center;
                let from_center = offset.x.as_f32().hypot(offset.y.as_f32());
                // Too near the center, the angle means nothing.
                if from_center < HANDLE / 2.0 {
                    return;
                }
                let now = angle_of(offset);
                let tool = editing.tool;
                let (low, high) = tool.range();
                let value = (value + tool.turned(turn(angle, now), from_center, event.modifiers)).clamp(low, high);
                self.press = Some(Press::Dial { angle: now, value });
                tool.set(&mut key, tool.snapped(value));
            }
        }
        self.set_key_light(key, cx);
    }

    /// The press is over: a handle press that never moved was a click, and opens the pie.
    fn released(&mut self, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if let Press::Handle { dragging: false, .. } = press {
            self.open_pie(cx);
        }
        cx.notify();
    }

    /// The cursor the target asks for, while pressed or hovered.
    fn cursor(&self) -> Option<CursorStyle> {
        match (self.press, self.hover) {
            (Some(Press::Handle { dragging: true, .. }), _) => Some(CursorStyle::ClosedHand),
            (Some(Press::Edge), Some(Hover::Edge(angle))) | (None, Some(Hover::Edge(angle))) => {
                Some(edge_cursor(angle))
            }
            (None, Some(Hover::Handle)) => Some(CursorStyle::OpenHand),
            _ => None,
        }
    }

    /// The glass pill: the file and its state, the histogram and exposure, then the HUD buttons.
    fn pill(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let viewport = self.viewport.read(cx);
        let (status, camera): (Hsla, Option<SharedString>) = match viewport.state() {
            State::Ready { label, .. } => (palette.green, Some(label.clone())),
            State::Loading(_) => (palette.amber, Some("DECODING…".into())),
            State::Failed(_) => (palette.dim, Some("FAILED".into())),
            State::Empty => (palette.dim, None),
        };
        let name = viewport.file_name().cloned().unwrap_or_else(|| "NO FILE".into());
        let exposure = format!("{:+.2} EV", viewport.adjustments().exposure);
        let histogram = viewport.histogram().cloned();
        let group = || div().flex().items_center().gap(px(8.0));
        let row =
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(14.0))
                .py(px(6.0))
                .child(
                    group()
                        .pr(px(8.0))
                        .border_r_1()
                        .border_color(palette.hairline)
                        .child(div().size(px(8.0)).rounded_full().bg(status))
                        .child(div().text_size(px(11.0)).font_weight(gpui::FontWeight::MEDIUM).child(name))
                        .children(camera.map(|camera| {
                            div().text_size(px(10.0)).text_color(palette.dim).child(camera.to_uppercase())
                        })),
                )
                .child(
                    group()
                        .pr(px(8.0))
                        .border_r_1()
                        .border_color(palette.hairline)
                        .child(crate::histogram_view::histogram_thumbnail(&self.look, histogram))
                        .child(
                            div()
                                .w(px(64.0))
                                .flex()
                                .justify_end()
                                .text_size(px(11.0))
                                .text_color(palette.accent)
                                .child(exposure),
                        ),
                )
                .child(group().gap(px(6.0)).child(self.actions.clone()).child(self.radial.clone()));
        let pill = glass(&self.look, 999.0)
            .child(row)
            .into_element()
            .debug_selector(|| "photolab-darkroom-pill".into());
        outlined(div().rounded_full(), self.blueprint, palette.accent).child(pill)
    }

    /// A square box of `radius` around `center`, in the layer's coordinates.
    fn around(&self, center: Point<Pixels>, radius: Pixels) -> Div {
        div()
            .absolute()
            .left(center.x - self.layer.origin.x - radius)
            .top(center.y - self.layer.origin.y - radius)
            .size(radius * 2.0)
    }

    /// The target's extent on the photo: its dashed edge, and a faint circle where its edits are full.
    fn extent(&self, ring: Ring, palette: Palette) -> Div {
        let amber = palette.amber;
        let edge = if matches!(self.press, Some(Press::Edge)) || matches!(self.hover, Some(Hover::Edge(_))) {
            amber
        } else {
            amber.opacity(0.6)
        };
        let full = ring.radius * KEY_LIGHT_FULL;
        self.around(ring.center, ring.radius)
            .debug_selector(|| "photolab-darkroom-key-light-edge".into())
            .child(div().size_full().rounded_full().border_1().border_dashed().border_color(edge))
            .child(
                div()
                    .absolute()
                    .left(ring.radius - full)
                    .top(ring.radius - full)
                    .size(full * 2.0)
                    .rounded_full()
                    .border_1()
                    .border_color(amber.opacity(0.2)),
            )
    }

    /// The handle at the target's center, labelled with its point of the photo and size.
    fn handle(&self, ring: Ring, key: &KeyLight, palette: Palette) -> Div {
        let amber = palette.amber;
        let [x, y] = key.center;
        let text = format!("KEY LIGHT {:.0}%, {:.0}%  Ø {:.0}%", x * 100.0, y * 100.0, key.radius * 200.0);
        let label = tag(Badge::new(&self.amber, text).variant(BadgeVariant::Surface));
        let lit = matches!(self.hover, Some(Hover::Handle)) || matches!(self.press, Some(Press::Handle { .. }));
        self.around(ring.center, px(HANDLE / 2.0))
            .debug_selector(|| "photolab-darkroom-key-light".into())
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .bg(palette.void.opacity(if lit { 0.95 } else { 0.8 }))
                    .border_2()
                    .border_color(amber)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(if lit { 10.0 } else { 8.0 })).rounded_full().bg(amber)),
            )
            .child(
                div()
                    .absolute()
                    .top_full()
                    .mt(px(8.0))
                    .left(px(HANDLE / 2.0 - 150.0))
                    .w(px(300.0))
                    .flex()
                    .justify_center()
                    .child(label),
            )
    }

    /// The dial for the chosen tool: a thin arc with the value from no change and a thumb, open in the
    /// middle so the photo shows through, and below it a chip of the tool, its value, ✕ and ✓. While it
    /// turns, the arc fades back to leave the thumb.
    fn dial(&self, ring: Ring, editing: Editing, key: &KeyLight, palette: Palette) -> Div {
        let tool = editing.tool;
        let value = tool.get(key);
        let color = tool.color(&palette);
        let turning = matches!(self.press, Some(Press::Dial { .. }));
        let fade = if turning { 0.35 } else { 1.0 };
        let (halo, track, shown) = (palette.void.opacity(0.4 * fade), palette.wire.opacity(fade), color.opacity(fade));
        let edge = palette.void;
        let (zero, at) = (tool.arc_angle(0.0), tool.arc_angle(value));
        let radius = px(DIAL);
        let arc = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let center = bounds.center();
                let whole = (ARC_START, ARC_START + ARC_SWEEP);
                stroke_arc(window, center, radius, whole, px(4.0), halo);
                stroke_arc(window, center, radius, whole, px(1.5), track);
                stroke_arc(window, center, radius, (zero.min(at), zero.max(at)), px(2.5), shown);
                let angle = at.to_radians();
                let thumb = point(center.x + radius * angle.cos(), center.y + radius * angle.sin());
                for (size, paint) in [(px(8.0), edge), (px(6.5), color)] {
                    let mut dot = PathBuilder::fill();
                    trace_circle(&mut dot, thumb, size);
                    if let Ok(path) = dot.build() {
                        window.paint_path(path, paint);
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let chip = glass(&self.look, 999.0)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .pl(px(12.0))
                    .pr(px(4.0))
                    .py(px(4.0))
                    .text_size(px(11.0))
                    .child(div().font_weight(gpui::FontWeight::BOLD).text_color(color).child(tool.label()))
                    .child(div().w(px(72.0)).text_color(palette.text).child(tool.display(value)))
                    .child(self.cancel.clone())
                    .child(self.keep.clone()),
            )
            .into_element()
            .debug_selector(|| "photolab-darkroom-dial-chip".into());
        self.around(ring.center, radius)
            .debug_selector(|| "photolab-darkroom-dial".into())
            .child(arc)
            .child(
                div()
                    .absolute()
                    .top(radius * 2.0 + px(12.0))
                    .left(radius - px(150.0))
                    .w(px(300.0))
                    .flex()
                    .justify_center()
                    .child(chip),
            )
    }

    /// The open pie on the target: six segments around a center halved into ESC and RESET, all labelled
    /// in plain text, each tool with its value when it has one, and the hovered part lit.
    fn pie(&self, ring: Ring, key: &KeyLight, palette: Palette) -> Div {
        let hovered = self.hovered;
        let (fill, lit, edge) = (palette.void.opacity(0.88), palette.surface.opacity(0.95), palette.wire);
        let segments = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let middle = bounds.center();
                let parts = Tool::ALL.map(Pick::Tool).into_iter().chain([Pick::Close, Pick::Reset]);
                for part in parts {
                    let mut body = PathBuilder::fill();
                    trace_part(&mut body, middle, part);
                    if let Ok(path) = body.build() {
                        window.paint_path(path, if hovered == Some(part) { lit } else { fill });
                    }
                    let mut outline = PathBuilder::stroke(px(1.5));
                    trace_part(&mut outline, middle, part);
                    if let Ok(path) = outline.build() {
                        window.paint_path(path, edge);
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let label_radius = (OUTER + INNER) / 2.0;
        let text = |x: f32, y: f32, size: f32, color: Hsla, text: SharedString| {
            div()
                .absolute()
                .left(px(OUTER + x - 40.0))
                .top(px(OUTER + y - 9.0))
                .w(px(80.0))
                .h(px(18.0))
                .flex()
                .justify_center()
                .items_center()
                .text_size(px(size))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(color)
                .child(text)
        };
        let tools = Tool::ALL.into_iter().flat_map(|tool| {
            let angle = tool.angle().to_radians();
            let (x, y) = (label_radius * angle.cos(), label_radius * angle.sin());
            let value = tool.get(key);
            let shown = (value != 0.0).then(|| text(x, y + 9.0, 11.0, palette.text, tool.display(value).into()));
            [Some(text(x, y - 5.0, 14.0, tool.color(&palette), tool.label().into())), shown]
                .into_iter()
                .flatten()
        });
        let middle = INNER / 2.0;
        self.around(ring.center, px(OUTER))
            .debug_selector(|| "photolab-darkroom-pie".into())
            .child(segments)
            .children(tools)
            .child(text(0.0, -middle + 4.0, 14.0, palette.text, "ESC".into()))
            .child(text(0.0, middle - 4.0, 14.0, palette.red, "RESET".into()))
    }

    /// The layer over the photo: the target's extent, then its handle, dial or pie, and the presses and
    /// scrolls they take. It measures where it sits, and follows the pointer anywhere in the window, as
    /// the scrubbers do.
    fn overlay(&self, palette: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let key = self.key_light(cx);
        let ring = self.ring(cx);
        let cursor = self.cursor();
        let controls = ring.map(|ring| match (self.pie, self.editing) {
            (true, _) => self.pie(ring, &key, palette),
            (false, Some(editing)) => self.dial(ring, editing, &key, palette),
            (false, None) => self.handle(ring, &key, palette),
        });
        div()
            .id("photolab-darkroom-canvas-layer")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event, _, cx| this.right_pressed(event, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.pressed(event, cx)))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.scrolled(event, cx)))
            .children(ring.map(|ring| self.extent(ring, palette)))
            .children(controls)
            .child(
                canvas(
                    {
                        let entity = entity.clone();
                        move |bounds, _, cx| {
                            entity.update(cx, |this, cx| {
                                if this.layer != bounds {
                                    this.layer = bounds;
                                    cx.notify();
                                }
                            })
                        }
                    },
                    move |_, _, window, _| {
                        if let Some(cursor) = cursor {
                            window.set_window_cursor_style(cursor);
                        }
                        let moving = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase.bubble() {
                                moving.update(cx, |this, cx| this.moved(event, cx));
                            }
                        });
                        let releasing = entity.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase.bubble() {
                                releasing.update(cx, |this, cx| this.released(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    /// The canvas gestures, keyword first, and the active mode.
    fn legend(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let chip = |id: &'static str, row: Div| {
            glass(&self.look, 8.0)
                .child(row.flex().items_center().px(px(12.0)).py(px(6.0)).text_size(px(11.0)))
                .into_element()
                .debug_selector(move || id.into())
        };
        let hint = |key: &'static str, color: Hsla, text: &'static str| {
            div()
                .flex()
                .child(div().font_weight(gpui::FontWeight::BOLD).text_color(color).child(key))
                .child(div().text_color(palette.text).child(text))
        };
        let bar = || div().text_color(palette.dim).child("|");
        let (mode, color, value): (&'static str, Hsla, Option<String>) = match self.editing {
            Some(editing) => {
                let tool = editing.tool;
                (tool.name(), tool.color(&palette), Some(tool.display(tool.get(&self.key_light(cx)))))
            }
            None => ("KEY LIGHT", palette.amber, None),
        };
        let hints = match self.editing {
            Some(_) => div()
                .gap(px(12.0))
                .child(hint("DRAG", palette.accent, ": Turn Dial, Farther Is Finer"))
                .child(bar())
                .child(hint("SCROLL", palette.accent, ": Nudge"))
                .child(bar())
                .child(hint("✕ / ✓", palette.green, ": Cancel / Keep")),
            None => div()
                .gap(px(12.0))
                .child(hint("CLICK HANDLE", palette.green, ": Tools"))
                .child(bar())
                .child(hint("DRAG HANDLE", palette.amber, ": Move"))
                .child(bar())
                .child(hint("DRAG EDGE / SCROLL HANDLE", palette.amber, ": Size")),
        };
        div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(12.0))
            .flex()
            .flex_wrap()
            .justify_between()
            .items_end()
            .gap(px(8.0))
            .child(chip("photolab-darkroom-legend", hints))
            .child(chip(
                "photolab-darkroom-active-mode",
                div()
                    .gap(px(6.0))
                    .child(div().text_color(palette.text).child("ACTIVE MODE:"))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_color(color).child(mode))
                    .children(value.map(|value| div().text_color(palette.text).child(value))),
            ))
    }
}

/// Stroke the arc of `radius` around `center` between two angles, in degrees clockwise from the right.
fn stroke_arc(
    window: &mut Window,
    center: Point<Pixels>,
    radius: Pixels,
    (from, to): (f32, f32),
    width: Pixels,
    color: Hsla,
) {
    if to - from < 0.5 {
        return;
    }
    let at = |degrees: f32| {
        let angle = degrees.to_radians();
        point(center.x + radius * angle.cos(), center.y + radius * angle.sin())
    };
    let mut builder = PathBuilder::stroke(width);
    builder.move_to(at(from));
    builder.arc_to(point(radius, radius), px(0.0), to - from > 180.0, true, at(to));
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn trace_circle(builder: &mut PathBuilder, center: Point<Pixels>, radius: Pixels) {
    let (right, left) = (point(center.x + radius, center.y), point(center.x - radius, center.y));
    builder.move_to(right);
    builder.arc_to(point(radius, radius), px(0.0), false, true, left);
    builder.arc_to(point(radius, radius), px(0.0), false, true, right);
    builder.close();
}

/// Trace a part of the pie around `center`: a tool's segment, or a half of the center.
fn trace_part(builder: &mut PathBuilder, center: Point<Pixels>, part: Pick) {
    match part {
        Pick::Tool(tool) => trace_segment(builder, center, tool),
        Pick::Close | Pick::Reset => {
            // The halves part by the gap, and keep it from the segments too.
            let radius = INNER - GAP;
            let half_gap = GAP / 2.0;
            let across = px((radius * radius - half_gap * half_gap).sqrt());
            let (side, radii) = (if part == Pick::Close { -1.0 } else { 1.0 }, point(px(radius), px(radius)));
            let y = center.y + px(side * half_gap);
            let (left, right) = (point(center.x - across, y), point(center.x + across, y));
            // Clockwise from one end of the cut to the other goes over the top, or under the bottom.
            let (from, to) = if part == Pick::Close {
                (left, right)
            } else {
                (right, left)
            };
            builder.move_to(from);
            builder.arc_to(radii, px(0.0), false, true, to);
            builder.close();
        }
    }
}

/// Trace the ring segment of `tool` around `center`: 60° between the inner and outer radii, less the
/// gap on each side.
fn trace_segment(builder: &mut PathBuilder, center: Point<Pixels>, tool: Tool) {
    let at = |radius: f32, degrees: f32| {
        let angle = degrees.to_radians();
        point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()))
    };
    // The gap is a constant width, so it takes a wider angle nearer the center.
    let half_gap = |radius: f32| (GAP / 2.0 / radius).to_degrees();
    let (from, to) = (tool.angle() - 30.0, tool.angle() + 30.0);
    let (outer, inner) = (point(px(OUTER), px(OUTER)), point(px(INNER), px(INNER)));
    builder.move_to(at(OUTER, from + half_gap(OUTER)));
    builder.arc_to(outer, px(0.0), false, true, at(OUTER, to - half_gap(OUTER)));
    builder.line_to(at(INNER, to - half_gap(INNER)));
    builder.arc_to(inner, px(0.0), false, false, at(INNER, from + half_gap(INNER)));
    builder.close();
}

impl Render for SpatialView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(&self.look);
        let frame = photo_frame(&self.look, &self.viewport, self.blueprint)
            .child(self.overlay(palette, cx))
            .child(self.legend(palette, cx))
            .child(
                div()
                    .absolute()
                    .top(px(16.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(self.pill(palette, cx)),
            );
        div().size_full().p(px(12.0)).font_family(MONO).text_color(palette.text).child(frame)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{ScrollDelta, VisualTestContext};

    use super::*;

    fn spatial(app: &mut gpui::TestAppContext) -> (Entity<SpatialView>, &mut VisualTestContext) {
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (view, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| {
                let mut viewport = Viewport::new(look.clone());
                viewport.pretend_image([6000, 4000]);
                viewport
            });
            SpatialView::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(px(1400.0), px(900.0)));
        settle(&view, cx);
        (view, cx)
    }

    /// The viewport moves its camera while it is drawn; the test window draws again only when asked.
    fn settle(view: &Entity<SpatialView>, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    fn scroll(cx: &mut VisualTestContext, position: Point<Pixels>, dy: f32) {
        let delta = ScrollDelta::Pixels(point(px(0.0), px(dy)));
        cx.simulate_event(ScrollEvent { position, delta, ..Default::default() });
    }

    #[test]
    fn the_hud_floats_over_the_photo_with_the_target_on_its_point() {
        let mut app = gpui::TestAppContext::single();
        let (view, cx) = spatial(&mut app);
        let frame = cx.debug_bounds("photolab-darkroom-frame").expect("the photo frame is laid out");
        assert!(frame.size.width > px(1300.0), "the photo takes the whole workspace: {frame:?}");
        let pill = cx.debug_bounds("photolab-darkroom-pill").expect("the pill is laid out");
        assert!((pill.center().x - frame.center().x).abs() <= px(1.0), "the pill is centered: {pill:?}");
        let ring = cx.update(|_, cx| view.update(cx, |view, cx| view.ring(cx))).expect("a photo is open");
        let handle = cx.debug_bounds("photolab-darkroom-key-light").expect("the handle is laid out");
        assert!(distance(handle.center(), ring.center) <= px(1.5), "{handle:?}");
        assert_eq!(handle.size.width, px(HANDLE));
        let edge = cx.debug_bounds("photolab-darkroom-key-light-edge").expect("the edge is laid out");
        assert!((edge.size.width - ring.radius * 2.0).abs() <= px(1.0), "{edge:?} for {:?}", ring.radius);
        assert!(cx.debug_bounds("photolab-darkroom-pie").is_none(), "the pie starts closed");
        for name in ["photolab-darkroom-legend", "photolab-darkroom-active-mode"] {
            let chip = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is laid out"));
            assert!(chip.bottom() <= frame.bottom() && chip.bottom() > frame.bottom() - px(30.0), "{name}: {chip:?}");
        }
    }

    #[test]
    fn the_pie_dial_and_edge_map_points_and_turns() {
        let at = |radius: f32, degrees: f32| {
            let angle = degrees.to_radians();
            point(px(radius * angle.cos()), px(radius * angle.sin()))
        };
        // As the mockup: SAT upper left, EXP upper right, TEMP right, CONT lower right, CLAR lower left,
        // VIG left; ESC over RESET in the center.
        let laid_out = [(-120.0, Tool::Saturation), (-60.0, Tool::Exposure), (0.0, Tool::Temperature)]
            .into_iter()
            .chain([(60.0, Tool::Contrast), (120.0, Tool::Clarity), (180.0, Tool::Vignette)]);
        for (degrees, tool) in laid_out {
            for offset in [-25.0, 0.0, 25.0] {
                assert_eq!(Pick::at(at(100.0, degrees + offset)), Some(Pick::Tool(tool)), "{degrees}° {offset}°");
            }
        }
        assert_eq!(Pick::at(at(30.0, -90.0)), Some(Pick::Close));
        assert_eq!(Pick::at(at(30.0, 90.0)), Some(Pick::Reset));
        assert_eq!(Pick::at(at(OUTER + 1.0, 0.0)), None, "off the pie");

        // Turns take the short way round, across the ±180° seam too.
        for (from, to, turned) in [(0.0, 90.0, 90.0), (170.0, -170.0, 20.0), (-170.0, 170.0, -20.0), (90.0, 0.0, -90.0)]
        {
            assert_eq!(turn(from, to), turned, "{from}° to {to}°");
        }
        // A whole arc at the dial's radius spans the range; twice as far out, half; Shift a tenth.
        let none = Modifiers::none();
        assert_eq!(Tool::Exposure.turned(ARC_SWEEP, DIAL, none), 10.0);
        assert_eq!(Tool::Exposure.turned(ARC_SWEEP, DIAL * 2.0, none), 5.0);
        assert_eq!(Tool::Exposure.turned(ARC_SWEEP, DIAL / 2.0, none), 10.0, "no coarser nearer in");
        assert!((Tool::Exposure.turned(ARC_SWEEP, DIAL, Modifiers::shift()) - 1.0).abs() < 1e-5);
        assert_eq!(Tool::Contrast.arc_angle(0.0), 270.0, "no change at the top");
        assert_eq!(Tool::Temperature.arc_angle(3000.0), 405.0);

        let cursors = [
            (0.0, CursorStyle::ResizeLeftRight),
            (45.0, CursorStyle::ResizeUpLeftDownRight),
            (-90.0, CursorStyle::ResizeUpDown),
            (135.0, CursorStyle::ResizeUpRightDownLeft),
            (180.0, CursorStyle::ResizeLeftRight),
        ];
        for (angle, cursor) in cursors {
            assert_eq!(edge_cursor(angle), cursor, "at {angle}°");
        }
    }

    #[test]
    fn the_handle_moves_opens_and_sizes_the_target_and_the_edge_sizes_it() {
        let mut app = gpui::TestAppContext::single();
        let (view, cx) = spatial(&mut app);
        let viewport = cx.read(|cx| view.read(cx).viewport.clone());
        let key = |cx: &mut VisualTestContext| cx.read(|cx| viewport.read(cx).adjustments().key_light);
        let ring = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| view.update(cx, |view, cx| view.ring(cx))).expect("a photo is open")
        };
        let corner =
            |cx: &mut VisualTestContext| cx.read(|cx| viewport.read(cx).photo_point(point(px(100.0), px(100.0))));
        let none = Modifiers::none();
        let drag = |cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>| {
            cx.simulate_mouse_down(from, MouseButton::Left, none);
            cx.simulate_mouse_move(to, MouseButton::Left, none);
            cx.simulate_mouse_up(to, MouseButton::Left, none);
        };
        let start = ring(cx);
        let photo = corner(cx);

        // A click on the handle opens the pie on it.
        cx.simulate_click(start.center, none);
        settle(&view, cx);
        let pie = cx.debug_bounds("photolab-darkroom-pie").expect("a click opens the pie");
        assert!(distance(pie.center(), start.center) <= px(1.5), "{pie:?}");
        view.update(cx, |view, cx| view.escape(cx));
        settle(&view, cx);

        // Dragging the handle moves the target, and not the photo.
        drag(cx, start.center + point(px(4.0), px(2.0)), start.center + point(px(124.0), px(62.0)));
        settle(&view, cx);
        let moved = ring(cx);
        assert!(distance(moved.center, start.center + point(px(120.0), px(60.0))) <= px(1.5), "{:?}", moved.center);
        assert_eq!(corner(cx), photo);
        assert!(cx.debug_bounds("photolab-darkroom-pie").is_none(), "a drag doesn't open the pie");

        // Dragging the edge outward sizes it to the pointer.
        let edge = moved.center + point(moved.radius, px(0.0));
        drag(cx, edge, edge + point(px(40.0), px(0.0)));
        let sized = ring(cx);
        assert!(
            (sized.radius - (moved.radius + px(40.0))).abs() <= px(1.0),
            "{:?} -> {:?}",
            moved.radius,
            sized.radius
        );

        // A scroll over the handle sizes it too, and doesn't zoom the photo.
        let before = key(cx).radius;
        scroll(cx, sized.center, 50.0);
        assert!(key(cx).radius > before, "{} -> {}", before, key(cx).radius);
        assert_eq!(corner(cx), photo, "the photo didn't zoom");

        // Inside the target but off the handle, a drag pans the photo, and the target goes with it.
        let inside = sized.center - point(sized.radius * 0.5, px(0.0));
        let placed = key(cx).center;
        drag(cx, inside, inside + point(px(0.0), px(80.0)));
        assert_ne!(corner(cx), photo, "it pans");
        assert_eq!(key(cx).center, placed, "the target stays on its point of the photo");
    }

    #[test]
    fn the_dial_turns_from_anywhere_at_a_fixed_size_and_cancels_keeps_or_resets() {
        let mut app = gpui::TestAppContext::single();
        let (view, cx) = spatial(&mut app);
        let viewport = cx.read(|cx| view.read(cx).viewport.clone());
        let key = |cx: &mut VisualTestContext| cx.read(|cx| viewport.read(cx).adjustments().key_light);
        let ring = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| view.update(cx, |view, cx| view.ring(cx))).expect("a photo is open")
        };
        let none = Modifiers::none();
        let quarter_turn = |cx: &mut VisualTestContext, center: Point<Pixels>, radius: f32| {
            cx.simulate_mouse_down(center - point(px(0.0), px(radius)), MouseButton::Left, none);
            for degrees in [-60.0_f32, -30.0, 0.0] {
                let angle = degrees.to_radians();
                let at = center + point(px(radius * angle.cos()), px(radius * angle.sin()));
                cx.simulate_mouse_move(at, MouseButton::Left, none);
            }
            cx.simulate_mouse_up(center + point(px(radius), px(0.0)), MouseButton::Left, none);
        };
        let target = ring(cx);

        // A right-click on the handle opens the pie too; EXP opens its dial.
        cx.simulate_mouse_down(target.center, MouseButton::Right, none);
        settle(&view, cx);
        let angle = Tool::Exposure.angle().to_radians();
        cx.simulate_click(target.center + point(px(100.0 * angle.cos()), px(100.0 * angle.sin())), none);
        settle(&view, cx);
        assert!(cx.debug_bounds("photolab-darkroom-pie").is_none(), "picking a tool closes the pie");
        let dial = cx.debug_bounds("photolab-darkroom-dial").expect("the dial shows");
        assert_eq!(dial.size.width, px(2.0 * DIAL));
        // Its value and ✕ / ✓ sit below it, clear of the photo inside the target.
        let chip = cx.debug_bounds("photolab-darkroom-dial-chip").expect("the dial's chip shows");
        assert!(chip.top() > dial.bottom(), "{chip:?} under {dial:?}");
        assert!((chip.center().x - dial.center().x).abs() <= px(1.0), "{chip:?}");

        // A quarter turn on the dial's radius is a third of the 270° arc; twice as far out, half that.
        quarter_turn(cx, target.center, DIAL);
        let turned = key(cx).exposure;
        assert!((turned - 10.0 / 3.0).abs() <= 0.011, "{turned}");
        quarter_turn(cx, target.center, 2.0 * DIAL);
        assert!((key(cx).exposure - turned - 10.0 / 6.0).abs() <= 0.011, "{}", key(cx).exposure);
        // A scroll nudges it: here down, from the top of the range.
        let before = key(cx).exposure;
        scroll(cx, target.center + point(px(300.0), px(0.0)), 60.0);
        assert!((key(cx).exposure - before + 1.0).abs() <= 0.011, "{before} -> {}", key(cx).exposure);

        // The dial keeps its size when the photo zooms; the edge follows the photo.
        let edge = cx.debug_bounds("photolab-darkroom-key-light-edge").unwrap();
        view.update(cx, |view, _| view.editing = None);
        scroll(cx, point(px(80.0), px(500.0)), 120.0);
        view.update(cx, |view, cx| view.edit(Tool::Exposure, cx));
        settle(&view, cx);
        assert_ne!(cx.debug_bounds("photolab-darkroom-key-light-edge").unwrap().size, edge.size, "the photo zoomed");
        assert_eq!(cx.debug_bounds("photolab-darkroom-dial").unwrap().size.width, px(2.0 * DIAL));

        // Esc puts the value back as it was when the dial opened.
        let opened = key(cx).exposure;
        let center = ring(cx).center;
        quarter_turn(cx, center, DIAL);
        view.update(cx, |view, cx| view.escape(cx));
        settle(&view, cx);
        assert_eq!(key(cx).exposure, opened);
        assert!(cx.debug_bounds("photolab-darkroom-dial").is_none());
        assert!(cx.debug_bounds("photolab-darkroom-key-light").is_some(), "back to the target");

        // ✓ keeps a value; RESET puts every value back and leaves the target where and as large as it is.
        view.update(cx, |view, cx| view.edit(Tool::Vignette, cx));
        let center = ring(cx).center;
        quarter_turn(cx, center, DIAL);
        view.update(cx, |view, cx| view.keep(cx));
        assert!(key(cx).vignette > 0.6, "{}", key(cx).vignette);
        let (placed, size) = (key(cx).center, key(cx).radius);
        view.update(cx, |view, cx| view.open_pie(cx));
        settle(&view, cx);
        let center = ring(cx).center;
        cx.simulate_click(center + point(px(0.0), px(30.0)), none);
        assert_eq!(key(cx), KeyLight { center: placed, radius: size, ..KeyLight::default() });
        assert!(cx.debug_bounds("photolab-darkroom-pie").is_none(), "and closes the pie");
    }
}
