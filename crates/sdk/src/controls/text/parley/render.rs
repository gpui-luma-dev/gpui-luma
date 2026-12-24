//! Rendering: the painted text, the accessible element, the template slot and the pointer wrapper.

use super::*;

impl Focusable for ParleyTextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ParleyTextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.enabled && self.focus.is_focused(window) {
            window.blur(cx);
        }
        self.sync_focus(window, cx);
        let look = self.look(window);
        let enabled = self.enabled;
        let focused = self.focused;
        let adorner = crate::infra::focus_adorner::FocusAdorner::new(self.theme.metrics().focus);
        let focus_gap = adorner.extent();
        let show_placeholder = self.value.is_empty() && !focused;
        let entity = cx.entity();
        let focus = self.focus.clone();
        let (anchor, caret, marked) = (self.anchor, self.caret, self.marked.clone());
        let caret_visible = focused && self.caret_visible;
        let dragging = self.dragging;
        let canvas_look = look.clone();

        let text = canvas(
            {
                let entity = entity.clone();
                let look = canvas_look.clone();
                move |bounds, window, cx| entity.update(cx, |this, cx| this.prepare(bounds, &look, window, cx))
            },
            move |bounds, geometry, window, cx| {
                if dragging {
                    // Capture the pointer for the drag, wherever it goes in the window.
                    let mover = entity.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            mover.update(cx, |this, cx| this.drag_to(event.position, cx));
                        }
                    });
                    let releaser = entity.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            releaser.update(cx, |this, cx| this.end_drag(cx));
                        }
                    });
                }
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                let Some(geometry) = geometry else {
                    return;
                };
                canvas_look.paint.draw(&geometry, anchor, caret, marked, caret_visible, window);
            },
        )
        .size_full();

        if self.rows.is_none() {
            return self.render_with_template(text, look, focus_gap, window, cx);
        }

        // A text area: the template draws the box, focus ring and resize handle around the text.
        let state = TextFieldState { reading_direction: crate::infra::label::ReadingDirection::of(cx), ..self.state() };
        let style = self.style_in(state);
        let placeholder = self.placeholder.resolve(cx);
        let chrome_model = AreaChrome {
            id: &self.id,
            placeholder: &placeholder,
            show_placeholder,
            enabled,
            full_width: self.options.full_width,
            rows: self.rows.unwrap_or(1),
            state,
            style,
        };
        // The bar goes while the text fits; keep keyboard focus with the text then, as the SDK area does.
        if !self.scrollable
            && let Some(bar) = &self.scrollbar
            && bar.read(cx).focus_handle(cx).is_focused(window)
        {
            if self.enabled {
                self.focus.focus(window, cx);
            } else {
                window.blur(cx);
            }
        }
        let scrollbar = self.scrollbar.clone().filter(|_| self.scrollable).map(IntoElement::into_any_element);
        let handlers = AreaHandlers {
            key_down: Box::new(cx.listener(Self::key_down)),
            resize_down: Box::new(cx.listener(Self::resize_down)),
            resize_up: Box::new(cx.listener(Self::resize_up)),
            resize_drag: Box::new(cx.listener(Self::resize_drag)),
            resize_accessibility: Box::new(crate::controls::text::accessibility::resize_handle(
                chrome_model.rows,
                self.aria_label.as_ref().map(|label| label.resolve(cx)),
                cx,
                Self::resize_rows,
            )),
        };
        let chrome = self.attached(
            self.accessible(
                self.template
                    .render_area(&chrome_model, text.into_any_element(), scrollbar, handlers, window, cx)
                    .when(self.enabled, |root| root.track_focus(&self.focus)),
                &placeholder,
                cx,
            ),
            cx,
        );
        self.pointer_wrapper(cx).on_scroll(cx.listener(Self::scroll_wheel)).child(chrome).into_any_element()
    }
}

impl crate::controls::text::accessibility::Editor for ParleyTextField {
    fn text_geometry(&self) -> Option<&crate::controls::text::paragraph::Geometry> {
        self.geometry.as_ref()
    }

    fn editable_value(&self) -> Option<&str> {
        self.enabled.then_some(&self.value)
    }
}

impl ParleyTextField {
    /// Accessibility of the focused element: the SDK text field's `TextInput`
    /// role (`MultilineTextInput` for a text area), plus the label, the current
    /// text as the value, and the placeholder.
    pub(super) fn accessible(
        &self,
        root: Stateful<Div>,
        placeholder: &SharedString,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let role = if self.is_multiline() {
            Role::MultilineTextInput
        } else {
            Role::TextInput
        };
        super::super::field::accessible(
            root.role(role),
            self.value().into(),
            placeholder,
            self.aria_label.as_ref().map(|name| name.resolve(cx)),
            self.enabled,
            self.invalid,
            crate::controls::text::accessibility::Selection::Bytes(self.anchor.byte_index, self.caret.byte_index),
            cx,
        )
    }

    /// Attached help: the tooltip, and its text as the accessible description.
    pub(super) fn attached(&self, root: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        self.attachments.render(
            root,
            InteractionState {
                hovered: self.hovered,
                focused: self.focused,
                disabled: !self.enabled,
                ..Default::default()
            },
            cx,
        )
    }

    /// A one-line field: the template draws the chrome (background, border, padding, focus ring, placeholder,
    /// modifiers) and the Parley text goes in its content slot, so the control repeats none of the template's
    /// geometry.
    pub(super) fn render_with_template(
        &self,
        text: impl IntoElement,
        _look: Face,
        _focus_gap: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = TextFieldState { reading_direction: crate::infra::label::ReadingDirection::of(cx), ..self.state() };
        let style = self.style_in(state);
        let placeholder = self.placeholder.resolve(cx);
        let chrome_model = FieldChrome {
            id: &self.id,
            placeholder: &placeholder,
            show_placeholder: self.value.is_empty() && !self.focused,
            prefix_icon: self.options.prefix_icon.as_ref(),
            enabled: self.enabled,
            full_width: self.options.full_width,
            state,
            style,
        };
        // Pointer input is handled on the wrapper below: in headless tests the template root's mouse-down listener
        // never fired under the text, while the wrapper's did. Drags are captured window-wide; see `drag_to`.
        let handlers = FieldHandlers { key_down: Box::new(cx.listener(Self::key_down)) };
        // As the SDK text field does, the template's root is the focused element.
        let chrome = self.attached(
            self.accessible(
                self.template
                    .render(&chrome_model, text.into_any_element(), handlers, window, cx)
                    .when(self.enabled, |root| root.track_focus(&self.focus)),
                &placeholder,
                cx,
            ),
            cx,
        );
        self.pointer_wrapper(cx).child(chrome).into_any_element()
    }

    /// The wrapper around the template's root: pointer input is the control's own, so hover and presses are handled
    /// here rather than on the template.
    pub(super) fn pointer_wrapper(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("{}-parley", self.id)))
            .relative()
            .when(self.options.full_width, |wrapper| wrapper.w_full())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                let hovered = *hovered && this.enabled;
                if this.hovered != hovered {
                    this.hovered = hovered;
                    cx.emit(ParleyTextFieldEvent::HoverChanged { hovered });
                }
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            // GPUI focuses a focusable element when it is pressed, unless the press is marked handled first. That
            // happens before this control's own press handler, so a preserving text area claims the press here,
            // in the capture phase.
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, _| {
                if this.is_multiline() {
                    this.pointer_focus.claim_press(window);
                }
            }))
    }
}
