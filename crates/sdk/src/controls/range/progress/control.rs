use gpui::{App, Context, Div, Element, IntoElement, Render, Role, SharedString, Stateful, Window, div, prelude::*};

use super::direction::{ProgressDirection, ProgressOrientation};
use crate::style::lss::InlinePosition;
use super::{ProgressBuilder, ProgressRenderModel};
use crate::motion::{ContinuousPhase, VisualTransition};
use super::model::{ProgressModel, ProgressAccessibility};
use crate::infra::value::{ControlRange, value_from_input};
use crate::theme::observe_theme_revision;

pub struct ProgressControl {
    model: ProgressModel,
    accessibility: ProgressAccessibility,
    motion_enabled: bool,
    transition: VisualTransition,
    phase: ContinuousPhase,
}

impl ProgressControl {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> ProgressBuilder {
        ProgressBuilder::new(id)
    }

    crate::motion_snapshot!(super::ProgressMotion, model.motion);

    pub(crate) fn from_builder(builder: ProgressBuilder, cx: &mut Context<Self>) -> Self {
        let mut builder = builder;
        builder.model.motion.freeze();
        let motion = builder.model.motion.profile().clone();
        observe_theme_revision(cx, |_, cx| cx.notify()).detach();
        let motion_enabled = builder.motion_enabled;
        let percentage = builder.model.range.percentage(builder.model.value);
        let transition = VisualTransition::with_transition(percentage, motion.value.enabled(motion_enabled));
        let mut phase = ContinuousPhase::new(motion.period);
        if builder.model.indeterminate && motion_enabled {
            phase.start();
        }
        Self { model: builder.model, accessibility: builder.accessibility, motion_enabled, transition, phase }
    }

    pub fn value(&self) -> f32 {
        self.model.value
    }

    pub fn range(&self) -> ControlRange {
        self.model.range
    }

    pub fn is_enabled(&self) -> bool {
        self.model.enabled
    }

    /// The physical direction, including the automatic placement from the last render.
    pub fn direction(&self) -> ProgressDirection {
        self.model.direction
    }

    pub fn show_thumb(&self) -> bool {
        self.model.show_thumb
    }

    pub fn motion_enabled(&self) -> bool {
        self.motion_enabled
    }

    pub fn is_indeterminate(&self) -> bool {
        self.model.indeterminate
    }

    pub fn set_value(&mut self, value: impl Into<f64>, cx: &mut Context<Self>) {
        self.model.value = self.model.range.clamp(value_from_input(value));
        if !self.model.indeterminate {
            self.transition.set_target(self.model.range.percentage(self.model.value));
        }
        cx.notify();
    }

    pub fn set_range(&mut self, range: impl Into<ControlRange>, cx: &mut Context<Self>) {
        self.model.range = range.into();
        self.model.value = self.model.range.clamp(self.model.value);
        if !self.model.indeterminate {
            self.transition.set_target(self.model.range.percentage(self.model.value));
        }
        cx.notify();
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }

        self.model.enabled = enabled;
        cx.notify();
    }

    /// Force a physical direction even when it matches the current automatic placement.
    pub fn set_direction(&mut self, direction: ProgressDirection, cx: &mut Context<Self>) {
        if self.model.automatic_direction || self.model.direction != direction {
            self.model.automatic_direction = false;
            self.model.direction = direction;
            cx.notify();
        }
    }

    /// Return to automatic placement on this axis. Vertical bars start at the bottom.
    pub fn set_orientation(&mut self, orientation: ProgressOrientation, cx: &mut Context<Self>) {
        if !self.model.automatic_direction || self.model.direction.orientation() != orientation {
            self.model.automatic_direction = true;
            self.model.direction = match orientation {
                ProgressOrientation::Horizontal => ProgressDirection::LeftToRight,
                ProgressOrientation::Vertical => ProgressDirection::BottomToTop,
            };
            cx.notify();
        }
    }

    pub fn set_show_thumb(&mut self, show_thumb: bool, cx: &mut Context<Self>) {
        if self.model.show_thumb == show_thumb {
            return;
        }

        self.model.show_thumb = show_thumb;
        cx.notify();
    }

    pub fn set_motion_enabled(&mut self, motion_enabled: bool, cx: &mut Context<Self>) {
        if self.motion_enabled == motion_enabled {
            return;
        }

        self.motion_enabled = motion_enabled;
        if self.model.indeterminate && motion_enabled {
            self.phase.start();
        } else {
            self.phase.stop();
        }
        self.transition.set_transition(self.model.motion.profile().value.enabled(motion_enabled));
        if !self.model.indeterminate {
            self.transition.set_target(self.model.range.percentage(self.model.value));
        }
        cx.notify();
    }

    pub fn set_indeterminate(&mut self, indeterminate: bool, cx: &mut Context<Self>) {
        if self.model.indeterminate == indeterminate {
            return;
        }

        self.model.indeterminate = indeterminate;
        if indeterminate && self.motion_enabled {
            self.phase.start();
        } else {
            self.phase.stop();
            self.transition.snap_to(self.model.range.percentage(self.model.value));
        }
        cx.notify();
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn super::ProgressTemplate>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    fn accessible_root(&self, root: Stateful<Div>, cx: &App) -> Stateful<Div> {
        if root.a11y_role().is_some_and(|role| role != Role::ProgressIndicator) {
            return root;
        }
        let root = root
            .role(Role::ProgressIndicator)
            .when_some(self.accessibility.label.as_ref(), |root, label| root.aria_label(label.resolve(cx)))
            .when(!self.model.enabled, |root| root.a11y_synthetic_children(|tree| tree.parent_node().set_disabled()));
        if self.model.indeterminate {
            return root;
        }
        // Expose the application's value even while the drawn fill is catching up.
        let value = self.model.value;
        root.aria_min_numeric_value(self.model.range.start.into())
            .aria_max_numeric_value(self.model.range.end.into())
            .aria_numeric_value(value.into())
            .when_some(self.accessibility.value_text.as_ref(), |root, text| root.aria_value(text(value).resolve(cx)))
    }

    fn render_model(&self) -> ProgressRenderModel<'_> {
        let percentage = if self.model.indeterminate {
            0.0
        } else {
            self.transition.progress()
        };
        ProgressRenderModel {
            id: &self.model.id,
            range: self.model.range,
            value: self.model.value,
            percentage,
            enabled: self.model.enabled,
            direction: self.model.direction,
            show_thumb: self.model.show_thumb,
            indeterminate: self.model.indeterminate,
            phase: self.phase.phase(),
        }
    }
}

impl Render for ProgressControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let was_animating = self.transition.is_animating();
        let _ = self.transition.sync();
        if self.model.automatic_direction && self.model.direction.orientation() == ProgressOrientation::Horizontal {
            self.model.direction = match self.model.template.minimum_position(self.model.enabled, cx) {
                InlinePosition::Left => ProgressDirection::LeftToRight,
                InlinePosition::Right => ProgressDirection::RightToLeft,
            };
        }
        let model = self.render_model();

        if self.model.indeterminate {
            self.phase.schedule_frame(window, cx);
        } else {
            self.transition.schedule_frame(window, cx);
            if was_animating || self.transition.is_animating() {
                cx.notify();
            }
        }

        let root = self.model.template.render(&model, window, cx);
        div()
            .when(model.direction.orientation() == ProgressOrientation::Vertical, |wrapper| wrapper.h_full())
            .child(self.accessible_root(root, cx))
            .into_any_element()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::infra::{
        label::UiText,
        popup_placement::{LayoutDirection, layout_direction, set_layout_direction},
    };
    use gpui::{TestAppContext, accesskit::Node};

    #[test]
    fn localized_progress_reports_the_logical_value_only_when_known() {
        let mut app = TestAppContext::single();
        let (progress, cx) = app.add_window_view(|_, cx| {
            let builder = ProgressBuilder::new("internal-id")
                .linear()
                .range(5..25)
                .aria_label(UiText::localized(|cx| match layout_direction(cx) {
                    LayoutDirection::LeftToRight => "Download".into(),
                    LayoutDirection::RightToLeft => "تنزيل".into(),
                }))
                .value_text(|value| {
                    UiText::localized(move |cx| match layout_direction(cx) {
                        LayoutDirection::LeftToRight => format!("{value} files").into(),
                        LayoutDirection::RightToLeft => format!("{value} ملفات").into(),
                    })
                });
            ProgressControl::from_builder(builder, cx)
        });
        cx.update(|window, app| {
            progress.update(app, |progress, cx| {
                let info = |progress: &ProgressControl, window: &mut Window, cx: &mut App| {
                    let root = progress.model.template.render(&progress.render_model(), window, cx);
                    let root = progress.accessible_root(root, cx);
                    assert_eq!(root.a11y_role(), Some(Role::ProgressIndicator));
                    let mut node = Node::new(Role::ProgressIndicator);
                    root.write_a11y_info(&mut node);
                    node
                };
                progress.set_value(8, cx);
                for (dir, name, text) in [
                    (LayoutDirection::LeftToRight, "Download", "8 files"),
                    (LayoutDirection::RightToLeft, "تنزيل", "8 ملفات"),
                ] {
                    set_layout_direction(dir, cx);
                    let node = info(progress, window, cx);
                    assert_eq!(node.label(), Some(name));
                    assert_eq!(node.value(), Some(text));
                    assert_eq!(node.min_numeric_value(), Some(5.));
                    assert_eq!(node.max_numeric_value(), Some(25.));
                    assert_eq!(node.numeric_value(), Some(8.));
                    assert_eq!(node.orientation(), Some(gpui::Orientation::Horizontal));
                }
                progress.set_indeterminate(true, cx);
                progress.set_value(20, cx);
                let pending = info(progress, window, cx);
                assert_eq!(pending.label(), Some("تنزيل"));
                assert_eq!(pending.numeric_value(), None);
                assert_eq!(pending.value(), None);
                progress.set_indeterminate(false, cx);
                progress.set_template(super::super::default_circular_progress_template(), cx);
                let ring = info(progress, window, cx);
                assert_eq!(ring.numeric_value(), Some(20.));
                assert_eq!(ring.orientation(), None);
            })
        });
    }

    #[test]
    fn an_explicit_direction_stays_fixed_even_when_it_matches_the_previous_default() {
        let mut app = TestAppContext::single();
        let (progress, cx) = app.add_window_view(|_, cx| {
            ProgressControl::from_builder(
                ProgressBuilder::new("test").linear().with_template_modifier(|root, _| root),
                cx,
            )
        });
        progress.update(cx, |progress, cx| progress.set_direction(ProgressDirection::LeftToRight, cx));
        cx.update(|_, cx| {
            set_layout_direction(LayoutDirection::RightToLeft, cx);
            cx.refresh_windows();
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(progress.read(cx).direction(), ProgressDirection::LeftToRight));
        progress.update(cx, |progress, cx| progress.set_orientation(ProgressOrientation::Horizontal, cx));
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(progress.read(cx).direction(), ProgressDirection::RightToLeft));
    }
}
