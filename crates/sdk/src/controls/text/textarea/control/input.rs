use crate::controls::text::paragraph_layout::{ParagraphPosition, TextAffinity, TextDirection, VisualDirection};
use gpui::Focusable;
use std::{ops::Range, time::Duration};

use gpui::{
    Bounds, ClipboardItem, Context, DragMoveEvent, EntityInputHandler, KeyDownEvent, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, Task, UTF16Selection, Window, px,
};

use super::super::TextAreaTemplateHandlers;
use super::{TextArea, TextAreaDrag, TextAreaEvent};
use crate::controls::text::{
    EditableTextPolicy, FocusNavigation, handle_key_down,
    paragraph::{self, at},
    stacked::normalize,
};

impl TextArea {
    pub(super) fn template_handlers(
        &self,
        content: super::super::TextAreaContent,
        cx: &mut Context<Self>,
    ) -> TextAreaTemplateHandlers {
        TextAreaTemplateHandlers {
            content: Some(content),
            hover: Box::new(cx.listener(Self::handle_hover_changed)),
            mouse_down: Box::new(cx.listener(Self::handle_mouse_down)),
            mouse_move: Box::new(cx.listener(Self::handle_mouse_move)),
            mouse_up: Box::new(cx.listener(Self::handle_mouse_up)),
            mouse_up_out: Box::new(cx.listener(Self::handle_mouse_up)),
            click: Box::new(cx.listener(Self::handle_click)),
            key_down: Box::new(cx.listener(Self::handle_key_down)),
            drag_move: Box::new(cx.listener(Self::handle_drag_move)),
        }
    }

    pub(super) fn next_selection_scroll_epoch(&mut self) -> usize {
        self.selection_scroll_epoch += 1;
        self.selection_scroll_epoch
    }

    pub(super) fn stop_selection_autoscroll(&mut self) {
        self.selection_drag_position = None;
        self.next_selection_scroll_epoch();
        self.selection_scroll_task = Task::ready(());
    }

    pub(super) fn update_drag_selection_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let hit_position = self.selection_hit_position(position);
        let Some(hit) = self.hit(hit_position) else { return };
        self.set_position(hit, true);
        self.pause_caret_blink(cx);
        cx.notify();
    }

    pub(super) fn update_selection_autoscroll(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.selection_drag_position = Some(position);
        if self.selection_autoscroll_delta_for_point(position) == px(0.0) {
            self.next_selection_scroll_epoch();
            return;
        }

        let epoch = self.next_selection_scroll_epoch();
        self.selection_scroll_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(33)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.tick_selection_autoscroll(epoch, cx));
            }
        });
    }

    pub(super) fn tick_selection_autoscroll(&mut self, epoch: usize, cx: &mut Context<Self>) {
        if epoch != self.selection_scroll_epoch || !self.model.enabled || !self.mouse_selecting {
            return;
        }

        let Some(position) = self.selection_drag_position else {
            return;
        };

        let delta = self.selection_autoscroll_delta_for_point(position);
        if delta == px(0.0) {
            return;
        }

        if self.scroll_by(delta) {
            self.update_drag_selection_at(position, cx);
        }

        let epoch = self.next_selection_scroll_epoch();
        self.selection_scroll_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(33)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.tick_selection_autoscroll(epoch, cx));
            }
        });
    }

    pub(super) fn handle_hover_changed(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            return;
        }

        if self.state.hovered != *hovered {
            self.state.set_hovered(*hovered);
            cx.emit(TextAreaEvent::HoverChanged { hovered: *hovered });
        }
        cx.notify();
    }

    pub(super) fn handle_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            cx.stop_propagation();
            return;
        }

        self.suppress_select_all_on_next_focus = true;
        self.model.pointer_focus.apply(&self.focus_handle, window, cx);
        let Some(hit) = self.hit(event.position) else { return };
        if event.click_count >= 2 {
            let range = if event.click_count == 2 {
                paragraph::word_at(&self.model.value, hit.byte_index)
            } else {
                0..self.model.value.len()
            };
            self.set_position(at(range.start), false);
            self.set_position(at(range.end), true);
            self.mouse_selecting = false;
            self.stop_selection_autoscroll();
            self.pause_caret_blink(cx);
            cx.notify();
            return;
        }
        self.set_position(hit, event.modifiers.shift);
        self.mouse_selecting = true;
        self.selection_drag_position = Some(event.position);
        self.pause_caret_blink(cx);
        cx.notify();
    }

    pub(super) fn handle_mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.mouse_selecting {
            return;
        }

        self.update_drag_selection_at(event.position, cx);
        self.update_selection_autoscroll(event.position, cx);
    }

    pub(super) fn handle_drag_move(
        &mut self,
        event: &DragMoveEvent<TextAreaDrag>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.drag(cx).id != self.model.id || !self.model.enabled {
            return;
        }

        self.mouse_selecting = true;
        self.update_drag_selection_at(event.event.position, cx);
        self.update_selection_autoscroll(event.event.position, cx);
    }

    pub(super) fn handle_mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.resize_dragging {
            self.stop_resize_drag();
            cx.notify();
            return;
        }

        self.mouse_selecting = false;
        self.stop_selection_autoscroll();
        if self.state.selection_range().is_none() {
            self.state.clear_selection();
        }
        cx.notify();
    }

    pub(super) fn handle_click(&mut self, _event: &gpui::ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            cx.stop_propagation();
        }
    }

    pub(super) fn handle_scroll_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let policy = self.model.scroll_interaction;
        let bar = self.scrollbar.read(cx).focus_handle(cx);
        if !self.model.enabled
            || !policy.wheel.accepts(policy.focus_scope.focused(&self.focus_handle, Some(&bar), window, cx))
        {
            return;
        }
        let line_height = self
            .layout_cache
            .as_ref()
            .map(|cache| cache.metrics.line_height)
            .unwrap_or_else(|| px(crate::theme::LumaTypography::default().text.body.line_height));
        let Some(delta) = crate::interaction::wheel_delta(event, line_height, false) else {
            return;
        };
        let moved = self.scroll_by(-delta);
        if moved {
            self.pause_caret_blink(cx);
            cx.notify();
        }
        if policy.boundary.consumes(moved) {
            cx.stop_propagation();
        }
    }

    fn navigate(&mut self, event: &KeyDownEvent, word: bool, line: bool, mac: bool) -> Option<()> {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let geometry = self.geometry()?;
        let (anchor, caret) = self.positions();
        let line_end = |end: bool| {
            let range = geometry.line_bounds(caret)?;
            Some(if end {
                ParagraphPosition { byte_index: range.end, affinity: TextAffinity::Upstream }
            } else {
                at(range.start)
            })
        };
        let mut preferred = None;
        let next = match key {
            "home" | "homekey" if paragraph::home_end_spans_text(modifiers, mac) => at(0),
            "end" | "endkey" if paragraph::home_end_spans_text(modifiers, mac) => at(self.model.value.len()),
            "home" | "homekey" | "end" | "endkey" => line_end(key.starts_with("end"))?,
            "up" | "down" if line => at(if key == "up" { 0 } else { self.model.value.len() }),
            "up" | "down" => {
                let (next, x) = geometry.vertical_target(caret, self.preferred_x, key == "down")?;
                preferred = Some(x);
                next
            }
            "left" | "right" if line || word => {
                let rtl = match self.model.direction {
                    TextDirection::Auto => {
                        let start = geometry.layout.caret_bounds(line_end(false)?).ok()?;
                        let end = geometry.layout.caret_bounds(line_end(true)?).ok()?;
                        start.left() > end.left()
                    }
                    direction => direction == TextDirection::RightToLeft,
                };
                let forward = (key == "right") != rtl;
                if line {
                    line_end(forward)?
                } else if forward {
                    at(paragraph::next_word(&self.model.value, caret.byte_index))
                } else {
                    at(paragraph::previous_word(&self.model.value, caret.byte_index))
                }
            }
            "left" | "right" => {
                let direction = if key == "left" {
                    VisualDirection::Left
                } else {
                    VisualDirection::Right
                };
                paragraph::visual_target(geometry.layout.as_ref(), anchor, caret, direction, modifiers.shift)?
            }
            _ => return None,
        };
        self.set_position(next, modifiers.shift);
        self.preferred_x = preferred;
        Some(())
    }

    pub(super) fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) {
            return;
        }
        if !self.model.enabled {
            cx.stop_propagation();
            return;
        }

        if self.marked_range.is_some() {
            return;
        }
        let secondary = event.keystroke.modifiers.secondary(cx);
        let mac = cx.platform_info().is_mac();
        let (word, line) = paragraph::key_units(event.keystroke.modifiers, mac);
        if self.navigate(event, word, line, mac).is_some() {
            self.ensure_cursor_visible();
            self.pause_caret_blink(cx);
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let key = event.keystroke.key.as_str();
        if matches!(key, "backspace" | "delete") && !self.state.has_selection() {
            let caret = self.positions().1;
            let backward = key == "backspace";
            let boundary = if line {
                self.geometry()
                    .and_then(|g| g.line_bounds(caret))
                    .map_or(caret.byte_index, |range| if backward { range.start } else { range.end })
            } else {
                match (backward, word) {
                    (true, true) => paragraph::previous_word(&self.model.value, caret.byte_index),
                    (false, true) => paragraph::next_word(&self.model.value, caret.byte_index),
                    (true, false) => paragraph::previous_grapheme(&self.model.value, caret.byte_index),
                    (false, false) => paragraph::next_grapheme(&self.model.value, caret.byte_index),
                }
            };
            if boundary == caret.byte_index {
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            self.set_position(at(boundary), true);
        }
        let clipboard_text = if secondary && event.keystroke.key == "v" {
            cx.read_from_clipboard().and_then(|item| item.text()).map(|text| normalize(&text))
        } else {
            None
        };
        let result = handle_key_down(
            &mut self.state,
            self.model.value.as_ref(),
            event,
            secondary,
            clipboard_text.as_deref(),
            EditableTextPolicy {
                multiline: true,
                submit_on_enter: false,
                strip_newlines_on_paste: false,
                allow_tab_character: false,
                clear_on_escape: self.model.clean_on_escape,
                max_clipboard_paste_bytes: self.model.max_clipboard_paste_bytes,
            },
        );

        if let Some(text) = result.clipboard_write.clone() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }

        if let Some(navigation) = result.focus_navigation {
            match navigation {
                FocusNavigation::Next => window.focus_next(cx),
                FocusNavigation::Prev => window.focus_prev(cx),
            }
        }

        if result.handled {
            if secondary && key == "a" {
                self.reset_affinity();
            }
            window.prevent_default();
            cx.stop_propagation();
        }

        if result.changed {
            self.model.value = result.value.into();
            self.marked_range = None;
            self.recompute_invalid();
            self.emit_change(cx);
        }

        if result.changed || result.handled {
            self.ensure_cursor_visible();
            self.pause_caret_blink(cx);
            cx.notify();
        }
    }

    pub(super) fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut char_offset = 0usize;
        let mut utf16_count = 0usize;

        for ch in self.model.value.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            char_offset += 1;
        }

        char_offset
    }

    pub(super) fn offset_to_utf16(&self, offset: usize) -> usize {
        self.model.value.chars().take(offset).map(char::len_utf16).sum()
    }

    pub(super) fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    pub(super) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub(super) fn selected_range(&self) -> Range<usize> {
        self.state
            .selection_range()
            .map(|(start, end)| start..end)
            .unwrap_or(self.state.cursor..self.state.cursor)
    }

    pub(super) fn replace_char_range(
        &mut self,
        range: Range<usize>,
        new_text: &str,
        selected_range_utf16: Option<Range<usize>>,
        mark_text: bool,
        cx: &mut Context<Self>,
    ) {
        let mut chars = self.model.value.chars().collect::<Vec<_>>();
        chars.splice(range.clone(), new_text.chars());
        self.model.value = chars.into_iter().collect::<String>().into();

        let inserted_len = new_text.chars().count();
        if let Some(range_utf16) = selected_range_utf16 {
            let mut rel_start = 0usize;
            let mut rel_end = 0usize;
            let mut utf16_count = 0usize;
            for (ix, ch) in new_text.chars().enumerate() {
                if utf16_count < range_utf16.start {
                    rel_start = ix + 1;
                }
                if utf16_count < range_utf16.end {
                    rel_end = ix + 1;
                }
                utf16_count += ch.len_utf16();
            }
            self.state.selection_anchor = Some(range.start + rel_start);
            self.state.cursor = range.start + rel_end;
        } else {
            self.state.clear_selection();
            self.state.cursor = range.start + inserted_len;
        }

        self.marked_range = if mark_text && inserted_len > 0 {
            Some(range.start..range.start + inserted_len)
        } else {
            None
        };
        self.state.preferred_column = None;
        self.recompute_invalid();
        self.emit_change(cx);
        self.ensure_cursor_visible();
        cx.notify();
    }
}

impl EntityInputHandler for TextArea {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        adjusted_range.replace(self.range_to_utf16(&range));
        Some(self.model.value.chars().skip(range.start).take(range.end.saturating_sub(range.start)).collect())
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.model.value.encode_utf16().count())
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.range_from_utf16(&range);
        self.reset_affinity();
        self.state.set_cursor(range.start, false);
        self.state.set_cursor(range.end, true);
        self.ensure_cursor_visible();
        self.pause_caret_blink(cx);
        cx.notify();
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range()),
            reversed: self.state.selection_anchor.is_some_and(|anchor| anchor > self.state.cursor),
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range());
        self.replace_char_range(range, &normalize(text), None, false, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range());
        self.replace_char_range(range, &normalize(new_text), new_selected_range, true, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let Some(geometry) = self.geometry() else {
            return Some(element_bounds);
        };
        let bytes = self.position(range.start).byte_index..self.position(range.end).byte_index;
        geometry.bounds_for_range(bytes, self.positions().1)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let hit = self.hit(point)?;
        Some(self.model.value[..hit.byte_index].encode_utf16().count())
    }
}
