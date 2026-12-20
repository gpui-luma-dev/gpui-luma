//! The SDK checkbox on the design surface page.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, IntoElement, SharedString, Subscription, Window};
use xgpui_luma::controls::button::ButtonRenderModel;
use xgpui_luma::controls::checkbox::{self, CheckboxControl, CheckboxData, CheckboxEvent, StyledCheckboxTemplate};
use xgpui_luma::style::lss::Theme;

use super::choice_labels::{ChoiceExamples, LabelText, messages};
use super::pinned_template::{Pin, PinnedTemplate};
use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl};
use super::surface_page::ControlSide;
use crate::theme::Look;

pub(super) struct CheckboxSurface {
    pub(super) examples: ChoiceExamples<CheckboxControl>,
}

impl CheckboxSurface {
    pub(super) fn make(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let text =
            LabelText { title: messages::msg_notifications, description: messages::msg_notifications_description };
        let examples = ChoiceExamples::new("checkbox", look, text, cx, |label, cx| {
            let builder = checkbox::new("workshop-sdk-checkbox");
            match label {
                Some(label) => builder.label(label).spawn(cx),
                None => builder.aria_label(messages::msg_notifications()).spawn(cx),
            }
        });
        Box::new(Self { examples })
    }

    #[cfg(all(test, feature = "test-support"))]
    pub(super) fn checkbox(&self) -> checkbox::Checkbox {
        self.examples.current().clone()
    }
}

impl SurfaceControl for CheckboxSurface {
    fn title(&self) -> &'static str {
        "Checkbox"
    }

    fn options(&self) -> Option<AnyElement> {
        Some(self.examples.language.clone().into_any_element())
    }

    fn design_options(&self) -> Option<AnyElement> {
        Some(self.examples.design_options())
    }

    fn view(&self) -> AnyView {
        self.examples.current().clone().into()
    }

    fn bind(&self, theme: Theme, pinned: Option<&StateSet>, cx: &mut App) {
        // A pinned checkbox draws its checked value settled (no check animation in flight).
        let pin = pinned.map(|states| {
            let checked = states.has("checked");
            Pin::<CheckboxData> {
                state: states.interaction(),
                data: Arc::new(move |live: &CheckboxData| CheckboxData {
                    checked,
                    progress: if checked { 1.0 } else { 0.0 },
                    icons: live.icons.clone(),
                }),
            }
        });
        let previous = self.examples.select(cx).map(|control| *control.read(cx).data());
        let template = PinnedTemplate::new(Arc::new(StyledCheckboxTemplate::new(theme)), pin);
        self.examples.current().update(cx, |control, cx| {
            if let Some(value) = previous {
                control.set_data(value, cx);
                control.set_enabled(pinned.is_none(), cx);
            }
            control.set_template(Arc::new(template), cx);
        });
    }

    fn set_enabled(&self, enabled: bool, cx: &mut App) {
        self.examples.current().update(cx, |control, cx| control.set_enabled(enabled, cx));
    }

    fn template_states(&self) -> Vec<&'static str> {
        checkbox::default_checkbox_template().style_states()
    }

    fn unreachable_states(&self) -> &'static [&'static str] {
        &["invalid"]
    }

    fn lasting_states(&self, cx: &App) -> Vec<(&'static str, bool)> {
        vec![("checked", *self.examples.current().read(cx).data())]
    }

    fn subscribe(&self, cx: &mut Context<ControlSide>, on_event: OnSurfaceEvent) -> Subscription {
        self.examples.subscribe(cx, on_event, |event| match event {
            CheckboxEvent::ValueChanged { checked } => Some(("checked", *checked)),
            CheckboxEvent::HoverChanged { hovered } => Some(("hover", *hovered)),
            CheckboxEvent::FocusChanged { focused } => Some(("focused", *focused)),
            _ => None,
        })
    }

    fn cell(
        &self,
        theme: &Theme,
        id: SharedString,
        states: &StateSet,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let model = ButtonRenderModel {
            id,
            data: CheckboxData::new(states.has("checked")),
            state: states.interaction(),
            ..Default::default()
        };
        self.examples.cell(StyledCheckboxTemplate::new(theme.clone()), model, window, cx)
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
