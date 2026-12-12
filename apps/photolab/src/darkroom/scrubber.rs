//! The scrubber: a Luma slider drawn as the wireframes' telemetry pill, with its label on the left, its
//! value on the right and a gauge along its bottom edge, filled from the start or, for a bipolar value,
//! from zero.
//!
//! The slider keeps the value, the keyboard steps and the change events; its template only draws. The
//! scrubber adds the gesture: a drag scrubs relative to where the press started (Shift is fine, Alt is
//! coarse) instead of jumping to the pointer, a sideways two-finger swipe over the pill scrubs the same
//! way without holding a click, a ⌘ or Ctrl click resets the default, and a double click opens a Radix
//! text field over the value for a number or a little arithmetic ([`evaluate`]). Its cursor is a compact
//! ↔ of its own ([`scrub_cursor`]): the platform's resize cursor is large enough to cover the value.
use std::sync::Arc;

use gpui::{
    App, Context, CursorImage, CursorStyle, Div, EventEmitter, Focusable, Global, IntoElement, KeyDownEvent, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollEvent, Stateful, TouchPhase,
    Window, canvas, div, point, prelude::*, px, relative, size,
};
use xgpui_luma::controls::slider::{self, Slider, SliderRenderModel, SliderTemplate, SliderTemplateHandlers, ThumbId};
use xgpui_luma::controls::textfield::TextField;
use xgpui_luma_look_radix::{self as radix, Look, TextFieldSize};

use super::chrome::{MONO, Palette, SANS};

/// The pill's height: the wireframes' compact 22 px.
const HEIGHT: f32 = 22.0;
/// Pixels a full-range scrub takes at normal speed.
const FULL_RANGE_PX: f32 = 180.0;
/// How far the pointer moves before a press becomes a scrub, so a click leaves the value alone.
const SCRUB_THRESHOLD: f32 = 2.0;
/// The math edit's width, over the value end of the pill.
const EDIT_WIDTH: f32 = 72.0;

/// The scrub cursor: a short bar with an arrowhead each way, black outlined in white like the system's
/// cursors, 12 by 7 points with its hotspot in the middle.
const SCRUB_CURSOR_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="7" viewBox="0 0 12 7">
<path d="M0.8 3.5 L3.8 0.8 V2.6 H8.2 V0.8 L11.2 3.5 L8.2 6.2 V4.4 H3.8 V6.2 Z" fill="#000" stroke="#fff" stroke-width="0.9" stroke-linejoin="round"/>
</svg>"##;

/// The scrub cursor, registered once per app.
struct ScrubCursor(CursorStyle);

impl Global for ScrubCursor {}

/// The scrubbers' cursor, registering it the first time. If its image can't be drawn, the platform's
/// resize cursor stands in.
fn scrub_cursor(cx: &mut App) -> CursorStyle {
    if let Some(cursor) = cx.try_global::<ScrubCursor>() {
        return cursor.0;
    }
    let cursor = match CursorImage::from_svg(SCRUB_CURSOR_SVG, size(px(12.0), px(7.0)), point(px(6.0), px(3.5))) {
        Ok(image) => CursorStyle::Custom(cx.register_cursor(image)),
        Err(error) => {
            log::warn!("the scrub cursor can't be drawn, so the resize cursor stands in: {error:#}");
            CursorStyle::ResizeLeftRight
        }
    };
    cx.set_global(ScrubCursor(cursor));
    cursor
}

/// What a scrubber shows and edits.
#[derive(Clone, Copy)]
pub(super) struct ScrubSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub range: (f32, f32),
    pub step: f32,
    /// The value a ⌘ or Ctrl click restores.
    pub default: f32,
    /// Fill the gauge from zero, not from the start.
    pub bipolar: bool,
    pub format: fn(f32) -> String,
    /// The value as shown, and as typed in the math edit: the value times `scale`, to `precision` places.
    pub scale: f32,
    pub precision: usize,
}

/// The value after scrubbing `dx` pixels from `start`: the full range takes [`FULL_RANGE_PX`], Shift a
/// tenth as fast, Alt ten times; snapped to the step and held in the range.
pub(crate) fn scrubbed(start: f32, dx: f32, (low, high): (f32, f32), step: f32, modifiers: Modifiers) -> f32 {
    let speed = if modifiers.shift {
        0.1
    } else if modifiers.alt {
        10.0
    } else {
        1.0
    };
    let value = start + dx * (high - low) / FULL_RANGE_PX * speed;
    let snapped = if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    };
    snapped.clamp(low, high)
}

/// The math edit's result, in the units it shows: a number (`65`), a change to `current` (`+12`,
/// `-0.35`, `*1.5`, `/2`), or arithmetic (`25 + 10`, `(80 - 20) / 2`). A trailing unit (`EV`, `%`) is
/// ignored. `None` for anything else, or a result that is not finite.
pub(crate) fn evaluate(input: &str, current: f32) -> Option<f32> {
    let text = input.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == '%' || c == '°').trim();
    let value = match text.as_bytes().first()? {
        b'*' | b'/' => {
            let operand = Expression::parse(&text[1..])?;
            if text.starts_with('*') {
                f64::from(current) * operand
            } else {
                f64::from(current) / operand
            }
        }
        b'+' | b'-' if text[1..].trim().parse::<f64>().is_ok() => f64::from(current) + Expression::parse(text)?,
        _ => Expression::parse(text)?,
    };
    let value = value as f32;
    value.is_finite().then_some(value)
}

/// A recursive-descent reader of `+ - * /`, parentheses, signs and decimal numbers.
struct Expression<'a> {
    rest: &'a str,
}

impl<'a> Expression<'a> {
    fn parse(text: &'a str) -> Option<f64> {
        let mut expression = Expression { rest: text };
        let value = expression.sum()?;
        expression.rest.trim().is_empty().then_some(value)
    }

    fn eat(&mut self, symbol: char) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(rest) = self.rest.strip_prefix(symbol) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.eat('+') {
                value += self.product()?;
            } else if self.eat('-') {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.factor()?;
        loop {
            if self.eat('*') {
                value *= self.factor()?;
            } else if self.eat('/') {
                value /= self.factor()?;
            } else {
                return Some(value);
            }
        }
    }

    fn factor(&mut self) -> Option<f64> {
        if self.eat('-') {
            return self.factor().map(|value| -value);
        }
        if self.eat('+') {
            return self.factor();
        }
        if self.eat('(') {
            let value = self.sum()?;
            return self.eat(')').then_some(value);
        }
        self.rest = self.rest.trim_start();
        let end = self.rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(self.rest.len());
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number.parse().ok()
    }
}

pub(super) enum ScrubberEvent {
    /// The value moved, by a scrub, a reset or the keyboard.
    Changed(f32),
}

/// A press on the pill: where it started, the value then, and whether it has become a scrub.
struct Press {
    x: Pixels,
    value: f32,
    scrubbing: bool,
}

/// A two-finger swipe that started on the pill: the value then, how far it has gone across, and
/// whether it runs across (scrubs) or down (left to the inspector's scroll), decided by its first move.
struct Swipe {
    value: f32,
    dx: f32,
    across: Option<bool>,
}

pub(super) struct Scrubber {
    spec: ScrubSpec,
    look: Arc<Look>,
    slider: Slider,
    enabled: bool,
    press: Option<Press>,
    swipe: Option<Swipe>,
    /// The math edit, while it is open.
    edit: Option<TextField>,
    cursor: CursorStyle,
}

impl EventEmitter<ScrubberEvent> for Scrubber {}

impl Scrubber {
    pub fn new(spec: ScrubSpec, look: &Arc<Look>, enabled: bool, cx: &mut Context<Self>) -> Self {
        let palette = Palette::new(look);
        let slider = slider::new(spec.id)
            .range(spec.range.0..spec.range.1)
            .step(spec.step)
            .value(spec.default)
            .enabled(enabled)
            .motion_enabled(false)
            .template(Arc::new(PillTemplate { spec, palette }))
            .on_value_changed(cx, |_: &mut Self, _, value, cx| cx.emit(ScrubberEvent::Changed(value)))
            .spawn(cx);
        let cursor = scrub_cursor(cx);
        Self { spec, look: look.clone(), slider, enabled, press: None, swipe: None, edit: None, cursor }
    }

    pub fn value(&self, cx: &App) -> f32 {
        self.slider.read(cx).value()
    }

    /// Show `value` without emitting a change: for syncing from the photo.
    pub fn set_value(&mut self, value: f32, cx: &mut Context<Self>) {
        self.slider.update(cx, |slider, cx| slider.set_value(f64::from(value), cx));
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.press = None;
            self.swipe = None;
            self.edit = None;
            self.slider.update(cx, |slider, cx| slider.set_enabled(enabled, cx));
        }
    }

    /// A trackpad scroll over the pill. A sideways swipe scrubs as a drag does, by how far the fingers
    /// have gone, at the modifiers' speed; a swipe that starts downward is left for the inspector to
    /// scroll. Only a swipe that starts on the pill counts, so the momentum after it, and a mouse wheel,
    /// which have no start, change nothing.
    fn swiped(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if !self.enabled || self.edit.is_some() || self.press.is_some() {
            return;
        }
        match event.touch_phase {
            TouchPhase::Started => {
                self.swipe = Some(Swipe { value: self.value(cx), dx: 0.0, across: None });
            }
            TouchPhase::Moved => {
                let Some(swipe) = self.swipe.as_mut() else { return };
                let delta = event.delta.pixel_delta(px(16.0));
                let (dx, dy) = (delta.x.as_f32(), delta.y.as_f32());
                if swipe.across.is_none() && (dx != 0.0 || dy != 0.0) {
                    swipe.across = Some(dx.abs() > dy.abs());
                }
                let Some(swipe) = self.swipe.as_mut().filter(|swipe| swipe.across == Some(true)) else {
                    return;
                };
                swipe.dx += dx;
                let value = scrubbed(swipe.value, swipe.dx, self.spec.range, self.spec.step, event.modifiers);
                cx.stop_propagation();
                self.scrub_to(value, cx);
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let Some(swipe) = self.swipe.take() else { return };
                // The system took a cancelled swipe: put the value back as it was.
                if swipe.across == Some(true) && event.touch_phase == TouchPhase::Cancelled {
                    self.scrub_to(swipe.value, cx);
                }
            }
        }
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled || self.edit.is_some() {
            return;
        }
        if event.click_count == 2 {
            self.press = None;
            self.open_edit(window, cx);
            return;
        }
        if event.modifiers.platform || event.modifiers.control {
            self.scrub_to(self.spec.default, cx);
            return;
        }
        self.press = Some(Press { x: event.position.x, value: self.value(cx), scrubbing: false });
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.press.is_some() && event.pressed_button.is_none() {
            // The button came up without a release reaching us: the press is over.
            self.released(cx);
            return;
        }
        let Some(press) = self.press.as_mut() else { return };
        let dx = (event.position.x - press.x).as_f32();
        if !press.scrubbing {
            if dx.abs() < SCRUB_THRESHOLD {
                return;
            }
            press.scrubbing = true;
        }
        let Some(press) = self.press.as_ref() else { return };
        let value = scrubbed(press.value, dx, self.spec.range, self.spec.step, event.modifiers);
        self.scrub_to(value, cx);
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if self.press.take().is_some() {
            cx.notify();
        }
    }

    /// Open the math edit over the value, holding the value as shown and selected for replacing.
    fn open_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.value(cx) * self.spec.scale;
        let field = radix::TextField::new(format!("{}-edit", self.spec.id))
            .look(&self.look)
            .size(TextFieldSize::One)
            .compact()
            .value(format!("{shown:.*}", self.spec.precision))
            .on_submit(cx, |this: &mut Self, _, cx| this.close_edit(true, cx))
            .on_focus_changed(cx, |this: &mut Self, focused, cx| {
                if !focused {
                    this.close_edit(true, cx);
                }
            })
            .spawn(cx);
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.select_all(cx));
        self.edit = Some(field);
        cx.notify();
    }

    /// Close the math edit, applying what it holds when `apply` and it reads as a value.
    fn close_edit(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(field) = self.edit.take() else { return };
        if apply {
            let text = field.read(cx).value();
            let scale = self.spec.scale;
            if let Some(shown) = evaluate(&text, self.value(cx) * scale) {
                self.scrub_to((shown / scale).clamp(self.spec.range.0, self.spec.range.1), cx);
            }
        }
        cx.notify();
    }

    fn scrub_to(&mut self, value: f32, cx: &mut Context<Self>) {
        if (value - self.value(cx)).abs() > f32::EPSILON {
            self.set_value(value, cx);
            cx.emit(ScrubberEvent::Changed(self.value(cx)));
        }
    }
}

impl Render for Scrubber {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let (cursor, pressed) = (self.cursor, self.press.is_some());
        div()
            .relative()
            .w_full()
            .when(self.enabled, |pill| pill.cursor(cursor))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, window, cx| this.pressed(event, window, cx)))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.swiped(event, cx)))
            // Before the field, which takes Escape for itself.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.edit.is_some() && event.keystroke.key == "escape" {
                    this.close_edit(false, cx);
                    cx.stop_propagation();
                }
            }))
            // Follow the pointer anywhere in the window while pressed, as the slider does for its track.
            // Listen whenever the pill is enabled, not only from the frame after a press: a trackpad tap
            // sends its release with the press, before that frame is drawn.
            .when(self.enabled, |pill| {
                pill.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            // A scrub keeps its cursor when the pointer leaves the pill.
                            if pressed {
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
                    .absolute(),
                )
            })
            .child(self.slider.clone())
            .children(self.edit.clone().map(|field| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(1.0))
                    .w(px(EDIT_WIDTH))
                    .flex()
                    .items_center()
                    .child(field)
            }))
    }
}

/// The pill the slider draws: label, value and gauge, from the slider's own value and state.
struct PillTemplate {
    spec: ScrubSpec,
    palette: Palette,
}

impl SliderTemplate for PillTemplate {
    fn render(
        &self,
        model: &SliderRenderModel<'_>,
        handlers: SliderTemplateHandlers,
        primary_thumb_id: ThumbId,
        _: &mut Window,
        _: &mut App,
    ) -> Stateful<Div> {
        let palette = self.palette;
        let position = model
            .thumbs
            .iter()
            .find(|thumb| thumb.id == primary_thumb_id)
            .or_else(|| model.thumbs.first())
            .map_or(0.0, |thumb| thumb.position)
            .clamp(0.0, 1.0);
        let (start, end) = (model.range.start, model.range.end);
        let value = start + position * (end - start);
        let zero = if self.spec.bipolar && end > start {
            ((0.0 - start) / (end - start)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let edge = if model.enabled && (model.state.hovered || model.state.focused) {
            palette.wire
        } else {
            palette.hairline
        };
        let gauge = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(2.0))
            .bg(gpui::white().opacity(0.04))
            .when(self.spec.bipolar, |gauge| {
                gauge.child(div().absolute().bottom_0().left(relative(zero)).w(px(1.0)).h(px(3.0)).bg(palette.dim))
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(position.min(zero)))
                    .w(relative((position - zero).abs()))
                    .bg(palette.accent.opacity(0.85)),
            );
        div()
            .id(model.id.clone())
            .relative()
            .w_full()
            .h(px(HEIGHT))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(8.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(edge)
            .bg(palette.surface)
            .overflow_hidden()
            .font_family(MONO)
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(palette.text)
            .when(!model.enabled, |pill| pill.opacity(0.45).text_color(palette.dim))
            .on_hover(handlers.hover)
            .child(
                div()
                    .font_family(SANS)
                    .text_size(px(10.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(palette.muted)
                    .child(self.spec.label),
            )
            .child(div().whitespace_nowrap().child((self.spec.format)(value)))
            .child(gauge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point};

    #[test]
    fn a_scrub_moves_relative_to_the_press_at_the_modifiers_speed() {
        let unit = (-1.0, 1.0);
        let none = Modifiers::default();
        let shift = Modifiers { shift: true, ..none };
        let alt = Modifiers { alt: true, ..none };
        let cases: [(&str, f32, f32, Modifiers, f32); 6] = [
            ("18 px is a tenth of the range", 0.0, 18.0, none, 0.2),
            ("leftward from a start", 0.5, -9.0, none, 0.4),
            ("Shift is a tenth as fast", 0.0, 18.0, shift, 0.02),
            ("Alt is ten times as fast, held at the end", 0.0, 18.0, alt, 1.0),
            ("snapped to the step", 0.0, 1.0, none, 0.01),
            ("held at the start", -0.9, -90.0, none, -1.0),
        ];
        for (name, start, dx, modifiers, want) in cases {
            let got = scrubbed(start, dx, unit, 0.01, modifiers);
            assert!((got - want).abs() < 1e-4, "{name}: {got}");
        }
    }

    #[test]
    fn the_math_edit_reads_numbers_changes_and_arithmetic() {
        let cases: [(&str, Option<f32>); 13] = [
            ("65", Some(65.0)),
            (" 0.5 EV ", Some(0.5)),
            ("38%", Some(38.0)),
            ("+12", Some(22.0)),
            ("-0.35", Some(9.65)),
            ("*1.5", Some(15.0)),
            ("/4", Some(2.5)),
            ("25 + 10", Some(35.0)),
            ("(80 - 20) / 2", Some(30.0)),
            ("-(2 * 3)", Some(-6.0)),
            ("/0", None),
            ("abc", None),
            ("2 +", None),
        ];
        for (input, want) in cases {
            let got = evaluate(input, 10.0);
            assert!(
                match (got, want) {
                    (Some(got), Some(want)) => (got - want).abs() < 1e-4,
                    (got, want) => got == want,
                },
                "{input:?}: {got:?}, want {want:?}"
            );
        }
    }

    #[test]
    fn every_scrubber_shares_one_registered_scrub_cursor() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let spec = |id| ScrubSpec {
            id,
            label: "EXP",
            range: (-1.0, 1.0),
            step: 0.01,
            default: 0.0,
            bipolar: true,
            format: |value| format!("{value:+.2}"),
            scale: 1.0,
            precision: 2,
        };
        let look = crate::darkroom::darkroom_look();
        let (first, cx) = app.add_window_view(|_, cx| Scrubber::new(spec("first"), &look, true, cx));
        let second = cx.update(|_, cx| cx.new(|cx| Scrubber::new(spec("second"), &look, true, cx)));
        let cursors = cx.update(|_, cx| (first.read(cx).cursor, second.read(cx).cursor));
        assert!(matches!(cursors.0, CursorStyle::Custom(_)), "the compact cursor, not the platform's: {cursors:?}");
        assert_eq!(cursors.0, cursors.1, "registered once and shared");
    }

    #[test]
    fn dragging_the_pill_scrubs_and_a_command_click_resets() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let spec = ScrubSpec {
            id: "test-scrubber",
            label: "EXP",
            range: (-1.0, 1.0),
            step: 0.01,
            default: 0.0,
            bipolar: true,
            format: |value| format!("{value:+.2}"),
            scale: 1.0,
            precision: 2,
        };
        let (scrubber, cx) =
            app.add_window_view(|_, cx| Scrubber::new(spec, &crate::darkroom::darkroom_look(), true, cx));
        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|_, cx| {
            let changes = changes.clone();
            cx.subscribe(&scrubber, move |_, event: &ScrubberEvent, _| {
                let ScrubberEvent::Changed(value) = event;
                changes.borrow_mut().push(*value);
            })
            .detach();
        });
        cx.simulate_resize(gpui::size(px(200.0), px(40.0)));
        cx.run_until_parked();
        let none = Modifiers::default();
        let at = point(px(100.0), px(10.0));
        cx.simulate_mouse_down(at, MouseButton::Left, none);
        cx.simulate_mouse_move(point(px(101.0), px(10.0)), MouseButton::Left, none);
        assert!(changes.borrow().is_empty(), "a 1 px wobble is still a click");
        // Past the pill's right edge: the scrub follows the pointer out of the control.
        cx.simulate_mouse_move(point(px(136.0), px(10.0)), MouseButton::Left, none);
        cx.simulate_mouse_up(point(px(136.0), px(10.0)), MouseButton::Left, none);
        let value = cx.read(|cx| scrubber.read(cx).value(cx));
        assert!((value - 0.4).abs() < 1e-4, "36 px is a fifth of the range: {value}");
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers { platform: true, ..none });
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers { platform: true, ..none });
        assert_eq!(cx.read(|cx| scrubber.read(cx).value(cx)), 0.0, "⌘-click restores the default");
        assert_eq!(changes.borrow().last().copied(), Some(0.0));

        // A double click opens the math edit; Enter applies it, Escape leaves the value alone.
        let double_click = |cx: &mut gpui::VisualTestContext| {
            cx.simulate_event(MouseDownEvent {
                position: at,
                modifiers: none,
                button: MouseButton::Left,
                click_count: 2,
                first_mouse: false,
            });
            cx.simulate_mouse_up(at, MouseButton::Left, none);
            cx.run_until_parked();
        };
        double_click(cx);
        assert!(cx.read(|cx| scrubber.read(cx).edit.is_some()), "a double click opens the edit");
        cx.simulate_input("+0.25 * 2");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.read(|cx| scrubber.read(cx).edit.is_none()), "Enter closes the edit");
        let value = cx.read(|cx| scrubber.read(cx).value(cx));
        assert!((value - 0.5).abs() < 1e-4, "the typed arithmetic is applied: {value}");
        double_click(cx);
        cx.simulate_input("-1");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.read(|cx| scrubber.read(cx).edit.is_none()), "Escape closes the edit");
        assert_eq!(cx.read(|cx| scrubber.read(cx).value(cx)), value, "and leaves the value alone");
    }

    #[test]
    fn a_sideways_swipe_scrubs_and_a_downward_one_or_momentum_does_not() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let spec = ScrubSpec {
            id: "test-scrubber",
            label: "EXP",
            range: (-1.0, 1.0),
            step: 0.01,
            default: 0.0,
            bipolar: true,
            format: |value| format!("{value:+.2}"),
            scale: 1.0,
            precision: 2,
        };
        let (scrubber, cx) =
            app.add_window_view(|_, cx| Scrubber::new(spec, &crate::darkroom::darkroom_look(), true, cx));
        cx.simulate_resize(gpui::size(px(200.0), px(40.0)));
        cx.run_until_parked();
        let at = point(px(100.0), px(10.0));
        let none = Modifiers::default();
        let scroll = |cx: &mut gpui::VisualTestContext, phase, (dx, dy): (f32, f32), modifiers| {
            cx.simulate_event(gpui::ScrollEvent {
                position: at,
                delta: gpui::ScrollDelta::Pixels(point(px(dx), px(dy))),
                modifiers,
                touch_phase: phase,
                source: gpui::ScrollSource::Pointer,
            });
        };
        let value = |cx: &mut gpui::VisualTestContext| cx.read(|cx| scrubber.read(cx).value(cx));
        // (what, the swipe's moves after its start, its end, the value after, from 0)
        type Case<'a> = (&'a str, &'a [(f32, f32)], Modifiers, TouchPhase, f32);
        let cases: [Case; 5] = [
            ("36 px across is a fifth of the range", &[(20.0, 1.0), (16.0, -2.0)], none, TouchPhase::Ended, 0.4),
            ("leftward", &[(-9.0, 0.0), (-9.0, 0.0)], none, TouchPhase::Ended, -0.2),
            (
                "Shift adds up small moves finely",
                &[(1.8, 0.0); 10],
                Modifiers { shift: true, ..none },
                TouchPhase::Ended,
                0.02,
            ),
            (
                "a swipe that starts downward scrolls the inspector",
                &[(0.0, 12.0), (30.0, 0.0)],
                none,
                TouchPhase::Ended,
                0.0,
            ),
            ("a cancelled swipe puts the value back", &[(36.0, 0.0)], none, TouchPhase::Cancelled, 0.0),
        ];
        for (name, moves, modifiers, end, want) in cases {
            scrubber.update(cx, |scrubber, cx| scrubber.set_value(0.0, cx));
            scroll(cx, TouchPhase::Started, (0.0, 0.0), modifiers);
            for delta in moves {
                scroll(cx, TouchPhase::Moved, *delta, modifiers);
            }
            scroll(cx, end, (0.0, 0.0), modifiers);
            assert!((value(cx) - want).abs() < 1e-4, "{name}: {}", value(cx));
            assert!(cx.read(|cx| scrubber.read(cx).swipe.is_none()), "{name}: the swipe is over");
        }
        // Momentum after a swipe, and a mouse wheel, arrive with no start: nothing moves.
        scrubber.update(cx, |scrubber, cx| scrubber.set_value(0.0, cx));
        scroll(cx, TouchPhase::Moved, (40.0, 0.0), none);
        assert_eq!(value(cx), 0.0, "momentum does not scrub");
    }

    #[test]
    fn a_tap_releases_even_when_its_release_comes_before_the_next_frame() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let spec = ScrubSpec {
            id: "test-scrubber",
            label: "EXP",
            range: (-1.0, 1.0),
            step: 0.01,
            default: 0.0,
            bipolar: true,
            format: |value| format!("{value:+.2}"),
            scale: 1.0,
            precision: 2,
        };
        let (scrubber, cx) =
            app.add_window_view(|_, cx| Scrubber::new(spec, &crate::darkroom::darkroom_look(), true, cx));
        cx.simulate_resize(gpui::size(px(200.0), px(40.0)));
        cx.run_until_parked();
        let none = Modifiers::default();
        let at = point(px(100.0), px(10.0));
        // A trackpad tap: the press and the release arrive together, with no frame drawn between them.
        cx.update(|window, cx| {
            let down = MouseDownEvent {
                position: at,
                modifiers: none,
                button: MouseButton::Left,
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent { position: at, modifiers: none, button: MouseButton::Left, click_count: 1 };
            window.dispatch_event(gpui::InputEvent::to_platform_input(down), cx);
            window.dispatch_event(gpui::InputEvent::to_platform_input(up), cx);
        });
        cx.run_until_parked();
        assert!(cx.read(|cx| scrubber.read(cx).press.is_none()), "the tap is released");
        // So the pointer moving afterwards, with no button down, leaves the value alone.
        cx.simulate_mouse_move(point(px(160.0), px(10.0)), None, none);
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| scrubber.read(cx).value(cx)), 0.0, "a hover after a tap does not scrub");
    }
}
