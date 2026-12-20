use gpui::{
    accesskit::Action, Context, DragMoveEvent, FocusOutEvent, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent,
    Window,
};

use super::super::model::ResizablePanelsOrientation;
use super::{PanelDrag, ResizablePanels, ResizablePanelsEvent, ResizablePanelsHandleDrag};

impl ResizablePanels {
    pub(crate) fn handle_handle_mouse_down(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.enabled || index >= self.handle_focuses.len() {
            return;
        }

        self.handle_focuses[index].focus(window, cx);
        if event.click_count >= 2 && self.apply_double_click_collapse(index, cx) {
            self.drag = None;
            window.prevent_default();
            cx.stop_propagation();
            return;
        }

        self.drag = Some(PanelDrag {
            index,
            start: self.axis_position(event.position),
            reversed: self.model.reversed(cx),
            axis: self.content_axis_size_px(),
            states: [self.layout_states[index], self.layout_states[index + 1]],
            sizes: [self.panel_sizes_px[index], self.panel_sizes_px[index + 1]],
            min_overrides: [self.collapsed_min_overrides[index], self.collapsed_min_overrides[index + 1]],
            restore: self.collapse_restore[index],
        });
        cx.emit(ResizablePanelsEvent::ResizeStarted);
        cx.notify();
    }

    pub(crate) fn handle_handle_hover(&mut self, index: usize, hovered: &bool, cx: &mut Context<Self>) {
        if !self.model.enabled || index >= self.handle_focuses.len() {
            return;
        }

        let next = if *hovered {
            Some(index)
        } else if self.hovered_handle == Some(index) {
            None
        } else {
            return;
        };
        if self.hovered_handle == next {
            return;
        }
        self.hovered_handle = next;
        cx.emit(ResizablePanelsEvent::HandleHoverChanged { handle_index: index, hovered: *hovered });
        cx.notify();
    }

    pub(super) fn emit_handle_focus_changed(&mut self, index: usize, focused: bool, cx: &mut Context<Self>) -> bool {
        let Some(current) = self.emitted_focused_handles.get_mut(index) else {
            return false;
        };
        if *current == focused {
            return false;
        }
        *current = focused;
        cx.emit(ResizablePanelsEvent::HandleFocusChanged { handle_index: index, focused });
        true
    }

    pub(super) fn handle_handle_focus_in(&mut self, index: usize, _window: &mut Window, cx: &mut Context<Self>) {
        if self.emit_handle_focus_changed(index, true, cx) {
            cx.notify();
        }
    }

    pub(super) fn handle_handle_focus_out(
        &mut self,
        index: usize,
        _: FocusOutEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.emit_handle_focus_changed(index, false, cx) {
            cx.notify();
        }
    }

    pub(crate) fn handle_drag_move(
        &mut self,
        event: &DragMoveEvent<ResizablePanelsHandleDrag>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.enabled {
            return;
        }

        let drag = event.drag(cx);
        if drag.id != self.model.id {
            return;
        }
        let Some(snapshot) = self.drag else {
            return;
        };
        let index = snapshot.index;
        if index != drag.handle_index || index + 1 >= self.layout_states.len() {
            return;
        }

        if snapshot.reversed != self.model.reversed(cx) {
            self.end_drag(cx);
            return;
        }

        // Deltas are relative to mouse-down, but the change we publish is
        // relative to the last rendered frame (including a return to zero).
        let before = [self.layout_states[index], self.layout_states[index + 1]];
        self.layout_states[index..=index + 1].copy_from_slice(&snapshot.states);
        let movement = self.axis_position(event.event.position) - snapshot.start;
        let delta = if snapshot.reversed { -movement } else { movement };
        if !self.apply_pair_delta(index, delta, cx) {
            self.collapsed_min_overrides[index..=index + 1].copy_from_slice(&snapshot.min_overrides);
            self.collapse_restore[index] = snapshot.restore;
        }
        if self.layout_states[index..=index + 1] != before {
            self.refresh_panel_sizes_px();
            cx.emit(ResizablePanelsEvent::SizesChanged { sizes_px: self.panel_sizes_px.clone() });
            cx.notify();
        }
    }

    pub(crate) fn finish_drag(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left {
            self.end_drag(cx);
        }
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.emit(ResizablePanelsEvent::ResizeEnded { sizes_px: self.panel_sizes_px.clone() });
            cx.notify();
        }
    }

    pub(crate) fn handle_handle_key_down(
        &mut self,
        index: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if !self.model.enabled
            || self.drag.is_some()
            || index >= self.handle_focuses.len()
            || !key.modifiers.is_subset_of(&gpui::Modifiers::shift())
        {
            return;
        }
        let step = if key.modifiers.shift {
            self.model.keyboard_shift_step
        } else {
            self.model.keyboard_step
        };
        let horizontal_step = if self.model.reversed(cx) { -step } else { step };
        use ResizablePanelsOrientation::{Horizontal, Vertical};
        match (self.model.orientation, key.key.as_str()) {
            (Horizontal, "left") => self.resize_once(index, -horizontal_step, window, cx),
            (Horizontal, "right") => self.resize_once(index, horizontal_step, window, cx),
            (Vertical, "up") => self.resize_once(index, -step, window, cx),
            (Vertical, "down") => self.resize_once(index, step, window, cx),
            (_, "home" | "end") => {
                let state = self.handle_state(index, cx);
                let size = if key.key == "home" { state.min } else { state.max };
                self.resize_to(index, size, window, cx);
            }
            (_, "enter" | "space")
                if !key.modifiers.shift && self.collapse_target(index, self.model.reversed(cx)).is_some() =>
            {
                self.apply_double_click_collapse(index, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(crate) fn handle_action(
        &mut self,
        index: usize,
        action: Action,
        value: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.enabled || self.drag.is_some() || index >= self.handle_focuses.len() {
            return;
        }
        let state = self.handle_state(index, cx);
        let size = match (action, state.expanded) {
            (Action::Collapse, Some(true)) | (Action::Expand, Some(false)) => {
                self.handle_focuses[index].focus(window, cx);
                self.apply_double_click_collapse(index, cx);
                return;
            }
            (Action::Increment, _) => state.size + state.step,
            (Action::Decrement, _) => state.size - state.step,
            (Action::SetValue, _) => match value {
                Some(value) if value.is_finite() => value,
                _ => return,
            },
            _ => return,
        };
        self.resize_to(index, size.clamp(state.min, state.max), window, cx);
    }

    fn resize_to(&mut self, index: usize, size: f32, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.collapse_target(index, self.model.reversed(cx)).unwrap_or(index);
        let delta = size - self.panel_sizes_px[target];
        self.resize_once(index, if target == index { delta } else { -delta }, window, cx);
    }

    fn resize_once(&mut self, index: usize, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.apply_pair_delta(index, delta, cx) {
            self.handle_focuses[index].focus(window, cx);
            self.refresh_panel_sizes_px();
            let sizes_px = self.panel_sizes_px.clone();
            cx.emit(ResizablePanelsEvent::ResizeStarted);
            cx.emit(ResizablePanelsEvent::SizesChanged { sizes_px: sizes_px.clone() });
            cx.emit(ResizablePanelsEvent::ResizeEnded { sizes_px });
            cx.notify();
        }
    }
}
