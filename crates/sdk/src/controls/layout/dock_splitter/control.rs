use std::{ops::RangeInclusive, rc::Rc};
use crate::DockSide;

use crate::infra::focus_report::ReportsFocus as _;
use gpui::{
    App, Context, DragMoveEvent, EventEmitter, FocusHandle, FocusOutEvent, Focusable, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Render, SharedString, Window, div, prelude::*,
};

use super::{
    DockSplitterBuilder, DockSplitterModel, DockSplitterRenderModel, DockSplitterTemplateHandlers, SplitterOrientation,
};
use crate::infra::state::ControlFocusState;
use crate::theme::observe_theme_revision;

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DockSplitterEvent {
    ResizeStarted,
    /// Total physical movement from the start. Right and down are positive.
    Resized {
        total_delta: f32,
    },
    ResizeEnded,
    FocusChanged {
        focused: bool,
    },
    HoverChanged {
        hovered: bool,
    },
}

#[derive(Clone, Debug)]
pub struct DockSplitterDrag {
    pub id: SharedString,
}

impl Render for DockSplitterDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

struct Drag {
    start: f32,
    last_delta: f32,
    side: Option<DockSide>,
}

pub struct DockSplitter {
    model: DockSplitterModel,
    focus_handle: FocusHandle,
    hovered: bool,
    drag: Option<Drag>,
    focus_report: crate::infra::focus_report::FocusReport,
    focus_subscriptions: crate::infra::focus_report::FocusSubscriptions,
}

impl EventEmitter<DockSplitterEvent> for DockSplitter {}

impl DockSplitter {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>, orientation: SplitterOrientation) -> DockSplitterBuilder {
        DockSplitterBuilder::new(id, orientation)
    }

    /// Build a splitter with the pane side, current size and limits supplied by the owner.
    pub fn for_pane(
        id: impl Into<SharedString>,
        side: DockSide,
        size: Pixels,
        limits: RangeInclusive<Pixels>,
    ) -> DockSplitterBuilder {
        DockSplitterBuilder::for_pane(id, side, size, limits)
    }

    /// Synchronize an app-owned pane after resizing. This setter emits no events.
    pub fn set_pane_size(&mut self, size: Pixels, cx: &mut Context<Self>) {
        if let Some(pane) = &mut self.model.pane {
            let next = pane.clamp(size);
            if pane.size != next {
                pane.size = next;
                cx.notify();
            }
        }
    }

    pub(crate) fn from_builder(builder: DockSplitterBuilder, cx: &mut Context<Self>) -> Self {
        observe_theme_revision(cx, |_, cx| cx.notify()).detach();
        Self {
            model: builder.model,
            focus_handle: cx.focus_handle().tab_stop(true),
            hovered: false,
            drag: None,
            focus_report: Default::default(),
            focus_subscriptions: Default::default(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }
        self.model.enabled = enabled;
        self.focus_subscriptions.reset();
        if !enabled {
            if self.hovered {
                cx.emit(DockSplitterEvent::HoverChanged { hovered: false });
            }
            self.hovered = false;
            self.finish_drag(cx);
            self.emit_focus_changed(false, cx);
        }
        cx.notify();
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn super::DockSplitterTemplate>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: std::sync::Arc<dyn super::DockSplitterTheme>, cx: &mut Context<Self>) {
        self.model.theme = theme;
        cx.notify();
    }

    fn render_model(&self, window: &Window, cx: &App) -> DockSplitterRenderModel<'_> {
        let focus = ControlFocusState::from_focus_handle(self.model.enabled, &self.focus_handle, window);

        DockSplitterRenderModel {
            pane: self.model.pane,
            aria_label: self.model.aria_label.as_ref().map(|label| label.resolve(cx)),
            keyboard_step: self.model.keyboard_step,
            id: &self.model.id,
            orientation: self.model.orientation,
            enabled: self.model.enabled,
            hovered: self.hovered,
            dragging: self.drag.is_some(),
            focused: focus.focused,
            focus_handle: &self.focus_handle,
        }
    }

    fn style(&self) -> std::sync::Arc<crate::style::lss::Resolved> {
        super::resolve_dock_splitter(&self.model.theme.style(), self.model.enabled)
    }

    fn template_handlers(&self, cx: &mut Context<Self>) -> DockSplitterTemplateHandlers {
        DockSplitterTemplateHandlers {
            set_value: Rc::new(cx.listener(Self::handle_set_value)),
            hover: Box::new(cx.listener(Self::handle_hover)),
            mouse_down: Box::new(cx.listener(Self::handle_mouse_down)),
            mouse_up: Box::new(cx.listener(Self::handle_mouse_up)),
            mouse_up_out: Box::new(cx.listener(Self::handle_mouse_up)),
            key_down: Box::new(cx.listener(Self::handle_key_down)),
        }
    }

    fn axis_position(&self, position: gpui::Point<gpui::Pixels>) -> f32 {
        match self.model.orientation {
            SplitterOrientation::Vertical => position.x.as_f32(),
            SplitterOrientation::Horizontal => position.y.as_f32(),
        }
    }

    fn handle_hover(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.hovered == *hovered {
            return;
        }
        self.hovered = *hovered;
        cx.emit(DockSplitterEvent::HoverChanged { hovered: *hovered });
        cx.notify();
    }

    fn handle_focus_in(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.emit_focus_changed(true, cx) {
            cx.notify();
        }
    }

    fn handle_focus_out(&mut self, _: FocusOutEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.emit_focus_changed(false, cx) {
            cx.notify();
        }
    }

    fn handle_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || event.button != MouseButton::Left {
            return;
        }

        self.focus_handle.focus(window, cx);
        self.drag =
            Some(Drag { start: self.axis_position(event.position), last_delta: 0., side: self.physical_side(cx) });
        cx.emit(DockSplitterEvent::ResizeStarted);
        cx.notify();
    }

    fn handle_drag_move(
        &mut self,
        event: &DragMoveEvent<DockSplitterDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.is_none() || event.drag(cx).id != self.model.id {
            return;
        }
        self.cancel_mirrored_drag(cx);
        let position = self.axis_position(event.event.position);
        let Some(drag) = &mut self.drag else {
            return;
        };
        let total_delta = position - drag.start;
        if (total_delta - drag.last_delta).abs() <= f32::EPSILON {
            return;
        }
        drag.last_delta = total_delta;
        self.report_delta(total_delta, window, cx);
    }

    fn physical_side(&self, cx: &App) -> Option<DockSide> {
        self.model.pane.map(|pane| pane.side.resolve(cx))
    }

    fn cancel_mirrored_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|drag| drag.side != self.physical_side(cx)) {
            self.finish_drag(cx);
        }
    }

    fn report_delta(&self, total_delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(on_resize) = &self.model.on_resize {
            on_resize(&total_delta, window, cx);
        }
        cx.emit(DockSplitterEvent::Resized { total_delta });
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if !self.model.enabled || self.drag.is_some() || !key.modifiers.is_subset_of(&gpui::Modifiers::shift()) {
            return;
        }
        let step = if key.modifiers.shift {
            self.model.keyboard_shift_step
        } else {
            self.model.keyboard_step
        };
        use SplitterOrientation::{Horizontal, Vertical};
        match (self.model.orientation, key.key.as_str()) {
            (Vertical, "left") | (Horizontal, "up") => self.resize_once(-step, window, cx),
            (Vertical, "right") | (Horizontal, "down") => self.resize_once(step, window, cx),
            (_, "home" | "end") => {
                let Some(pane) = self.model.pane else {
                    return;
                };
                let target = if key.key == "home" { pane.min } else { pane.max };
                self.handle_set_value(&target, window, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn handle_set_value(&mut self, size: &Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.model.pane else {
            return;
        };
        let delta = pane.side.resize_delta((*size - pane.size).as_f32(), cx);
        self.resize_once(delta, window, cx);
    }

    fn resize_once(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || self.drag.is_some() {
            return;
        }
        // Limits in physical coordinates account for the side the pane grows toward.
        let delta = if let Some(pane) = self.model.pane {
            let a = pane.side.resize_delta((pane.min - pane.size).as_f32(), cx);
            let b = pane.side.resize_delta((pane.max - pane.size).as_f32(), cx);
            delta.clamp(a.min(b), a.max(b))
        } else {
            delta
        };
        if delta.abs() <= f32::EPSILON {
            return;
        }
        self.focus_handle.focus(window, cx);
        cx.emit(DockSplitterEvent::ResizeStarted);
        self.report_delta(delta, window, cx);
        cx.emit(DockSplitterEvent::ResizeEnded);
        cx.notify();
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.emit(DockSplitterEvent::ResizeEnded);
            cx.notify();
        }
    }

    fn handle_mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left {
            self.finish_drag(cx);
        }
    }
}

impl Focusable for DockSplitter {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DockSplitter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.focus_handle.clone();
        self.focus_subscriptions
            .ensure(&focus_handle, window, cx, Self::handle_focus_in, Self::handle_focus_out);

        self.cancel_mirrored_drag(cx);
        let model = self.render_model(window, cx);
        let resolved = self.style();
        let look = resolved.root();
        let handlers = self.template_handlers(cx);

        div()
            .relative()
            .on_drag_move(cx.listener(Self::handle_drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .child(self.model.template.render(&model, look, handlers, window, cx))
            .into_any_element()
    }
}

impl crate::infra::focus_report::ReportsFocus for DockSplitter {
    type FocusEvent = DockSplitterEvent;

    fn focus_report(&mut self) -> &mut crate::infra::focus_report::FocusReport {
        &mut self.focus_report
    }

    fn focus_event(focused: bool) -> DockSplitterEvent {
        DockSplitterEvent::FocusChanged { focused }
    }

    fn focus_enabled(&self) -> bool {
        self.model.enabled
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use super::super::template::accessible_hit_target;
    use gpui::{
        Element, TestAppContext, px,
        accesskit::{Action, Node, Orientation},
    };
    use crate::infra::{
        label::UiText,
        popup_placement::{layout_direction, set_layout_direction, LayoutDirection::*},
    };
    use std::cell::Cell;

    fn info(control: &DockSplitter, window: &Window, cx: &mut Context<DockSplitter>) -> Node {
        let hit = accessible_hit_target(
            div().id("target"),
            &control.render_model(window, cx),
            control.template_handlers(cx).set_value,
        );
        let mut node = Node::new(hit.a11y_role().unwrap());
        hit.write_a11y_info(&mut node);
        node
    }

    #[test]
    fn splitter_exposes_live_values_and_converts_size_requests_to_physical_deltas() {
        let mut app = TestAppContext::single();
        let last = Rc::new(Cell::new(0.));
        let capture = last.clone();
        let (view, cx) = app.add_window_view(|_, cx| {
            DockSplitter::from_builder(
                DockSplitter::for_pane("internal-id", DockSide::Start, px(140.), px(80.)..=px(260.))
                    .aria_label(UiText::localized(|cx| match layout_direction(cx) {
                        LeftToRight => "Library".into(),
                        RightToLeft => "المكتبة".into(),
                    }))
                    .on_resize(move |delta, _, _| capture.set(*delta)),
                cx,
            )
        });
        for (direction, label, sign) in [(LeftToRight, "Library", 1.), (RightToLeft, "المكتبة", -1.)] {
            cx.update(|window, app| {
                set_layout_direction(direction, app);
                view.update(app, |control, cx| {
                    control.set_pane_size(px(140.), cx);
                    let node = info(control, window, cx);
                    assert_eq!(node.role(), gpui::Role::Splitter);
                    assert_eq!(node.orientation(), Some(Orientation::Vertical));
                    assert_eq!(node.label(), Some(label));
                    assert_eq!(node.numeric_value(), Some(140.));
                    assert_eq!(node.min_numeric_value(), Some(80.));
                    assert_eq!(node.max_numeric_value(), Some(260.));
                    assert_eq!(node.numeric_value_step(), Some(2.));
                    for action in [Action::Focus, Action::Increment, Action::Decrement, Action::SetValue] {
                        assert!(node.supports_action(action));
                    }
                    control.handle_set_value(&px(300.), window, cx);
                    assert_eq!(last.get(), 120. * sign);
                    control.set_pane_size(px(260.), cx);
                    assert_eq!(info(control, window, cx).numeric_value(), Some(260.));
                    control.handle_set_value(&px(100.), window, cx);
                    assert_eq!(last.get(), -160. * sign);
                });
            });
        }
        cx.update(|window, app| {
            view.update(app, |control, cx| {
                control.set_enabled(false, cx);
                let node = info(control, window, cx);
                assert!(!node.supports_action(Action::Focus));
                assert!(!node.supports_action(Action::Increment));
                control.handle_set_value(&px(110.), window, cx);
                assert_eq!(last.get(), 160.);
            })
        });
    }

    #[test]
    fn standalone_splitter_does_not_invent_a_name_or_range_and_can_be_reenabled() {
        let mut app = TestAppContext::single();
        let (view, cx) = app.add_window_view(|_, cx| {
            DockSplitter::from_builder(
                DockSplitter::new("hidden-id", SplitterOrientation::Horizontal).enabled(false),
                cx,
            )
        });
        cx.update(|window, app| {
            view.update(app, |control, cx| {
                control.set_enabled(true, cx);
                let node = info(control, window, cx);
                assert_eq!(node.label(), None);
                assert_eq!(node.orientation(), Some(Orientation::Horizontal));
                assert_eq!(node.numeric_value(), None);
                assert!(!node.supports_action(Action::SetValue));
                assert!(node.supports_action(Action::Focus));
            })
        });
    }
}
