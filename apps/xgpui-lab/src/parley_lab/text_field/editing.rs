//! Editing: the caret, replacing and deleting text, horizontal movement, and undo and redo.

use super::*;

/// Text and selection before an edit, for undo and redo.
#[derive(Clone)]
pub(super) struct Snapshot {
    pub(super) value: String,
    pub(super) anchor: ParagraphPosition,
    pub(super) caret: ParagraphPosition,
}

/// Kinds of edit that join one undo step while they continue without the
/// caret moving: a run of typing, a run of deleting, or one IME composition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditGroup {
    Typing,
    Deleting,
    Composing,
}

/// Undo steps kept; older steps are dropped.
pub(super) const MAX_UNDO_STEPS: usize = 100;

// Public API mirrors the SDK text field (undo state); the lab page uses only part of it.
#[allow(dead_code)]
impl ParleyTextField {
    pub(super) fn set_caret(&mut self, caret: ParagraphPosition, extend: bool, cx: &mut Context<Self>) {
        self.group = None; // Moving the caret ends a run of typing or deleting.
        self.caret = caret;
        if !extend {
            self.anchor = caret;
        }
        self.preferred_x = None; // Vertical moves set it again afterwards.
        self.reveal_caret = true;
        self.pause_caret_blink(cx);
        cx.notify();
    }

    pub(super) fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        selected: Option<Range<usize>>,
        mark: bool,
        cx: &mut Context<Self>,
    ) {
        let inserted = self.normalize(text);
        // `selected` is UTF-16 within `text`; map it through line-break normalization.
        let selected = selected
            .map(|r| {
                self.normalize(&text[..byte_from_utf16(text, r.start)]).len()
                    ..self.normalize(&text[..byte_from_utf16(text, r.end.max(r.start))]).len()
            })
            .unwrap_or(inserted.len()..inserted.len());
        let changed = self.value[range.clone()] != inserted;
        let group = if mark || self.marked.is_some() {
            Some(EditGroup::Composing)
        } else if inserted.is_empty() {
            Some(EditGroup::Deleting)
        } else if inserted.graphemes(true).count() == 1 {
            Some(EditGroup::Typing)
        } else {
            None // Paste, multi-character input: a step of its own.
        };
        if changed {
            // Typing over a selection starts a new step, then continues it.
            let continues =
                group.is_some() && group == self.group && (group != Some(EditGroup::Typing) || range.is_empty());
            if !continues {
                self.push_undo();
            }
            self.redo_stack.clear();
        }
        self.group = group;
        self.value.replace_range(range.clone(), &inserted);
        self.revision += 1;
        self.marked = (mark && !inserted.is_empty()).then(|| range.start..range.start + inserted.len());
        self.anchor = at(range.start + selected.start);
        self.caret = at(range.start + selected.end);
        // Never answer hit tests or IME geometry from a previous revision.
        self.geometry = None;
        self.reveal_caret = true;
        if changed {
            self.recompute_invalid();
            self.emit_change(cx);
        }
        self.pause_caret_blink(cx);
        cx.notify();
    }

    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot { value: self.value.clone(), anchor: self.anchor, caret: self.caret }
    }

    pub(super) fn push_undo(&mut self) {
        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Restore the text and selection from before the last edit step.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.marked.is_none()
            && let Some(snapshot) = self.undo_stack.pop()
        {
            self.redo_stack.push(self.snapshot());
            self.restore(snapshot, cx);
        }
    }

    /// Reapply the last undone edit step.
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if self.marked.is_none()
            && let Some(snapshot) = self.redo_stack.pop()
        {
            self.undo_stack.push(self.snapshot());
            self.restore(snapshot, cx);
        }
    }

    pub(super) fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.value = snapshot.value;
        self.anchor = snapshot.anchor;
        self.caret = snapshot.caret;
        self.group = None;
        self.marked = None;
        self.revision += 1;
        self.geometry = None;
        self.reveal_caret = true;
        self.recompute_invalid();
        self.emit_change(cx);
        self.pause_caret_blink(cx);
        cx.notify();
    }

    pub(super) fn delete(&mut self, backward: bool, word: bool, line: bool, cx: &mut Context<Self>) {
        let mut range = self.selected_range();
        if range.is_empty() {
            let index = self.caret.byte_index;
            // To the visual line's end in a text area, the text's end in a field.
            let line_ends = self.line_bounds().filter(|_| self.is_multiline()).unwrap_or(0..self.value.len());
            if backward {
                range.start = match (line, word) {
                    (true, _) => line_ends.start.min(index),
                    (_, true) => previous_word(&self.value, index),
                    _ => previous_grapheme(&self.value, index),
                };
            } else {
                range.end = match (line, word) {
                    (true, _) => line_ends.end.max(index),
                    (_, true) => next_word(&self.value, index),
                    _ => next_grapheme(&self.value, index),
                };
            }
        }
        if !range.is_empty() {
            self.replace(range, "", None, false, cx);
        }
    }

    pub(super) fn move_horizontal(&mut self, direction: VisualDirection, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let extend = modifiers.shift;
        if modifiers.secondary(cx) {
            // Line start/end: logical, as in a single-line native field.
            let end = matches!(direction, VisualDirection::Right) != self.is_rtl();
            self.move_to_line_end(end, extend, cx);
            return;
        }
        if modifiers.alt {
            let forward = matches!(direction, VisualDirection::Right) != self.is_rtl();
            let index = self.caret.byte_index;
            let next = if forward {
                next_word(&self.value, index)
            } else {
                previous_word(&self.value, index)
            };
            self.set_caret(at(next), extend, cx);
            return;
        }
        let Some(layout) = self.geometry.as_ref().map(|geometry| geometry.layout.clone()) else {
            return;
        };
        if self.anchor.byte_index != self.caret.byte_index && !extend {
            // Collapse to the selection edge on the side of the key.
            let (Ok(a), Ok(b)) = (layout.caret_bounds(self.anchor), layout.caret_bounds(self.caret)) else {
                return;
            };
            let anchor_left = a.left() <= b.left();
            let edge = if anchor_left == matches!(direction, VisualDirection::Left) {
                self.anchor
            } else {
                self.caret
            };
            self.set_caret(edge, false, cx);
            return;
        }
        if let Ok(next) = layout.move_visual(self.caret, direction) {
            self.set_caret(next, extend, cx);
        }
    }

    /// To the logical start or end of the visual line (a text area) or the text (a field).
    pub(super) fn move_to_line_end(&mut self, end: bool, extend: bool, cx: &mut Context<Self>) {
        let ends = self.line_bounds().filter(|_| self.is_multiline()).unwrap_or(0..self.value.len());
        let target = if end {
            // A wrapped line's end sits before the next line: keep the caret on this row.
            ParagraphPosition { byte_index: ends.end, affinity: TextAffinity::Upstream }
        } else {
            at(ends.start)
        };
        self.set_caret(target, extend, cx);
    }

    /// Base direction where the caret is: right-to-left if its visual line's
    /// logical start is right of its logical end. A text area's lines each have
    /// their own direction.
    pub(super) fn is_rtl(&self) -> bool {
        // A set direction is every line's base direction, wherever the text system
        // honors it. Neutral text (digits, an empty line) can't show it visually.
        if self.direction != TextDirection::Auto && self.honors_direction {
            return self.direction == TextDirection::RightToLeft;
        }
        let (Some(geometry), Some(ends)) = (&self.geometry, self.line_bounds()) else {
            return false;
        };
        let end = ParagraphPosition { byte_index: ends.end, affinity: TextAffinity::Upstream };
        let (Ok(start), Ok(end)) = (geometry.layout.caret_bounds(at(ends.start)), geometry.layout.caret_bounds(end))
        else {
            return false;
        };
        start.left() > end.left()
    }
}
