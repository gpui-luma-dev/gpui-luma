use crate::infra::label::UiText;
use crate::infra::attachments::{AttachmentHost, AttachmentTarget};
use crate::theme::InteractionState;
use std::sync::Arc;
use std::{ops::Range, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, DragMoveEvent, ElementInputHandler, Empty, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Render, SharedString, Task, ParagraphPosition, TextAffinity, VisualDirection, UTF16Selection, Window, canvas, div,
    font, point, px, prelude::*,
};

use super::{TextFieldBuilder, TextFieldRenderModel, TextFieldState, TextFieldTemplateHandlers, model::TextFieldModel};
use crate::controls::text::{
    field, EditableTextPolicy, FocusNavigation, cap_clipboard_paste, handle_key_down, select_all,
    paragraph::{self, at, Geometry},
};
use crate::style::lss::{Overrides, Prop};
use crate::theme::observe_theme_revision;
use crate::style::lss::{PartId, Resolved};

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum TextFieldEvent {
    ValueChanged {
        value: String,
    },
    /// Focus left and the user had changed the value. Enter reports `Submit` instead; leaving after that without further edits reports nothing.
    Commit {
        value: String,
    },
    Submit {
        value: String,
    },
    FocusChanged {
        focused: bool,
    },
    /// The pointer moved onto (`hovered`) or off the field.
    HoverChanged {
        hovered: bool,
    },
}

#[derive(Clone, Debug)]
pub struct TextFieldDrag {
    id: SharedString,
}

impl TextFieldDrag {
    pub(crate) fn new(id: SharedString) -> Self {
        Self { id }
    }
}

impl Render for TextFieldDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

type ListboxAction = dyn Fn(bool, &mut Window, &mut App);

struct ListboxPopup {
    expanded: bool,
    // The field keeps the listener while each rendered action needs its own handle.
    set_expanded: std::rc::Rc<ListboxAction>,
}

pub struct TextFieldControl {
    listbox: Option<ListboxPopup>,
    attachments: AttachmentHost,
    model: TextFieldModel,
    state: TextFieldState,
    focus_handle: FocusHandle,
    theme_epoch: u64,
    change_count: usize,
    submit_count: usize,
    focus_count: usize,
    blur_count: usize,
    /// The value as of focus arriving or the last submit, while focused.
    value_to_commit: Option<String>,
    caret_visible: bool,
    caret_paused: bool,
    caret_epoch: usize,
    caret_task: Task<()>,
    mouse_selecting: bool,
    suppress_select_all_on_next_focus: bool,
    marked_range: Option<Range<usize>>,
    horizontal_scroll: Pixels,
    layout_cache: Option<Geometry>,
    caret_affinity: TextAffinity,
    anchor_affinity: TextAffinity,
}

impl EventEmitter<TextFieldEvent> for TextFieldControl {}

impl crate::controls::text::accessibility::Editor for TextFieldControl {
    fn text_geometry(&self) -> Option<&crate::controls::text::paragraph::Geometry> {
        self.geometry()
    }

    fn editable_value(&self) -> Option<&str> {
        self.model.enabled.then_some(&self.model.value)
    }
}

impl TextFieldControl {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> TextFieldBuilder {
        TextFieldBuilder::new(id)
    }

    pub(crate) fn from_builder(builder: TextFieldBuilder, cx: &mut Context<Self>) -> Self {
        let state = TextFieldState { cursor: builder.model.value.chars().count(), ..Default::default() };

        let mut this = Self {
            listbox: None,
            attachments: AttachmentHost::with_accessible_role(gpui::Role::TextInput),
            model: builder.model,
            state,
            focus_handle: cx.focus_handle().tab_stop(true),
            theme_epoch: 0,
            change_count: 0,
            submit_count: 0,
            focus_count: 0,
            blur_count: 0,
            value_to_commit: None,
            caret_visible: false,
            caret_paused: false,
            caret_epoch: 0,
            caret_task: Task::ready(()),
            mouse_selecting: false,
            suppress_select_all_on_next_focus: false,
            marked_range: None,
            horizontal_scroll: px(0.0),
            layout_cache: None,
            caret_affinity: TextAffinity::Downstream,
            anchor_affinity: TextAffinity::Downstream,
        };
        this.focus_handle = this.focus_handle.clone().tab_stop(this.model.enabled && this.model.tab_stop);
        this.recompute_invalid();
        observe_theme_revision(cx, |this, cx| {
            this.layout_cache = None;
            this.theme_epoch = this.theme_epoch.wrapping_add(1);
            cx.notify();
        })
        .detach();
        this
    }

    pub fn value(&self) -> String {
        self.model.value.to_string()
    }

    pub fn state(&self) -> TextFieldState {
        self.state
    }

    pub fn change_count(&self) -> usize {
        self.change_count
    }

    pub fn submit_count(&self) -> usize {
        self.submit_count
    }

    pub fn focus_count(&self) -> usize {
        self.focus_count
    }

    pub fn blur_count(&self) -> usize {
        self.blur_count
    }

    pub fn is_focused(&self) -> bool {
        self.state.focused
    }

    /// Whether the control takes input.
    pub fn is_enabled(&self) -> bool {
        self.model.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }

        self.model.enabled = enabled;
        self.focus_handle = self.focus_handle.clone().tab_stop(enabled && self.model.tab_stop);
        if !enabled {
            if self.state.hovered {
                self.state.set_hovered(false);
                cx.emit(TextFieldEvent::HoverChanged { hovered: false });
            }
            self.mouse_selecting = false;
        }
        cx.notify();
    }

    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        if self.state.invalid != invalid {
            self.state.set_invalid(invalid);
            cx.notify();
        }
    }

    pub fn set_tab_stop(&mut self, tab_stop: bool, cx: &mut Context<Self>) {
        self.model.tab_stop = tab_stop;
        self.focus_handle = self.focus_handle.clone().tab_stop(self.model.enabled && tab_stop);
        cx.notify();
    }

    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.reset_affinity();
        self.model.value = value.into().into();
        self.state.cursor = self.model.value.chars().count();
        self.state.clear_selection();
        self.state.preferred_column = None;
        self.marked_range = None;
        self.recompute_invalid();
        if self.value_to_commit.is_some() {
            self.value_to_commit = Some(self.model.value.to_string());
        }
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        select_all(&mut self.state, self.model.value.chars().count());
        self.state.preferred_column = None;
        cx.notify();
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        let range = self.selected_range();
        if range.start < range.end {
            let text = self.model.value.chars().skip(range.start).take(range.len()).collect::<String>();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub fn cut_selection(&mut self, cx: &mut Context<Self>) {
        let range = self.selected_range();
        if range.start >= range.end {
            return;
        }

        let mut chars = self.model.value.chars().collect::<Vec<_>>();
        let text = chars[range.clone()].iter().collect::<String>();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        chars.drain(range.clone());
        self.model.value = chars.into_iter().collect::<String>().into();
        self.state.cursor = range.start;
        self.state.clear_selection();
        self.state.preferred_column = None;
        self.marked_range = None;
        self.emit_change(cx);
        cx.notify();
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let text = cap_clipboard_paste(&text, self.model.max_clipboard_paste_bytes).replace(['\n', '\r'], "");
        if text.is_empty() {
            return;
        }

        let range = self.selected_range();
        let mut chars = self.model.value.chars().collect::<Vec<_>>();
        chars.splice(range.clone(), text.chars());
        self.model.value = chars.into_iter().collect::<String>().into();
        self.state.cursor = range.start + text.chars().count();
        self.state.clear_selection();
        self.state.preferred_column = None;
        self.marked_range = None;
        self.emit_change(cx);
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<UiText>, cx: &mut Context<Self>) {
        self.model.placeholder = placeholder.into();
        cx.notify();
    }

    /// Replace or clear the accessible name without changing the value.
    pub fn set_aria_label(&mut self, label: Option<UiText>, cx: &mut Context<Self>) {
        self.model.aria_label = label;
        cx.notify();
    }

    pub fn set_clean_on_escape(&mut self, clean_on_escape: bool, cx: &mut Context<Self>) {
        self.model.clean_on_escape = clean_on_escape;
        cx.notify();
    }

    pub fn set_max_clipboard_paste_bytes(&mut self, max_bytes: Option<usize>, cx: &mut Context<Self>) {
        self.model.max_clipboard_paste_bytes = max_bytes;
        cx.notify();
    }

    pub fn set_validator(&mut self, validator: Option<super::model::Validator>, cx: &mut Context<Self>) {
        self.model.validator = validator;
        self.recompute_invalid();
        cx.notify();
    }

    pub fn set_template(&mut self, template: Arc<dyn super::TextFieldTemplate>, cx: &mut Context<Self>) {
        self.model.template = template;
        self.layout_cache = None;
        cx.notify();
    }

    pub fn set_font_family(&mut self, family: SharedString, cx: &mut Context<Self>) {
        self.model.overrides = std::mem::take(&mut self.model.overrides).set(
            PartId::ROOT,
            Prop::<Arc<str>>::new("font_family"),
            Arc::<str>::from(family.as_ref()),
        );
        self.layout_cache = None;
        cx.notify();
    }

    /// Replace this field's style overrides (#433).
    pub fn set_overrides(&mut self, overrides: Overrides, cx: &mut Context<Self>) {
        self.model.overrides = overrides;
        self.layout_cache = None;
        cx.notify();
    }

    /// The field's resolved style: the template's, with the compact size.
    fn resolved_style(&self) -> Arc<Resolved> {
        let template = &self.model.template;
        let mut overrides = Overrides::new();
        if self.model.compact {
            let geometry = crate::theme::stylesheet::SharedGeometry::sdk();
            overrides = overrides
                .set(PartId::ROOT, Prop::<f32>::new("padding_y"), geometry.compact_textfield_padding_y)
                .set(PartId::ROOT, Prop::<f32>::new("height"), geometry.compact_textfield_height);
        }
        overrides = overrides.merge(&self.model.overrides);
        template.resolve_style(self.state, self.model.enabled, &overrides)
    }

    fn render_model_with_offsets<'a>(
        &'a self,
        placeholder: &'a SharedString,
        character_offsets: Vec<f32>,
        style: Arc<Resolved>,
    ) -> TextFieldRenderModel<'a> {
        TextFieldRenderModel {
            id: &self.model.id,
            placeholder,
            value: &self.model.value,
            prefix_icon: self.model.prefix_icon.as_ref(),
            enabled: self.model.enabled,
            full_width: self.model.full_width,
            state: self.state,
            caret_visible: self.state.focused && self.model.enabled && self.caret_visible,
            horizontal_scroll: self.horizontal_scroll.as_f32(),
            character_offsets,
            marked_range: self.marked_range.clone(),
            style,
        }
    }

    /// Keep the editable value, focus and popup actions on one accessibility node.
    pub(crate) fn attach_listbox(&mut self, set_expanded: impl Fn(bool, &mut Window, &mut App) + 'static) {
        self.attachments.set_accessible_role(gpui::Role::EditableComboBox);
        self.listbox = Some(ListboxPopup { expanded: false, set_expanded: std::rc::Rc::new(set_expanded) });
    }

    pub(crate) fn set_listbox_expanded(&mut self, expanded: bool) {
        if let Some(listbox) = &mut self.listbox {
            listbox.expanded = expanded;
        }
    }

    fn input_root(
        &self,
        input_root: gpui::Stateful<gpui::Div>,
        placeholder: &SharedString,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let input_root = self
            .attachments
            .render(
                input_root,
                InteractionState {
                    hovered: self.state.hovered,
                    focused: self.state.focused,
                    disabled: !self.model.enabled,
                    ..Default::default()
                },
                cx,
            )
            .when(self.model.enabled, |root| root.track_focus(&self.focus_handle))
            .tab_stop(self.model.enabled && self.model.tab_stop);
        let input_root = if let Some(listbox) = &self.listbox
            && gpui::Element::a11y_role(&input_root) == Some(gpui::Role::EditableComboBox)
        {
            use gpui::accesskit::Action;
            let expand = !listbox.expanded;
            input_root.aria_expanded(listbox.expanded).when(self.model.enabled, |root| {
                let set_expanded = listbox.set_expanded.clone();
                let action = if expand { Action::Expand } else { Action::Collapse };
                root.on_a11y_action(action, move |_, window, cx| set_expanded(expand, window, cx))
            })
        } else {
            input_root
        };
        field::accessible(
            input_root,
            self.model.value.clone(),
            placeholder,
            self.model.aria_label.as_ref().map(|name| name.resolve(cx)),
            self.model.enabled,
            self.state.invalid,
            crate::controls::text::accessibility::Selection::Chars(
                self.state.selection_anchor.unwrap_or(self.state.cursor),
                self.state.cursor,
            ),
            cx,
        )
    }

    fn template_handlers(&self, editor: gpui::AnyElement, cx: &mut Context<Self>) -> TextFieldTemplateHandlers {
        TextFieldTemplateHandlers {
            editor: Some(editor),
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

    fn sync_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        let focused = self.focus_handle.is_focused(window);
        if self.state.focused == focused {
            return;
        }

        self.state.set_focused(focused);

        if focused {
            let keyboard_focus = window.last_input_was_keyboard();
            if self.model.select_all_on_tab_focus && keyboard_focus && !self.suppress_select_all_on_next_focus {
                select_all(&mut self.state, self.model.value.chars().count());
            }
            self.state.preferred_column = None;
            self.state.set_focus_visible(true);
            self.focus_count += 1;
            self.value_to_commit = Some(self.model.value.to_string());
            cx.emit(TextFieldEvent::FocusChanged { focused: true });
            self.start_caret_blink(cx);
        } else {
            self.mouse_selecting = false;
            // A composition ends with the focus; its text stays.
            self.marked_range = None;
            if self.model.select_all_on_tab_focus {
                self.state.clear_selection();
                self.state.cursor = self.model.value.chars().count();
            }
            self.blur_count += 1;
            if self.value_to_commit.take().is_some_and(|before| before != self.model.value.as_ref()) {
                cx.emit(TextFieldEvent::Commit { value: self.model.value.to_string() });
            }
            cx.emit(TextFieldEvent::FocusChanged { focused: false });
            self.stop_caret_blink(cx);
        }

        self.suppress_select_all_on_next_focus = false;
        cx.notify();
    }

    fn next_caret_epoch(&mut self) -> usize {
        self.caret_epoch += 1;
        self.caret_epoch
    }

    fn start_caret_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_paused = false;
        self.caret_visible = true;
        cx.notify();

        let epoch = self.next_caret_epoch();
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.tick_caret_blink(epoch, cx));
            }
        });
    }

    fn stop_caret_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_epoch = 0;
        self.caret_paused = false;
        self.caret_visible = false;
        cx.notify();
    }

    fn pause_caret_blink(&mut self, cx: &mut Context<Self>) {
        if !self.state.focused {
            return;
        }

        self.caret_paused = true;
        self.caret_visible = true;
        cx.notify();

        let epoch = self.next_caret_epoch();
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    this.caret_paused = false;
                    this.tick_caret_blink(epoch, cx);
                });
            }
        });
    }

    fn tick_caret_blink(&mut self, epoch: usize, cx: &mut Context<Self>) {
        if !self.state.focused {
            self.caret_visible = false;
            return;
        }

        if self.caret_paused || epoch != self.caret_epoch {
            self.caret_visible = true;
            return;
        }

        self.caret_visible = !self.caret_visible;
        cx.notify();

        let epoch = self.next_caret_epoch();
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.tick_caret_blink(epoch, cx));
            }
        });
    }

    fn recompute_invalid(&mut self) {
        let invalid = self.model.validator.as_ref().is_some_and(|validate| !validate(self.model.value.as_ref()));
        self.state.set_invalid(invalid);
    }

    fn emit_change(&mut self, cx: &mut Context<Self>) {
        self.reset_affinity();
        self.change_count += 1;
        cx.emit(TextFieldEvent::ValueChanged { value: self.model.value.to_string() });
    }

    fn handle_hover_changed(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            return;
        }

        if self.state.hovered != *hovered {
            self.state.set_hovered(*hovered);
            cx.emit(TextFieldEvent::HoverChanged { hovered: *hovered });
        }
        cx.notify();
    }

    fn reset_affinity(&mut self) {
        self.caret_affinity = TextAffinity::Downstream;
        self.anchor_affinity = TextAffinity::Downstream;
    }

    fn position(&self, index: usize) -> ParagraphPosition {
        at(Self::char_to_byte_offset(&self.model.value, index))
    }

    fn positions(&self) -> (ParagraphPosition, ParagraphPosition) {
        let mut caret = self.position(self.state.cursor);
        caret.affinity = self.caret_affinity;
        let anchor = self
            .state
            .selection_anchor
            .map_or(caret, |index| ParagraphPosition { affinity: self.anchor_affinity, ..self.position(index) });
        (anchor, caret)
    }

    fn set_position(&mut self, position: ParagraphPosition, extend: bool) {
        if self.state.selection_anchor.is_none() {
            self.anchor_affinity = self.caret_affinity;
        }
        self.caret_affinity = position.affinity;
        self.state.set_cursor(Self::byte_to_char_offset(&self.model.value, position.byte_index), extend);
        self.state.preferred_column = None;
    }

    fn geometry(&self) -> Option<&Geometry> {
        self.layout_cache.as_ref().filter(|cache| cache.layout.source() == self.model.value.as_ref())
    }

    fn hit(&self, position: Point<Pixels>) -> Option<ParagraphPosition> {
        let geometry = self.geometry()?;
        geometry
            .layout
            .hit_test(point(position.x - geometry.origin.x, geometry.layout.size().height / 2.))
            .ok()
    }

    fn handle_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            cx.stop_propagation();
            return;
        }

        self.suppress_select_all_on_next_focus = true;
        self.focus_handle.focus(window, cx);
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
            self.pause_caret_blink(cx);
            cx.notify();
            return;
        }

        self.set_position(hit, event.modifiers.shift);
        self.mouse_selecting = true;
        self.pause_caret_blink(cx);
        cx.notify();
    }

    fn handle_mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.mouse_selecting {
            return;
        }

        let Some(hit) = self.hit(event.position) else { return };
        self.set_position(hit, true);
        self.pause_caret_blink(cx);
        cx.notify();
    }

    fn handle_drag_move(&mut self, event: &DragMoveEvent<TextFieldDrag>, _window: &mut Window, cx: &mut Context<Self>) {
        if event.drag(cx).id != self.model.id || !self.model.enabled {
            return;
        }

        self.mouse_selecting = true;
        let Some(hit) = self.hit(event.event.position) else {
            return;
        };
        self.set_position(hit, true);
        self.pause_caret_blink(cx);
        cx.notify();
    }

    fn handle_mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.mouse_selecting = false;
        if self.state.selection_range().is_none() {
            self.state.clear_selection();
        }
        cx.notify();
    }

    fn handle_click(&mut self, _event: &gpui::ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            cx.stop_propagation();
        }
    }

    fn horizontal_target(&self, right: bool, extend: bool, word: bool, line: bool) -> Option<ParagraphPosition> {
        let layout = &self.geometry()?.layout;
        let (anchor, caret) = self.positions();
        if word || line {
            let start = at(0);
            let end = ParagraphPosition { byte_index: self.model.value.len(), affinity: TextAffinity::Upstream };
            let rtl = match self.model.direction {
                gpui::TextDirection::Auto => {
                    layout.caret_bounds(start).ok()?.left() > layout.caret_bounds(end).ok()?.left()
                }
                direction => direction == gpui::TextDirection::RightToLeft,
            };
            let forward = right != rtl;
            if line {
                return Some(if forward { end } else { start });
            }
            return Some(at(if forward {
                paragraph::next_word(&self.model.value, caret.byte_index)
            } else {
                paragraph::previous_word(&self.model.value, caret.byte_index)
            }));
        }
        let direction = if right {
            VisualDirection::Right
        } else {
            VisualDirection::Left
        };
        paragraph::visual_target(layout.as_ref(), anchor, caret, direction, extend)
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled {
            cx.stop_propagation();
            return;
        }

        if self.marked_range.is_some() {
            return; // Let the IME handle navigation while composing.
        }
        let modifiers = event.keystroke.modifiers;
        let secondary = modifiers.secondary(cx);
        let key = event.keystroke.key.as_str();
        if matches!(key, "left" | "right")
            && let (word, line) = paragraph::key_units(modifiers, cx.platform_info().is_mac())
            && let Some(next) = self.horizontal_target(key == "right", modifiers.shift, word, line)
        {
            self.set_position(next, modifiers.shift);
            window.prevent_default();
            cx.stop_propagation();
            self.pause_caret_blink(cx);
            cx.notify();
            return;
        }
        if matches!(key, "backspace" | "delete") && !self.state.has_selection() && !secondary {
            let index = self.position(self.state.cursor).byte_index;
            let boundary = match (key, modifiers.alt) {
                ("backspace", true) => paragraph::previous_word(&self.model.value, index),
                ("backspace", false) => paragraph::previous_grapheme(&self.model.value, index),
                (_, true) => paragraph::next_word(&self.model.value, index),
                (_, false) => paragraph::next_grapheme(&self.model.value, index),
            };
            self.set_position(at(boundary), true);
        }
        let clipboard_text = if secondary && event.keystroke.key == "v" {
            cx.read_from_clipboard().and_then(|item| item.text())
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
                multiline: false,
                submit_on_enter: true,
                strip_newlines_on_paste: true,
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

        if result.submitted {
            self.submit_count += 1;
            self.value_to_commit = Some(self.model.value.to_string());
            cx.emit(TextFieldEvent::Submit { value: self.model.value.to_string() });
        }

        if result.handled {
            if matches!(key, "home" | "end" | "homekey" | "endkey" | "a") {
                self.reset_affinity();
            }
            window.prevent_default();
            if !(self.model.propagate_home_end_to_parent
                && matches!(event.keystroke.key.as_str(), "home" | "end" | "homekey" | "endkey"))
            {
                cx.stop_propagation();
            }
        }

        if result.changed {
            self.model.value = result.value.into();
            self.marked_range = None;
            self.recompute_invalid();
            self.emit_change(cx);
        }

        if result.changed || result.handled {
            self.pause_caret_blink(cx);
            cx.notify();
        }
    }
}

impl Focusable for TextFieldControl {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextFieldControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.model.enabled && self.focus_handle.is_focused(window) {
            window.blur(cx);
        }

        self.sync_focus(window, cx);
        self.state.reading_direction = crate::infra::label::ReadingDirection::of(cx);
        let style = self.resolved_style();
        let look = super::template::FieldValues::read(&style);
        let mut font = font(look.font_family);
        font.weight = look.typography.weight;
        let font_id = window.text_system().resolve_font(&font);
        let font_size = px(look.typography.size);
        let value = self.model.value.clone();
        let direction = field::field_direction(self.model.direction, value.is_empty(), cx);
        let mut measured = None;
        let mut layout_for = move |width, window: &Window| {
            paragraph::single_line_layout(window, value.clone(), font_id, font_size, direction, width, &mut measured)
        };
        // Templates can inspect offsets before layout. Use the last viewport as an estimate,
        // then fit the editor to the actual slot during prepaint.
        let width = self.layout_cache.as_ref().map_or(px(0.), |cache| cache.viewport.size.width);
        let layout = layout_for(width, window).ok();
        let offsets = layout
            .as_ref()
            .map(|layout| {
                self.model
                    .value
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain(std::iter::once(self.model.value.len()))
                    .map(|i| layout.caret_bounds(at(i)).map_or(0., |rect| rect.left().as_f32()))
                    .collect()
            })
            .unwrap_or_default();
        let (anchor, caret) = self.positions();
        let marked = self
            .marked_range
            .as_ref()
            .map(|range| self.position(range.start).byte_index..self.position(range.end).byte_index);
        let paint = look.paint;
        let placeholder = self.model.placeholder.resolve(cx);
        let model = self.render_model_with_offsets(&placeholder, offsets, style);
        let caret_visible = model.caret_visible;
        let entity = cx.entity();
        let focus = self.focus_handle.clone();
        let editor = canvas(
            {
                let entity = entity.clone();
                move |viewport, window, cx| {
                    let layout = if viewport.size.width == width {
                        layout
                    } else {
                        layout_for(viewport.size.width, window).ok()
                    };
                    entity.update(cx, |this, _| {
                        this.layout_cache = layout.map(|layout| {
                            Geometry::prepare(
                                layout,
                                viewport,
                                px(look.typography.line_height),
                                &mut this.horizontal_scroll,
                                Some(caret),
                                false,
                            )
                            .0
                        });
                        this.layout_cache.clone()
                    })
                }
            },
            move |bounds, geometry, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                if let Some(geometry) = geometry {
                    paint.draw(&geometry, anchor, caret, marked, caret_visible, window);
                }
            },
        )
        .size_full();
        let input_root =
            self.model
                .template
                .render(&model, self.template_handlers(editor.into_any_element(), cx), window, cx);
        let input_root = self.input_root(input_root, &placeholder, cx);
        let root = div()
            .relative()
            .id((gpui::ElementId::from(("theme", self.theme_epoch)), self.model.id.clone()))
            .child(input_root);
        root.into_any_element()
    }
}

impl TextFieldControl {
    fn char_to_byte_offset(text: &str, char_offset: usize) -> usize {
        text.chars().take(char_offset).map(char::len_utf8).sum()
    }

    fn byte_to_char_offset(text: &str, byte_offset: usize) -> usize {
        let mut char_offset = 0usize;
        let mut consumed = 0usize;
        for ch in text.chars() {
            if consumed >= byte_offset {
                break;
            }
            consumed += ch.len_utf8();
            char_offset += 1;
        }
        char_offset
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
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

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.model.value.chars().take(offset).map(char::len_utf16).sum()
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn selected_range(&self) -> Range<usize> {
        self.state
            .selection_range()
            .map(|(start, end)| start..end)
            .unwrap_or(self.state.cursor..self.state.cursor)
    }

    fn replace_char_range(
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
        cx.notify();
    }
}

impl EntityInputHandler for TextFieldControl {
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
        let replacement = text.replace(['\n', '\r'], "");
        self.replace_char_range(range, &replacement, None, false, cx);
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
        let replacement = new_text.replace(['\n', '\r'], "");
        self.replace_char_range(range, &replacement, new_selected_range, true, cx);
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
        let position = self.hit(point)?;
        Some(self.model.value[..position.byte_index].encode_utf16().count())
    }
}

impl AttachmentTarget for TextFieldControl {
    fn attachments(&self) -> &AttachmentHost {
        &self.attachments
    }
    fn attachments_mut(&mut self) -> &mut AttachmentHost {
        &mut self.attachments
    }
}

#[cfg(test)]
impl TextFieldControl {
    pub(crate) fn accessible_node(&self, cx: &Context<Self>) -> gpui::accesskit::Node {
        use gpui::{Element, Role, accesskit::Node};
        let root = self.input_root(div().id("probe"), &self.model.placeholder.resolve(cx), cx);
        let role = if self.listbox.is_some() {
            Role::EditableComboBox
        } else {
            Role::TextInput
        };
        assert_eq!(root.a11y_role(), Some(role));
        let mut node = Node::new(role);
        root.write_a11y_info(&mut node);
        node
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, EntityInputHandler as _, Focusable as _, TestAppContext, VisualTestContext, px, size};

    use super::{TextFieldBuilder, TextFieldControl};

    #[test]
    fn accessible_name_and_prompt_follow_language_independently_of_the_value() {
        use crate::infra::{
            label::{UiText, ReadingDirection},
            popup_placement::LayoutDirection,
        };
        let mut app = TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| gpui::Empty);
        let field = TextFieldBuilder::new("private-id")
            .value("Luma مرحبا")
            .placeholder(UiText::localized(|cx| {
                if ReadingDirection::of(cx) == LayoutDirection::RightToLeft {
                    "اكتب".into()
                } else {
                    "Type".into()
                }
            }))
            .aria_label(UiText::localized(|cx| {
                if ReadingDirection::of(cx) == LayoutDirection::RightToLeft {
                    "رد".into()
                } else {
                    "Reply".into()
                }
            }))
            .spawn(cx);
        let inspect = |cx: &mut VisualTestContext| {
            field.update(cx, |field, cx| {
                let node = field.accessible_node(cx);
                assert_eq!(node.value(), Some("Luma مرحبا"));
                node
            })
        };
        let en = inspect(cx);
        assert_eq!((en.label(), en.placeholder()), (Some("Reply"), Some("Type")));
        cx.update(|_, cx| cx.set_global(LayoutDirection::RightToLeft));
        let ar = inspect(cx);
        assert_eq!((ar.label(), ar.placeholder()), (Some("رد"), Some("اكتب")));
        field.update(cx, |field, cx| field.set_aria_label(None, cx));
        assert_eq!(inspect(cx).label(), None);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn visual_navigation_hit_testing_and_ime_share_the_same_mixed_line() {
        use crate::controls::text::parley::test_backend;
        use gpui::{TestDispatcher, point};
        let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, test_backend::backend());
        cx.update(|cx| crate::init(cx).unwrap());
        let window = cx.open_window(size(px(300.), px(100.)), |_, cx| {
            TextFieldControl::from_builder(TextFieldBuilder::new("mixed").full_width(true).value("שלום Luma"), cx)
        });
        let field = window.root(&mut cx).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        visual.update(|window, cx| field.read(cx).focus_handle(cx).focus(window, cx));
        visual.run_until_parked();
        visual.simulate_keystrokes("home left");
        visual.run_until_parked();
        visual.update(|window, cx| {
            field.update(cx, |field, cx| {
                assert_eq!(field.state.cursor, 1);
                let viewport = field.geometry().unwrap().viewport;
                let start = field.bounds_for_range(0..0, viewport, window, cx).unwrap();
                let next = field.bounds_for_range(1..1, viewport, window, cx).unwrap();
                assert!(start.left() > viewport.center().x && start.left() > next.left());
                let hit = point(next.left(), viewport.center().y);
                assert_eq!(field.character_index_for_point(hit, window, cx), Some(1));
                field.set_selected_text_range(5..5, window, cx);
            })
        });
        visual.run_until_parked();
        visual.simulate_keystrokes("right");
        visual.run_until_parked();
        assert_eq!(cx.read_entity(&field, |f, _| f.state.cursor), 6, "right advances inside the Latin run");
        visual.simulate_keystrokes("shift-left");
        visual.run_until_parked();
        visual.update(|window, cx| {
            field.update(cx, |field, cx| {
                let selected = field.selected_text_range(false, window, cx).unwrap();
                assert_eq!(selected.range, 5..6);
                assert!(selected.reversed);
                field.replace_and_mark_text_in_range(None, "🙂", Some(0..0), window, cx);
                assert_eq!(field.marked_text_range(window, cx), Some(5..7));
                assert_eq!(field.selected_text_range(false, window, cx).unwrap().range, 5..5);
                field.replace_text_in_range(None, "e\u{301}", window, cx);
            })
        });
        visual.run_until_parked();
        visual.simulate_keystrokes("backspace");
        visual.run_until_parked();
        assert_eq!(cx.read_entity(&field, |f, _| f.value()), "שלום uma");
    }

    #[test]
    fn losing_focus_ends_the_composition_and_keeps_its_text() {
        let mut cx = TestAppContext::single();
        cx.update(|cx| crate::init(cx).unwrap());
        let window = cx.open_window(size(px(300.0), px(100.0)), |_, cx| {
            TextFieldControl::from_builder(TextFieldBuilder::new("field"), cx)
        });
        let field = window.root(&mut cx).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        visual.update(|window, cx| {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            field.update(cx, |field, cx| field.replace_and_mark_text_in_range(None, "\u{b4}", None, window, cx))
        });
        visual.run_until_parked();
        assert!(cx.read_entity(&field, |field, _| field.marked_range.is_some()));

        visual.update(|window, cx| window.blur(cx));
        visual.run_until_parked();
        cx.read_entity(&field, |field, _| {
            assert_eq!(field.marked_range, None);
            assert_eq!(field.model.value.as_ref(), "\u{b4}");
        });
    }
}
