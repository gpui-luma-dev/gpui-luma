//! Keyboard and pointer input, and the text area's resize handle.

use super::*;

impl ParleyTextField {
    pub(super) fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            cx.stop_propagation();
            return;
        }
        // A key the scrollbar owns (it can hold focus inside the area) is not text input.
        if !self.focus.is_focused(window) {
            return;
        }
        if self.marked.is_some() {
            return; // The platform IME owns keys during composition.
        }
        let modifiers = event.keystroke.modifiers;
        let secondary = modifiers.secondary(cx);
        let key = event.keystroke.key.as_str();
        let (word, line) = key_units(modifiers, cx.platform_info().is_mac());
        let handled = match key {
            "z" if secondary && modifiers.shift => {
                self.redo(cx);
                true
            }
            "z" if secondary => {
                self.undo(cx);
                true
            }
            // Ctrl-Y also redoes on Windows and Linux.
            "y" if secondary && modifiers.control => {
                self.redo(cx);
                true
            }
            "a" if secondary => {
                self.select_all(cx);
                true
            }
            "c" if secondary => {
                self.copy_selection(cx);
                true
            }
            "x" if secondary => {
                self.cut_selection(cx);
                true
            }
            "v" if secondary => {
                self.paste(cx);
                true
            }
            "backspace" => {
                self.delete(true, word, line, cx);
                true
            }
            "delete" => {
                self.delete(false, word, line, cx);
                true
            }
            "left" => {
                self.move_horizontal(VisualDirection::Left, event, cx);
                true
            }
            "right" => {
                self.move_horizontal(VisualDirection::Right, event, cx);
                true
            }
            "up" | "down" if self.is_multiline() && !line => {
                self.move_vertical(key == "down", modifiers.shift, cx);
                true
            }
            // Cmd-Up/Down, and Up/Down in a field: the text's ends.
            "up" | "down" => {
                self.set_caret(at(if key == "down" { self.value.len() } else { 0 }), modifiers.shift, cx);
                true
            }
            // Ctrl-Home/End on Windows and Linux: the text's ends.
            "home" | "end" if home_end_spans_text(modifiers, cx.platform_info().is_mac()) => {
                self.set_caret(at(if key == "end" { self.value.len() } else { 0 }), modifiers.shift, cx);
                true
            }
            "home" | "end" => {
                self.move_to_line_end(key == "end", modifiers.shift, cx);
                true
            }
            // Tab types a tab when allowed (Shift-Tab still moves focus back).
            "tab" if self.options.allow_tab_character && !modifiers.shift => {
                self.replace(self.selected_range(), "\t", None, false, cx);
                true
            }
            // As the SDK's default: Tab and Shift-Tab move focus.
            "tab" => {
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                true
            }
            "escape" => {
                // As the SDK: Escape is always handled; it clears the text if asked to.
                if self.options.clean_on_escape && !self.value.is_empty() {
                    self.replace(0..self.value.len(), "", None, false, cx);
                }
                true
            }
            "enter" if self.is_multiline() => {
                self.replace(self.selected_range(), "\n", None, false, cx);
                true
            }
            "enter" => {
                self.submit_count += 1;
                self.value_to_commit = Some(self.value());
                cx.emit(ParleyTextFieldEvent::Submit { value: self.value() });
                true
            }
            _ => false,
        };
        if handled {
            window.prevent_default();
            let to_parent = self.options.propagate_home_end_to_parent && matches!(key, "home" | "end");
            if !to_parent {
                cx.stop_propagation();
            }
        }
    }

    pub(super) fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            cx.stop_propagation();
            return;
        }
        if self.is_multiline() {
            self.pointer_focus.apply(&self.focus, window, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        let Some(hit) = self.hit(event.position) else {
            return;
        };
        match event.click_count {
            2 => {
                let word = word_at(&self.value, hit.byte_index);
                self.anchor = at(word.start);
                self.set_caret(at(word.end), true, cx);
            }
            count if count >= 3 => {
                self.anchor = at(0);
                self.set_caret(at(self.value.len()), true, cx);
            }
            _ => {
                self.set_caret(hit, event.modifiers.shift, cx);
                self.dragging = true;
            }
        }
    }

    /// Extend a drag selection to `position`, which may be anywhere in the window:
    /// the field follows the pointer until the button is released.
    pub(super) fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        self.drag_position = Some(position);
        if let Some(hit) = self.hit(self.clamp_to_viewport(position)) {
            self.set_caret(hit, true, cx);
        }
        if self.autoscroll_delta(position) != px(0.0) {
            self.schedule_autoscroll(cx);
        } else {
            self.autoscroll_epoch += 1; // Back inside: stop.
        }
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.drag_position = None;
        self.autoscroll_epoch += 1;
        self.autoscroll_task = Task::ready(());
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
    }

    /// A press on the resize handle starts a resize and takes the press from the text selection under it.
    pub(super) fn resize_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default(); // A press on the grip leaves focus where it is.
        if self.enabled {
            self.end_drag(cx);
            self.resize = Some((event.position.y.as_f32(), self.rows.unwrap_or(1)));
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn resize_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.resize.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn resize_drag(
        &mut self,
        event: &DragMoveEvent<AreaResizeDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.drag(cx).id != self.id || !self.enabled {
            return;
        }
        let Some((start_y, start_rows)) = self.resize else {
            return;
        };
        let line_height = self.look(window).typography.line_height;
        self.resize_to(event.event.position.y.as_f32(), start_y, start_rows, line_height, cx);
        cx.stop_propagation();
    }

    /// Size the area for a pointer at window `y`, dragged from `start_y` when it showed `start_rows`: a whole row per
    /// line height, between 1 and 40 rows, as the SDK text area.
    pub(super) fn resize_to(
        &mut self,
        y: f32,
        start_y: f32,
        start_rows: usize,
        line_height: f32,
        cx: &mut Context<Self>,
    ) {
        let delta = ((y - start_y) / line_height.max(1.0)).round() as isize;
        let rows = (start_rows as isize + delta).clamp(1, 40) as usize;
        self.resize_rows(rows, cx);
    }

    pub(super) fn resize_rows(&mut self, rows: usize, cx: &mut Context<Self>) {
        if self.enabled && self.rows.is_some() && self.rows != Some(rows) {
            self.rows = Some(rows);
            self.reveal_caret = true;
            cx.notify();
        }
    }
}
