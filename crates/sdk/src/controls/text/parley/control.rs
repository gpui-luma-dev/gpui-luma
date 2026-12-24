//! The control: construction from a builder, setters, accessors, focus and the caret blink.

use super::*;

impl ParleyTextField {
    /// Start building a field, as `crate::controls::textfield::new(id)`.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> ParleyTextFieldBuilder {
        ParleyTextFieldBuilder::new(id)
    }

    /// The control a builder describes; `spawn` also binds its callbacks.
    pub(crate) fn from_builder(mut builder: ParleyTextFieldBuilder, cx: &mut Context<Self>) -> Self {
        let theme = builder.resolve_theme(cx);
        let template = builder.take_template(theme.clone());
        let scrollbar = builder.rows.map(|_| {
            Scrollbar::new(format!("{}-scrollbar", builder.id))
                .orientation(ScrollbarOrientation::Vertical)
                .spawn(cx)
        });
        // The bar scrolls the text; the text's own scroll position is the source of truth.
        let scrollbar_subscription = scrollbar.as_ref().map(|bar| {
            cx.subscribe(bar, |this: &mut Self, _, event: &ScrollbarEvent, cx| {
                if let ScrollbarEvent::ValueChanged { value } = event {
                    this.scroll = px(*value);
                    cx.notify(); // The next prepare clamps the offset.
                }
            })
        });
        let mut this = Self {
            id: builder.id,
            theme,
            template,
            font: builder.font,
            rows: builder.rows,
            resize: None,
            scrollbar,
            scrollable: false,
            max_scroll: px(0.0),
            scrollbar_sync: None,
            scroll_interaction: builder.scroll_interaction,
            pointer_focus: builder.pointer_focus,
            _scrollbar_subscription: scrollbar_subscription,
            direction: builder.direction,
            honors_direction: false,
            enabled: builder.enabled,
            options: builder.options.clone(),
            invalid: false,
            attachments: AttachmentHost::default(),
            value_to_commit: None,
            change_count: 0,
            submit_count: 0,
            focus_count: 0,
            blur_count: 0,
            validator: builder.validator.clone(),
            aria_label: builder.aria_label.clone(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            group: None,
            value: String::new(),
            revision: 0,
            measured: Cell::new(None),
            placeholder: builder.placeholder,
            preferred_x: None,
            anchor: at(0),
            caret: at(0),
            marked: None,
            focus: cx.focus_handle().tab_stop(builder.enabled && builder.options.tab_stop),
            focused: false,
            hovered: false,
            dragging: false,
            drag_position: None,
            autoscroll_epoch: 0,
            autoscroll_task: Task::ready(()),
            overrides: builder.overrides,
            scroll: px(0.0),
            reveal_caret: false,
            caret_visible: false,
            caret_epoch: 0,
            caret_task: Task::ready(()),
            geometry: None,
            layout_error: None,
        };
        this.value = this.normalize(&builder.value);
        this.anchor = at(this.value.len());
        this.caret = this.anchor;
        this.recompute_invalid();
        // A theme change re-resolves the look and repaints, even when no ancestor re-renders; the measured width of a
        // one-line field depends on the font and size the look gives.
        crate::theme::observe_theme_revision(cx, |this, cx| {
            this.measured.set(None);
            cx.notify();
        })
        .detach();
        this
    }

    /// The validator's verdict on the current text, if there is a validator.
    pub(super) fn recompute_invalid(&mut self) {
        if let Some(validator) = &self.validator {
            self.invalid = !validator(&self.value());
        }
    }

    /// Mark the text invalid (or valid) until the validator next runs.
    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        if self.invalid != invalid {
            self.invalid = invalid;
            cx.notify();
        }
    }

    pub fn is_invalid(&self) -> bool {
        self.invalid
    }

    pub fn set_validator(&mut self, validator: Option<Validator>, cx: &mut Context<Self>) {
        self.validator = validator;
        self.recompute_invalid();
        cx.notify();
    }

    pub fn set_tab_stop(&mut self, tab_stop: bool, cx: &mut Context<Self>) {
        self.options.tab_stop = tab_stop;
        self.focus = self.focus.clone().tab_stop(self.enabled && tab_stop);
        cx.notify();
    }

    pub fn set_clean_on_escape(&mut self, clean_on_escape: bool, cx: &mut Context<Self>) {
        self.options.clean_on_escape = clean_on_escape;
        cx.notify();
    }

    pub fn set_max_clipboard_paste_bytes(&mut self, max_bytes: Option<usize>, cx: &mut Context<Self>) {
        self.options.max_clipboard_paste_bytes = max_bytes;
        cx.notify();
    }

    /// Replace the text, putting the caret at its end; emits no `Change`.
    /// Replaces the text and clears the undo history.
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.group = None;
        self.value = self.normalize(&value.into());
        self.revision += 1;
        self.marked = None;
        self.geometry = None;
        self.recompute_invalid();
        if self.value_to_commit.is_some() {
            self.value_to_commit = Some(self.value());
        }
        self.anchor = at(self.value.len());
        self.set_caret(self.anchor, false, cx);
    }

    /// How many `ValueChanged` events the field has emitted.
    pub fn change_count(&self) -> usize {
        self.change_count
    }

    /// How many `Submit` events the field has emitted.
    pub fn submit_count(&self) -> usize {
        self.submit_count
    }

    /// How many times the field gained focus.
    pub fn focus_count(&self) -> usize {
        self.focus_count
    }

    /// How many times the field lost focus.
    pub fn blur_count(&self) -> usize {
        self.blur_count
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<UiText>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Replace or clear the accessible name without changing the value.
    pub fn set_aria_label(&mut self, label: Option<UiText>, cx: &mut Context<Self>) {
        self.aria_label = label;
        cx.notify();
    }

    /// A disabled control takes no focus, pointer or keyboard input and draws dimmed.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        self.focus = self.focus.clone().tab_stop(enabled && self.options.tab_stop);
        if !enabled {
            self.hovered = false;
            self.dragging = false;
        }
        cx.notify();
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether a pointer press in a text area takes keyboard focus, as the SDK text area's.
    pub fn pointer_focus_policy(&self) -> PointerFocusPolicy {
        self.pointer_focus
    }

    /// Change the pointer-focus policy without resetting focus, selection or position.
    pub fn set_pointer_focus_policy(&mut self, policy: PointerFocusPolicy, cx: &mut Context<Self>) {
        self.pointer_focus = policy;
        cx.notify();
    }

    /// Current wheel settings, as the SDK text area's.
    pub fn scroll_interaction(&self) -> ScrollInteraction {
        self.scroll_interaction
    }

    /// Change wheel eligibility without resetting focus, selection or position.
    pub fn set_wheel_scroll_policy(&mut self, policy: WheelScrollPolicy, cx: &mut Context<Self>) {
        self.scroll_interaction.wheel = policy;
        cx.notify();
    }

    /// Change the boundary policy without resetting focus, selection or position.
    pub fn set_scroll_boundary_policy(&mut self, policy: ScrollBoundaryPolicy, cx: &mut Context<Self>) {
        self.scroll_interaction.boundary = policy;
        cx.notify();
    }

    /// Change the wheel focus scope without resetting focus, selection or position.
    pub fn set_wheel_focus_scope(&mut self, policy: WheelFocusScope, cx: &mut Context<Self>) {
        self.scroll_interaction.focus_scope = policy;
        cx.notify();
    }

    /// The interaction state the field draws with, as the SDK's `TextField::state`.
    pub fn state(&self) -> TextFieldState {
        TextFieldState {
            hovered: self.hovered,
            focused: self.focused,
            focus_visible: self.focused,
            invalid: self.invalid,
            ..TextFieldState::default()
        }
    }

    /// Draw with another theme and chrome template, as the Workshop binds a stylesheet. The theme gives the text's
    /// colours and metrics and the template draws the chrome, so they are replaced together.
    pub fn set_theme_and_template(
        &mut self,
        theme: Arc<dyn TextFieldTheme>,
        template: Arc<dyn ParleyFieldTemplate>,
        cx: &mut Context<Self>,
    ) {
        self.theme = theme;
        self.template = template;
        self.revision += 1;
        cx.notify();
    }

    /// Replace the template that draws the control's chrome, as the SDK text field's `set_template`.
    pub fn set_template(&mut self, template: Arc<dyn ParleyFieldTemplate>, cx: &mut Context<Self>) {
        self.template = template;
        self.invalidate_layout();
        cx.notify();
    }

    /// Set the font family of the text and of the chrome's placeholder, as the SDK text field's `set_font_family`.
    pub fn set_font_family(&mut self, family: SharedString, cx: &mut Context<Self>) {
        self.font.family = family.clone();
        self.overrides = std::mem::take(&mut self.overrides).set(
            PartId::ROOT,
            Prop::<Arc<str>>::new("font_family"),
            Arc::<str>::from(family.as_ref()),
        );
        self.invalidate_layout();
        cx.notify();
    }

    /// Replace the control's style overrides, as the SDK text field's `set_overrides`.
    pub fn set_overrides(&mut self, overrides: Overrides, cx: &mut Context<Self>) {
        self.overrides = overrides;
        self.invalidate_layout();
        cx.notify();
    }

    /// Drop what depends on the font, size or chrome: the measured width and the last laid-out geometry.
    fn invalidate_layout(&mut self) {
        self.revision += 1;
        self.measured.set(None);
        self.geometry = None;
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.anchor = at(0);
        self.set_caret(at(self.value.len()), true, cx);
    }

    /// Copy the selection to the clipboard, with line breaks as `\n`.
    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        let range = self.selected_range();
        if !range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.value[range].to_owned()));
        }
    }

    pub fn cut_selection(&mut self, cx: &mut Context<Self>) {
        let range = self.selected_range();
        if !range.is_empty() {
            self.copy_selection(cx);
            self.replace(range, "", None, false, cx);
        }
    }

    /// Replace the selection with the clipboard text, capped at
    /// `max_clipboard_paste_bytes`; a field drops its line breaks.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = cap_paste(&text, self.options.max_clipboard_paste_bytes).to_owned();
            self.replace(self.selected_range(), &text, None, false, cx);
        }
    }

    /// The text, with a text area's line breaks as `\n`.
    pub fn value(&self) -> String {
        self.value.clone()
    }

    /// The lines a text area shows; `None` for a one-line field.
    pub fn visible_rows(&self) -> Option<usize> {
        self.rows
    }

    pub fn is_multiline(&self) -> bool {
        self.rows.is_some()
    }

    /// Stored form of inserted text: line breaks per the control, and no other
    /// control characters, as the SDK's typed-text filter; tabs only with
    /// `allow_tab_character`.
    pub(super) fn normalize(&self, text: &str) -> String {
        let lines = if self.is_multiline() {
            multi_line(text)
        } else {
            single_line(text)
        };
        let tabs = self.options.allow_tab_character;
        lines
            .chars()
            .filter(|ch| !ch.is_control() || (self.is_multiline() && *ch == LINE_SEPARATOR) || (tabs && *ch == '\t'))
            .collect()
    }

    /// Logical selection as (anchor, caret) positions.
    pub fn selection(&self) -> (ParagraphPosition, ParagraphPosition) {
        (self.anchor, self.caret)
    }

    pub fn scroll(&self) -> Pixels {
        self.scroll
    }

    /// Whether the field has been laid out and painted, so its geometry (hit testing, the caret) is known.
    pub fn is_laid_out(&self) -> bool {
        self.geometry.is_some()
    }

    /// How far a text area can scroll, in pixels; zero while its text fits.
    pub fn max_scroll(&self) -> Pixels {
        self.max_scroll
    }

    pub fn layout_error(&self) -> Option<&str> {
        self.layout_error.as_deref()
    }

    pub(super) fn selected_range(&self) -> Range<usize> {
        let (a, b) = (self.anchor.byte_index, self.caret.byte_index);
        a.min(b)..a.max(b)
    }

    pub(super) fn utf16_range(&self, range: Range<usize>) -> Range<usize> {
        self.value[..range.start].encode_utf16().count()..self.value[..range.end].encode_utf16().count()
    }

    pub(super) fn byte_range(&self, range: Range<usize>) -> Range<usize> {
        byte_from_utf16(&self.value, range.start)..byte_from_utf16(&self.value, range.end.max(range.start))
    }

    pub(super) fn sync_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        let focused = self.focus.is_focused(window);
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        self.dragging = false;
        if focused {
            // As the SDK: Tab into the field selects all of it; a click does not.
            if self.options.select_all_on_tab_focus && window.last_input_was_keyboard() {
                self.anchor = at(0);
                self.caret = at(self.value.len());
            }
            self.reveal_caret = true;
            self.focus_count += 1;
            self.value_to_commit = Some(self.value());
            self.start_caret_blink(cx);
        } else {
            // A composition ends with the focus; its text stays.
            self.marked = None;
            self.blur_count += 1;
            if self.value_to_commit.take().is_some_and(|before| before != self.value()) {
                cx.emit(ParleyTextFieldEvent::Commit { value: self.value() });
            }
            if self.options.select_all_on_tab_focus {
                self.caret = at(self.value.len());
                self.anchor = self.caret;
            }
            self.caret_epoch += 1;
            self.caret_visible = false;
        }
        cx.emit(ParleyTextFieldEvent::FocusChanged { focused });
    }

    pub(super) fn emit_change(&mut self, cx: &mut Context<Self>) {
        self.change_count += 1;
        cx.emit(ParleyTextFieldEvent::ValueChanged { value: self.value() });
    }

    pub(super) fn start_caret_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.schedule_blink(CARET_BLINK, cx);
    }

    pub(super) fn pause_caret_blink(&mut self, cx: &mut Context<Self>) {
        if self.focused {
            self.caret_visible = true;
            self.schedule_blink(CARET_PAUSE, cx);
        }
    }

    pub(super) fn schedule_blink(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.caret_epoch += 1;
        let epoch = self.caret_epoch;
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.focused && this.caret_epoch == epoch {
                        this.caret_visible = !this.caret_visible;
                        this.schedule_blink(CARET_BLINK, cx);
                        cx.notify();
                    }
                });
            }
        });
    }
}
