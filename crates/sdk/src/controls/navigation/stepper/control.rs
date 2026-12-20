use gpui::{Context, IntoElement, Render, SharedString, Window, div, prelude::*};

use super::model::{
    StepperBuilder, StepperLabelPlacement, StepperModel, StepperRenderModel, derive_step_states, visual_step_state,
};
use super::{StepState, StepperTemplate};
use crate::motion::VisualTransition;
use crate::controls::progress::{ProgressDirection, ProgressOrientation};
use crate::infra::label::{Label, UiText};
use crate::style::lss::InlinePosition;
use super::model::{StepperText, default_direction};
use crate::theme::observe_theme_revision;

pub struct StepperControl {
    model: StepperModel,
    state_text: Option<Box<dyn Fn(StepState) -> UiText>>,
    step_states: Vec<StepState>,
    visual_step_states: Vec<StepState>,
    from_step: f32,
    to_step: usize,
    transition: VisualTransition,
}

impl StepperControl {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>, step_count: usize) -> StepperBuilder {
        StepperBuilder::new(id, step_count)
    }

    crate::motion_snapshot!(super::StepperMotion, model.motion);

    pub(crate) fn from_builder(builder: StepperBuilder, cx: &mut Context<Self>) -> Self {
        let mut builder = builder;
        builder.model.motion.freeze();
        let motion = builder.model.motion.profile().clone();
        observe_theme_revision(cx, |_, cx| cx.notify()).detach();
        let step_states = derive_step_states(&builder.model);
        let current = builder.model.current_step;
        let definition = motion.selection.enabled(builder.model.motion_enabled);
        let mut control = Self {
            model: builder.model,
            state_text: builder.state_text,
            step_states,
            visual_step_states: Vec::new(),
            from_step: current as f32,
            to_step: current,
            transition: VisualTransition::with_transition(current as f32, definition),
        };
        control.refresh_visual_step_states();
        control
    }

    pub fn step_count(&self) -> usize {
        self.model.step_count
    }

    pub fn current_step(&self) -> usize {
        self.model.current_step
    }

    pub fn display_step(&self) -> f32 {
        self.transition.progress()
    }

    pub fn is_complete(&self) -> bool {
        self.model.workflow_complete
    }

    pub fn label_placement(&self) -> StepperLabelPlacement {
        self.model.label_placement
    }

    pub fn is_enabled(&self) -> bool {
        self.model.enabled
    }

    /// The physical progression used by the most recent render, or the explicit override.
    pub fn direction(&self) -> ProgressDirection {
        self.model.direction
    }

    pub fn set_current_step(&mut self, current: usize, cx: &mut Context<Self>) {
        let current = current.min(self.model.step_count.saturating_sub(1));
        let changed = self.model.current_step != current || self.model.workflow_complete;

        self.model.workflow_complete = false;
        if !changed {
            return;
        }

        self.retarget_step(current);
        self.model.current_step = current;
        self.refresh_step_states();
        cx.notify();
    }

    pub fn complete(&mut self, cx: &mut Context<Self>) {
        if self.model.workflow_complete {
            return;
        }

        let last = self.model.step_count.saturating_sub(1);
        self.model.workflow_complete = true;
        self.retarget_step(last);
        self.model.current_step = last;
        self.refresh_step_states();
        cx.notify();
    }

    pub fn set_step_state(&mut self, step_index: usize, state: StepState, cx: &mut Context<Self>) {
        if step_index >= self.model.step_count {
            return;
        }

        self.model.step_state_overrides[step_index] = Some(state);
        self.refresh_step_states();
        cx.notify();
    }

    pub fn clear_step_state(&mut self, step_index: usize, cx: &mut Context<Self>) {
        if step_index >= self.model.step_count {
            return;
        }

        self.model.step_state_overrides[step_index] = None;
        self.refresh_step_states();
        cx.notify();
    }

    /// Replace the localized step labels without changing the current step.
    pub fn set_labels(&mut self, labels: Vec<impl Into<Label>>, cx: &mut Context<Self>) {
        self.model.labels = labels.into_iter().map(Into::into).collect();
        cx.notify();
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }

        self.model.enabled = enabled;
        cx.notify();
    }

    /// Clear a physical override and follow the default progression for this axis.
    pub fn set_orientation(&mut self, orientation: ProgressOrientation, cx: &mut Context<Self>) {
        if !self.model.automatic_direction || self.model.direction.orientation() != orientation {
            self.model.automatic_direction = true;
            self.model.direction = default_direction(orientation);
            cx.notify();
        }
    }

    /// Force a direction, even when it matches the current automatic layout.
    pub fn set_direction(&mut self, direction: ProgressDirection, cx: &mut Context<Self>) {
        if self.model.automatic_direction || self.model.direction != direction {
            self.model.automatic_direction = false;
            self.model.direction = direction;
            cx.notify();
        }
    }

    pub fn set_label_placement(&mut self, placement: StepperLabelPlacement, cx: &mut Context<Self>) {
        if self.model.label_placement == placement {
            return;
        }

        self.model.label_placement = placement;
        cx.notify();
    }

    /// Control-wide policy. `false` settles motion immediately and keeps [`Self::motion_profile`].
    pub fn motion_enabled(&self) -> bool {
        self.model.motion_enabled
    }

    pub fn set_motion_enabled(&mut self, motion_enabled: bool, cx: &mut Context<Self>) {
        if self.model.motion_enabled == motion_enabled {
            return;
        }

        self.model.motion_enabled = motion_enabled;
        self.transition.set_transition(self.model.motion.profile().selection.enabled(motion_enabled));
        if !motion_enabled {
            self.transition.snap_to(self.to_step as f32);
        }
        cx.notify();
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn StepperTemplate>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    fn retarget_step(&mut self, next: usize) {
        self.from_step = self.display_step();
        self.to_step = next;
        self.transition.set_target(next as f32);
    }

    fn refresh_step_states(&mut self) {
        self.step_states = derive_step_states(&self.model);
        self.refresh_visual_step_states();
    }

    fn refresh_visual_step_states(&mut self) {
        let display_step = self.display_step();
        self.visual_step_states = (0..self.model.step_count)
            .map(|index| visual_step_state(&self.model, display_step, index))
            .collect();
    }

    fn resolve_text(&self, cx: &gpui::App) -> (Vec<SharedString>, StepperText) {
        let (titles, descriptions) = self
            .model
            .labels
            .iter()
            .map(|label| {
                let label = label.resolve(cx);
                (label.title, label.description)
            })
            .unzip();
        let state_text = self
            .state_text
            .as_ref()
            .map(|text| self.step_states.iter().map(|&state| text(state).resolve(cx)).collect())
            .unwrap_or_default();
        (
            titles,
            StepperText {
                aria_label: self.model.aria_label.as_ref().map(|name| name.resolve(cx)),
                descriptions,
                state_text,
                complete: self.model.workflow_complete,
            },
        )
    }

    fn render_model<'a>(&'a self, labels: &'a [SharedString]) -> StepperRenderModel<'a> {
        StepperRenderModel {
            id: &self.model.id,
            step_count: self.model.step_count,
            current_step: self.model.current_step,
            display_step: self.display_step(),
            transition_progress: if (self.to_step as f32 - self.from_step).abs() <= f32::EPSILON {
                1.0
            } else {
                (self.display_step() - self.from_step) / (self.to_step as f32 - self.from_step)
            },
            from_step: self.from_step,
            to_step: self.to_step,
            step_states: &self.visual_step_states,
            labels,
            label_placement: self.model.label_placement,
            direction: self.model.direction,
            enabled: self.model.enabled,
            step_contents: &self.model.step_contents,
            content_height: self.model.content_height,
            icons: &self.model.icons,
        }
    }
}

impl Render for StepperControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let was_animating = self.transition.is_animating();
        let _ = self.transition.sync();
        self.refresh_visual_step_states();
        if self.model.automatic_direction && self.direction().orientation() == ProgressOrientation::Horizontal {
            self.model.direction = match self.model.template.first_step_position(self.model.enabled, cx) {
                InlinePosition::Left => ProgressDirection::LeftToRight,
                InlinePosition::Right => ProgressDirection::RightToLeft,
            };
        }
        let (labels, text) = self.resolve_text(cx);
        let model = self.render_model(&labels);

        self.transition.schedule_frame(window, cx);
        if was_animating || self.transition.is_animating() {
            cx.notify();
        }

        div()
            .when(model.direction.orientation() == ProgressOrientation::Vertical, |root| root.h_full())
            .child(self.model.template.render_labeled(&model, &text, window, cx))
            .into_any_element()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::infra::popup_placement::{LayoutDirection, layout_direction, set_layout_direction};
    use gpui::TestAppContext;

    #[test]
    fn locale_changes_keep_identity_and_status_tracks_the_target_during_motion() {
        let mut app = TestAppContext::single();
        let localized = |en: &'static str, ar: &'static str| {
            UiText::localized(move |cx| match layout_direction(cx) {
                LayoutDirection::LeftToRight => en.into(),
                LayoutDirection::RightToLeft => ar.into(),
            })
        };
        let (stepper, cx) = app.add_window_view(|_, cx| {
            StepperControl::from_builder(
                StepperBuilder::new("test", 2)
                    .aria_label(localized("Order", "الطلب"))
                    .labels(vec![
                        Label::new("A"),
                        Label::new(localized("B", "ب")).description(localized("Details", "التفاصيل")),
                    ])
                    .step_state(0, StepState::Incomplete)
                    .state_text(|state| match state {
                        StepState::Complete => "done",
                        StepState::InProgress => "current",
                        StepState::Incomplete => "pending",
                    })
                    .with_template_modifier(|root, _| root),
                cx,
            )
        });
        stepper.update(cx, |stepper, cx| {
            stepper.set_current_step(1, cx);
            let (_, text) = stepper.resolve_text(cx);
            assert_eq!(text.state_text[1].as_ref(), "current");
            assert_eq!(stepper.visual_step_states[1], StepState::Incomplete);
            stepper.set_direction(ProgressDirection::LeftToRight, cx);
            set_layout_direction(LayoutDirection::RightToLeft, cx);
        });
        cx.run_until_parked();
        stepper.update(cx, |stepper, cx| {
            assert_eq!(stepper.direction(), ProgressDirection::LeftToRight);
            assert_eq!(stepper.current_step(), 1);
            let (titles, text) = stepper.resolve_text(cx);
            assert_eq!(titles[1].as_ref(), "ب");
            assert_eq!(text.aria_label.as_deref(), Some("الطلب"));
            assert_eq!(text.descriptions[1].as_deref(), Some("التفاصيل"));
            stepper.set_orientation(ProgressOrientation::Horizontal, cx);
            stepper.complete(cx);
            let (_, text) = stepper.resolve_text(cx);
            assert!(text.complete);
            assert!(text.state_text.iter().all(|s| s == "done"));
            assert_eq!(stepper.visual_step_states, [StepState::Complete; 2]);
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(stepper.read(cx).direction(), ProgressDirection::RightToLeft));
    }
}
