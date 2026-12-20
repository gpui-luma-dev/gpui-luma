use gpui::Focusable;
use gpui::{
    Context, DragMoveEvent, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, Render, SharedString, Window, div,
    prelude::*, px,
};

use super::super::{
    TextAreaRenderModel, TextAreaContent,
    values::{AreaValues, resolve_area},
};
use crate::controls::text::field;
use super::{TextArea, TextAreaResizeDrag};

impl crate::controls::text::accessibility::Editor for TextArea {
    fn text_geometry(&self) -> Option<&crate::controls::text::paragraph::Geometry> {
        self.geometry()
    }

    fn editable_value(&self) -> Option<&str> {
        self.model.enabled.then_some(&self.model.value)
    }
}

impl TextArea {
    pub(super) fn resize_drag_id(&self) -> SharedString {
        self.resize_drag_id.clone()
    }

    pub(super) fn resize_line_height(&self) -> f32 {
        self.layout_cache
            .as_ref()
            .map(|cache| cache.metrics.line_height.as_f32())
            .unwrap_or_else(|| crate::theme::LumaTypography::default().text.body.line_height)
            .max(1.0)
    }

    pub(super) fn stop_resize_drag(&mut self) {
        self.resize_dragging = false;
    }

    pub(super) fn is_scrollable(&self) -> bool {
        self.layout_cache
            .as_ref()
            .is_some_and(|cache| Self::max_vertical_scroll_for_cache(&cache.metrics) > px(0.5))
    }

    pub(super) fn sync_scrollbar(&mut self, cx: &mut Context<Self>) {
        let Some(cache) = self.layout_cache.as_ref() else {
            return;
        };

        let max_scroll = Self::max_vertical_scroll_for_cache(&cache.metrics).as_f32().max(0.0);
        let viewport_height = cache.metrics.text_viewport.size.height.as_f32().max(1.0);
        let content_height = viewport_height + max_scroll;
        let enabled = self.model.enabled && max_scroll > 0.5;
        let value = self.vertical_scroll.as_f32().clamp(0.0, max_scroll);
        let step = cache.metrics.line_height.as_f32().max(1.0);

        self.scrollbar.update(cx, |scrollbar, cx| {
            scrollbar.set_length(viewport_height, cx);
            scrollbar.set_step(step, cx);
            scrollbar.set_page_step((viewport_height * 0.85).max(step), cx);
            scrollbar.set_viewport(0.0, content_height.max(1.0), value, value + viewport_height, cx);
            scrollbar.set_enabled(enabled, cx);
        });
    }

    pub(super) fn handle_resize_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.prevent_default(); // A press on the grip leaves focus where it is.
        if !self.model.enabled {
            cx.stop_propagation();
            return;
        }

        self.resize_dragging = true;
        self.resize_start_y = event.position.y.as_f32();
        self.resize_start_rows = self.model.rows.max(1);
        self.mouse_selecting = false;
        self.stop_selection_autoscroll();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn handle_resize_drag_move(
        &mut self,
        event: &DragMoveEvent<TextAreaResizeDrag>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.drag(cx).id != self.resize_drag_id() || !self.model.enabled || !self.resize_dragging {
            return;
        }

        let delta_rows =
            ((event.event.position.y.as_f32() - self.resize_start_y) / self.resize_line_height()).round() as isize;
        let next_rows = (self.resize_start_rows as isize + delta_rows).clamp(1, 40) as usize;

        self.resize_rows(next_rows, cx);
        cx.stop_propagation();
    }

    pub(super) fn resize_rows(&mut self, next_rows: usize, cx: &mut Context<Self>) {
        if self.model.enabled && next_rows != self.model.rows {
            self.model.rows = next_rows;
            self.layout_cache = None;
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    pub(super) fn handle_resize_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.resize_dragging {
            return;
        }

        self.stop_resize_drag();
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for TextArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.model.enabled && self.focus_handle.is_focused(window) {
            window.blur(cx);
        }

        self.sync_focus(window, cx);
        self.state.reading_direction = crate::infra::label::ReadingDirection::of(cx);
        let style = resolve_area(&self.model.theme, self.state, self.model.enabled, &self.model.overrides);
        let look = AreaValues::read(&style);
        let show_scrollbar = self.is_scrollable();
        if !show_scrollbar && self.scrollbar.read(cx).focus_handle(cx).is_focused(window) {
            if self.model.enabled {
                self.focus_handle.focus(window, cx);
            } else {
                window.blur(cx);
            }
        }
        let geometry = &look.helper_geometry;
        let resize_handle = div()
            .id("resize-handle")
            .w(px(geometry.textarea_resize_hit_size))
            .h(px(geometry.textarea_resize_hit_size))
            .cursor_pointer()
            .focus_visible(|grip| grip.border_1().border_color(look.border))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_resize_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_resize_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_resize_mouse_up))
            .on_drag(TextAreaResizeDrag::new(self.resize_drag_id()), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
            .on_drag_move(cx.listener(Self::handle_resize_drag_move))
            .child(
                div()
                    .size(px(geometry.textarea_resize_icon_size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(geometry.textarea_resize_icon_size))
                    .line_height(px(geometry.textarea_resize_icon_size))
                    .text_color(look.border.opacity(geometry.textarea_resize_opacity))
                    .child(crate::infra::icon::render_icon_source(
                        &self.model.resize_handle_icon,
                        look.border.opacity(geometry.textarea_resize_opacity),
                        geometry.textarea_resize_icon_size,
                    )),
            );

        let resize_handle = resize_handle.when(
            self.model.enabled,
            crate::controls::text::accessibility::resize_handle(
                self.model.rows,
                self.model.aria_label.as_ref().map(|label| label.resolve(cx)),
                cx,
                Self::resize_rows,
            ),
        );
        let placeholder = self.model.placeholder.resolve(cx);
        let content = TextAreaContent {
            style,
            editor: self.editor(&look, cx),
            scrollbar: show_scrollbar.then(|| self.scrollbar.clone().into_any_element()),
            resize_handle,
        };
        let model = TextAreaRenderModel {
            id: &self.model.id,
            placeholder: &placeholder,
            value: &self.model.value,
            enabled: self.model.enabled,
            full_width: self.model.full_width,
            rows: self.model.rows,
            state: self.state,
            caret_visible: self.caret_visible && self.state.focused && self.model.enabled,
            vertical_scroll: self.vertical_scroll.as_f32(),
            line_metrics: Vec::new(),
        };
        let root = self.model.template.render(&model, self.template_handlers(content, cx), window, cx);
        self.accessible(root, &placeholder, cx)
            .when(self.model.enabled, |root| root.track_focus(&self.focus_handle))
            .tab_stop(self.model.enabled)
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, _| {
                this.model.pointer_focus.claim_press(window);
            }))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
    }
}

impl TextArea {
    pub(super) fn accessible(
        &self,
        root: gpui::Stateful<gpui::Div>,
        placeholder: &SharedString,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        field::accessible(
            root.role(gpui::Role::MultilineTextInput),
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
}
