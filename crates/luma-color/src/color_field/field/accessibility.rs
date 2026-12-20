use super::state::{ColorFieldEvent, ColorFieldState};
use crate::color_field::model::ColorFieldModelKind;
use crate::color_slider::color_spec::Hsv;
use gpui::{
    App, Context, Div, Entity, Focusable, Role, Stateful, Window,
    accesskit::{Action, ActionData},
    div,
    prelude::*,
    relative,
};
use xgpui_luma::infra::label::UiText;

#[derive(Default)]
pub(super) struct Accessibility {
    name: Option<UiText>,
    labels: Option<[UiText; 2]>,
    value: Option<Box<dyn Fn(Hsv) -> UiText>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    First,
    Second,
}

struct Adjustment {
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    scale: f32,
}

impl ColorFieldState {
    /// Accessible name of the field, resolved in the current language.
    pub fn aria_label(mut self, name: impl Into<UiText>) -> Self {
        self.accessibility.name = Some(name.into());
        self
    }

    /// Accessible names in model order. The first dimension runs left to right
    /// and the second bottom to top before rotation. Wheels use hue and radius.
    pub fn axis_labels(mut self, first: impl Into<UiText>, second: impl Into<UiText>) -> Self {
        self.accessibility.labels = Some([first.into(), second.into()]);
        self
    }

    /// Describe the current color for assistive technology in the application's language.
    pub fn value_text<T: Into<UiText>>(mut self, text: impl Fn(Hsv) -> T + 'static) -> Self {
        self.accessibility.value = Some(Box::new(move |hsv| text(hsv).into()));
        self
    }

    pub(super) fn accessible_root(&self, root: Stateful<Div>, field: &Entity<Self>, cx: &App) -> Stateful<Div> {
        root.role(Role::Group)
            .when_some(self.accessibility.name.as_ref(), |node, name| node.aria_label(name.resolve(cx)))
            .when_some(self.accessibility.value.as_ref(), |node, text| node.aria_value(text(self.hsv).resolve(cx)))
            .when(self.disabled, |node| node.a11y_synthetic_children(|tree| tree.parent_node().set_disabled()))
            .child(self.axis_node(Axis::First, field, cx))
            .child(self.axis_node(Axis::Second, field, cx))
    }

    // Give each action its own accessibility target without adding keyboard Tab stops.
    fn axis_node(&self, axis: Axis, field: &Entity<Self>, cx: &App) -> Stateful<Div> {
        let index = axis as usize;
        let range = self.adjustment(axis);
        let mut node = div()
            .id(("field-channel", index))
            .absolute()
            .left_0()
            .w_full()
            .h(relative(0.5))
            .top(relative(index as f32 * 0.5))
            .role(Role::Slider)
            .when_some(self.accessibility.labels.as_ref(), |node, labels| node.aria_label(labels[index].resolve(cx)))
            .aria_numeric_value(range.value.into())
            .aria_min_numeric_value(range.min.into())
            .aria_max_numeric_value(range.max.into())
            .aria_numeric_value_step(range.step.into());
        if self.disabled {
            return node.a11y_synthetic_children(|tree| tree.parent_node().set_disabled());
        }
        for action in [Action::Focus, Action::Increment, Action::Decrement, Action::SetValue] {
            let field = field.downgrade();
            node = node.on_a11y_action(action, move |data, window, cx| {
                let _ = field.update(cx, |state, cx| state.axis_action(axis, action, data, window, cx));
            });
        }
        node
    }

    fn adjustment(&self, axis: Axis) -> Adjustment {
        use ColorFieldModelKind::*;
        let kind = self.model.kind();
        let (value, scale) = match (kind, axis) {
            (HueSaturationWheel | HsAtValue | HvAtSaturation | HueSaturationLightness, Axis::First) => {
                (self.hsv.h, 360.)
            }
            (HueSaturationWheel, Axis::Second) => (self.hsv.s * 100., 100.),
            _ => {
                let (u, v) = self.model.uv_from_hsv(&self.hsv);
                let fraction = if axis == Axis::First { u } else { 1. - v };
                (fraction * 100., 100.)
            }
        };
        let (min, max) = self.axis_limits(axis);
        Adjustment {
            value,
            min: (min * scale).min(value),
            max: (max * scale).max(value),
            step: self.keyboard_step * scale,
            scale,
        }
    }

    // Intersect the triangle with a line through the current color. Moving one
    // channel along that line must leave the other channel unchanged.
    fn axis_limits(&self, axis: Axis) -> (f32, f32) {
        if self.domain.is_rect() || self.domain.is_circle() {
            return (0., 1.);
        }
        let points = self.domain.outline_points();
        let [a, b, c] = points.as_slice() else { return (0., 1.) };
        let coordinates = |(u, v): (f32, f32)| if axis == Axis::First { (u, v) } else { (1. - v, u) };
        let (current, fixed) = coordinates(self.model.uv_from_hsv(&self.hsv));
        let (mut min, mut max) = (current, current);
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let (x0, y0) = coordinates(*p);
            let (x1, y1) = coordinates(*q);
            if y0 == y1 {
                continue;
            }
            let t = (fixed - y0) / (y1 - y0);
            if (0.0..=1.0).contains(&t) {
                let x = x0 + t * (x1 - x0);
                min = min.min(x);
                max = max.max(x);
            }
        }
        (min, max)
    }

    fn axis_action(
        &mut self,
        axis: Axis,
        action: Action,
        data: Option<&ActionData>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.is_interaction_active() {
            return;
        }
        if action == Action::Focus {
            self.focus_handle(cx).focus(window, cx);
            return;
        }
        let range = self.adjustment(axis);
        let value = match (action, data) {
            (Action::Increment, _) => range.value + range.step,
            (Action::Decrement, _) => range.value - range.step,
            (Action::SetValue, Some(ActionData::NumericValue(value))) if value.is_finite() => *value as f32,
            _ => return,
        }
        .clamp(range.min, range.max);
        if (value - range.value).abs() <= f32::EPSILON {
            return;
        }

        let mut next = self.hsv;
        if self.model.kind() == ColorFieldModelKind::HueSaturationWheel {
            // An angle can be set even when the radius is zero.
            match axis {
                Axis::First => next.h = value,
                Axis::Second => next.s = value / range.scale,
            }
        } else {
            let mut uv = self.model.uv_from_hsv(&self.hsv);
            match axis {
                Axis::First => uv.0 = value / range.scale,
                Axis::Second => uv.1 = 1. - value / range.scale,
            }
            self.model.apply_uv(&mut next, self.domain.clamp_uv(uv));
        }
        let before = self.hsv;
        self.set_hsv(next, cx);
        if self.hsv != before {
            cx.emit(ColorFieldEvent::ValueChanged(self.hsv));
            cx.emit(ColorFieldEvent::Commit(self.hsv));
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{Element, TestAppContext, accesskit::Node};
    use std::{cell::RefCell, rc::Rc};
    use xgpui_luma::infra::popup_placement::{LayoutDirection, set_layout_direction, layout_direction};

    fn info(element: Stateful<Div>) -> Node {
        let mut node = Node::new(element.a11y_role().unwrap());
        element.write_a11y_info(&mut node);
        node
    }

    const START: Hsv = Hsv { h: 210., s: 0.5, v: 0.5, a: 0.7 };

    #[test]
    fn localized_axes_adjust_independently_and_commit_once_per_change() {
        let mut app = TestAppContext::single();
        let (field, cx) = app.add_window_view(|_, _| {
            ColorFieldState::saturation_value_triangle("private", START, 16.)
                .aria_label(UiText::localized(|cx| match layout_direction(cx) {
                    LayoutDirection::LeftToRight => "Triangle".into(),
                    LayoutDirection::RightToLeft => "مثلث".into(),
                }))
                .axis_labels("S", "V")
                .value_text(|hsv| format!("{}%", hsv.s * 100.))
        });
        let log = Rc::new(RefCell::new(Vec::new()));
        let events = log.clone();
        let _sub = cx.update(|_, cx| {
            cx.subscribe(&field, move |_, event: &ColorFieldEvent, _| events.borrow_mut().push(event.clone()))
        });
        for (direction, label) in [(LayoutDirection::LeftToRight, "Triangle"), (LayoutDirection::RightToLeft, "مثلث")]
        {
            cx.update(|_, cx| {
                set_layout_direction(direction, cx);
                let state = field.read(cx);
                let group = info(state.accessible_root(div().id("test"), &field, cx));
                assert_eq!(group.role(), Role::Group);
                assert_eq!(group.label(), Some(label));
                assert_eq!(group.value(), Some("50%"));
                let first = info(state.axis_node(Axis::First, &field, cx));
                assert_eq!(first.role(), Role::Slider);
                assert_eq!(first.label(), Some("S"));
                assert_eq!(first.min_numeric_value(), Some(25.));
                assert_eq!(first.max_numeric_value(), Some(75.));
                assert_eq!(first.numeric_value(), Some(50.));
                assert_eq!(first.numeric_value_step(), Some(1.));
                for action in [Action::Increment, Action::Decrement, Action::SetValue, Action::Focus] {
                    assert!(first.supports_action(action));
                }
            });
        }
        cx.update(|window, cx| {
            field.update(cx, |state, cx| {
                state.axis_action(Axis::First, Action::Focus, None, window, cx);
                assert!(state.focus_handle(cx).is_focused(window));
                state.axis_action(Axis::First, Action::SetValue, Some(&ActionData::NumericValue(100.)), window, cx);
                assert_eq!(state.hsv, Hsv { s: 0.75, ..START });
                let second = info(state.axis_node(Axis::Second, &field, cx));
                assert_eq!(second.label(), Some("V"));
                assert_eq!(second.max_numeric_value(), Some(50.));
                state.axis_action(Axis::Second, Action::Increment, None, window, cx);
                state.axis_action(Axis::First, Action::SetValue, Some(&ActionData::NumericValue(f64::NAN)), window, cx);
                assert_eq!(state.hsv, Hsv { s: 0.75, ..START });
                state.axis_action(Axis::Second, Action::Decrement, None, window, cx);
                assert_eq!(state.hsv, Hsv { s: 0.75, v: 0.49, ..START });
                state.set_enabled(false, cx);
                let disabled = info(state.axis_node(Axis::First, &field, cx));
                assert!(!disabled.supports_action(Action::Increment));
                state.axis_action(Axis::First, Action::Decrement, None, window, cx);
                assert_eq!(state.hsv.s, 0.75);
            })
        });
        cx.run_until_parked();
        let log = log.borrow();
        assert_eq!(log.iter().filter(|e| matches!(e, ColorFieldEvent::ValueChanged(_))).count(), 2);
        assert_eq!(log.iter().filter(|e| matches!(e, ColorFieldEvent::Commit(_))).count(), 2);
    }

    #[test]
    fn wheel_angle_is_editable_at_zero_radius_and_survives_rotation() {
        let mut app = TestAppContext::single();
        let (field, cx) = app.add_window_view(|_, _| {
            ColorFieldState::hue_saturation_wheel("private", Hsv { s: 0., ..START }, 16.).rotation(90.)
        });
        cx.update(|window, cx| {
            field.update(cx, |state, cx| {
                assert_eq!(info(state.accessible_root(div().id("test"), &field, cx)).label(), None);
                assert_eq!(state.adjustment(Axis::First).max, 360.);
                state.axis_action(Axis::First, Action::SetValue, Some(&ActionData::NumericValue(120.)), window, cx);
                assert_eq!(state.hsv.s, 0.);
                state.axis_action(Axis::Second, Action::Increment, None, window, cx);
                assert_eq!(state.hsv, Hsv { h: 120., s: 0.01, ..START });
            })
        });
    }
}
