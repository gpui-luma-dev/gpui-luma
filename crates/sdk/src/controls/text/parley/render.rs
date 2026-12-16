//! Rendering: the painted text, the accessible element, the template slot and the pointer wrapper.

use super::*;

/// Paint the glyphs near `visible`, skipping the rest of a long text. As
/// `gpui::paint_paragraph`, which paints every glyph.
pub(super) fn paint_visible(
    layout: &dyn PlatformParagraphLayout,
    origin: Point<Pixels>,
    visible: Bounds<Pixels>,
    color_for_index: impl Fn(usize) -> Hsla,
    window: &mut Window,
) -> Result<()> {
    let font_size = layout.font_size();
    let margin = font_size * 2.0;
    let (left, right) = (visible.left() - margin, visible.right() + margin);
    let (top, bottom) = (visible.top() - margin, visible.bottom() + margin);
    for run in layout.runs() {
        for glyph in &run.glyphs {
            let position = origin + glyph.position;
            if position.x < left || position.x > right || position.y < top || position.y > bottom {
                continue;
            }
            if glyph.is_emoji {
                window.paint_emoji(position, run.font_id, glyph.id, font_size)?;
            } else {
                window.paint_glyph(position, run.font_id, glyph.id, font_size, color_for_index(glyph.index))?;
            }
        }
    }
    Ok(())
}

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
        let selected = self.selected_range();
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
                let look = canvas_look;
                let layout = geometry.layout.as_ref();
                let origin = geometry.origin;
                window.with_content_mask(Some(ContentMask { bounds: geometry.viewport }), |window| {
                    if let Ok(rects) = layout.selection_bounds(anchor, caret) {
                        for rect in rects {
                            window.paint_quad(fill(
                                Bounds::new(origin + rect.origin, rect.size),
                                look.selection_background,
                            ));
                        }
                    }
                    let color = |index: usize| -> Hsla {
                        if selected.contains(&index) {
                            look.selection_foreground
                        } else {
                            look.foreground
                        }
                    };
                    if let Err(error) = paint_visible(layout, origin, geometry.viewport, color, window) {
                        eprintln!("Parley text field paint: {error:#}");
                    }
                    if let Some(marked) = &marked
                        && let Ok(rects) = layout.selection_bounds(at(marked.start), at(marked.end))
                    {
                        let thickness = px(look.composition_underline_width.max(1.0));
                        for rect in rects {
                            window.paint_quad(fill(
                                Bounds::new(
                                    origin + point(rect.left(), rect.bottom() - thickness),
                                    size(rect.size.width, thickness),
                                ),
                                look.foreground,
                            ));
                        }
                    }
                    if caret_visible
                        && selected.is_empty()
                        && let Ok(rect) = layout.caret_bounds(caret)
                    {
                        window.paint_quad(fill(
                            Bounds::new(origin + rect.origin, size(px(look.caret_width), rect.size.height)),
                            look.caret,
                        ));
                    }
                });
            },
        )
        .size_full();

        if self.rows.is_none() {
            return self.render_with_template(text, look, focus_gap, window, cx);
        }

        // A text area: the template draws the box, focus ring and resize handle around the text.
        let state = self.state();
        let style = self.style_in(state);
        let chrome_model = AreaChrome {
            id: &self.id,
            placeholder: &self.placeholder,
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
        };
        let chrome = self.attached(
            self.accessible(
                self.template
                    .render_area(&chrome_model, text.into_any_element(), scrollbar, handlers, window, cx)
                    .track_focus(&self.focus),
            ),
            cx,
        );
        self.pointer_wrapper(cx).on_scroll(cx.listener(Self::scroll_wheel)).child(chrome).into_any_element()
    }
}

impl ParleyTextField {
    /// Accessibility of the focused element: the SDK text field's `TextInput`
    /// role (`MultilineTextInput` for a text area), plus the label, the current
    /// text as the value, and the placeholder.
    pub(super) fn accessible(&self, root: Stateful<Div>) -> Stateful<Div> {
        let role = if self.is_multiline() {
            Role::MultilineTextInput
        } else {
            Role::TextInput
        };
        root.role(role)
            .aria_value(self.value())
            .when(!self.placeholder.is_empty(), |root| root.aria_placeholder(self.placeholder.clone()))
            .when_some(self.aria_label.clone(), |root, label| root.aria_label(label))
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
        let state = self.state();
        let style = self.style_in(state);
        let chrome_model = FieldChrome {
            id: &self.id,
            placeholder: &self.placeholder,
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
                    .track_focus(&self.focus),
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
