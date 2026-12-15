//! Paragraph layout, hit testing, vertical movement, autoscroll and the wheel.

use super::*;

impl ParleyTextField {
    /// The field's style in `state`: the template's, with the compact size, the quiet focus ring of a disabled or
    /// invalid field, and its own overrides set over it.
    pub(super) fn style_in(&self, state: TextFieldState) -> Arc<Resolved> {
        let mut overrides = Overrides::new();
        if self.options.compact {
            let geometry = xgpui_luma::theme::stylesheet::SharedGeometry::sdk();
            overrides = overrides
                .set(PartId::ROOT, Prop::<f32>::new("padding_y"), geometry.compact_textfield_padding_y)
                .set(PartId::ROOT, Prop::<f32>::new("height"), geometry.compact_textfield_height);
        }
        if !self.enabled || self.invalid {
            overrides = overrides.set(
                PartId::ROOT,
                Prop::<xgpui_luma::style::lss::Color>::new("focus_border"),
                xgpui_luma::style::lss_color(gpui::transparent_black()),
            );
        }
        let mut overrides = overrides.merge(&self.overrides);
        let resolve = |overrides: &Overrides| {
            xgpui_luma::controls::text::resolve_text_field(
                &self.theme.style().with_overrides(overrides),
                state,
                self.enabled,
            )
        };
        if self.options.invert_colors {
            use xgpui_luma::style::PartRead;
            let base = resolve(&overrides);
            let (background, foreground) = (base.root().color("background"), base.root().color("foreground"));
            let color = |name: &'static str, value| {
                (Prop::<xgpui_luma::style::lss::Color>::new(name), xgpui_luma::style::lss_color(value))
            };
            for (prop, value) in [
                color("background", foreground),
                color("foreground", background),
                color("placeholder", background.opacity(0.6)),
                color("caret", background),
            ] {
                overrides = overrides.set(PartId::ROOT, prop, value);
            }
        }
        resolve(&overrides)
    }

    pub(super) fn look(&self, _window: &Window) -> Face {
        let state = TextFieldState { hovered: self.hovered, invalid: self.invalid, ..TextFieldState::default() };
        Face::read(&self.style_in(state))
    }

    pub(super) fn font(&self, look: &Face) -> Font {
        Font { weight: look.typography.weight, ..self.font.clone() }
    }

    /// One-line layout no narrower than `viewport`, so start alignment (left for
    /// left-to-right, right for right-to-left) applies inside the field. Text
    /// wider than the field is laid out at its own width and scrolls.
    pub(super) fn layout(
        &self,
        viewport: Pixels,
        look: &Face,
        window: &Window,
    ) -> Result<Arc<dyn PlatformParagraphLayout>> {
        let system = window.text_system();
        let font_size = px(look.typography.size);
        let font_id = system.resolve_font(&self.font(look));
        let runs = |text: &str| {
            if text.is_empty() {
                Vec::new()
            } else {
                vec![FontRun { len: text.len(), font_id }]
            }
        };
        let width = viewport.max(px(1.0));
        let options = self.shape_options();
        if self.is_multiline() {
            // Each hard line is its own paragraph, with its own base direction
            // unless one is set, wrapped at the control width.
            let layouts = self
                .value
                .split(LINE_SEPARATOR)
                .map(|line| {
                    system.layout_paragraph_with_options(
                        line.to_owned().into(),
                        font_size,
                        &runs(line),
                        &options,
                        width,
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            return Ok(Arc::new(StackedLayout::new(self.value.clone(), LINE_SEPARATOR, font_size, layouts)?));
        }
        let runs = runs(&self.value);
        let text: SharedString = self.value.clone().into();
        let key = (self.revision, font_id, font_size);
        let content = match self.measured.get() {
            Some((revision, font, size, content)) if (revision, font, size) == key => content,
            _ => {
                let content = system.paragraph_content_widths_with_options(text.clone(), font_size, &runs, &options)?.1;
                self.measured.set(Some((key.0, key.1, key.2, content)));
                content
            }
        };
        // GPUI's frame cache keeps this layout while the text and width stay the same.
        let layout_width = if content <= width {
            width
        } else {
            (content + px(1.0)).ceil()
        };
        system.layout_paragraph_with_options(text, font_size, &runs, &options, layout_width)
    }

    /// Paragraph options for every line: the base direction. The width of a
    /// one-line field's text is its max-content width
    /// (`paragraph_content_widths`), from the same cached shape the layout uses.
    pub(super) fn shape_options(&self) -> ParagraphShapeOptions {
        ParagraphShapeOptions::default().with_direction(self.direction)
    }

    /// Lay out for this frame, keep the caret visible and record geometry.
    pub(super) fn prepare(
        &mut self,
        viewport: Bounds<Pixels>,
        look: &Face,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Geometry> {
        self.honors_direction = window.text_system().paragraph_support().supports_layout();
        let layout = match self.layout(viewport.size.width, look, window) {
            Ok(layout) => {
                self.layout_error = None;
                layout
            }
            Err(error) => {
                self.layout_error = Some(format!("{error:#}"));
                self.geometry = None;
                return None;
            }
        };
        // A field scrolls sideways, a text area vertically.
        let multiline = self.is_multiline();
        let (content, visible) = if multiline {
            (layout.size().height, viewport.size.height)
        } else {
            (layout.size().width, viewport.size.width)
        };
        let max_scroll = (content - visible).max(px(0.0));
        self.scroll = self.scroll.clamp(px(0.0), max_scroll);
        if self.reveal_caret
            && let Ok(caret) = layout.caret_bounds(self.caret)
        {
            let padding = if multiline {
                px(0.0)
            } else {
                px(REVEAL_PADDING).min(visible / 2.0)
            };
            let (near, far) = if multiline {
                (caret.top(), caret.bottom())
            } else {
                (caret.left(), caret.right())
            };
            let (near, far) = (near - self.scroll, far - self.scroll);
            if near < padding {
                self.scroll -= padding - near;
            } else if far > visible - padding {
                self.scroll += far - (visible - padding);
            }
            self.scroll = self.scroll.clamp(px(0.0), max_scroll);
        }
        self.reveal_caret = false;
        let origin = if multiline {
            point(viewport.left(), viewport.top() - self.scroll)
        } else {
            point(viewport.left() - self.scroll, viewport.top() + (viewport.size.height - layout.size().height) / 2.0)
        };
        let geometry = Geometry { viewport, origin, layout, line_height: px(look.typography.line_height) };
        self.geometry = Some(geometry.clone());
        self.max_scroll = max_scroll;
        if multiline {
            self.sync_scrollbar(content, visible, px(look.typography.line_height), cx);
        }
        Some(geometry)
    }

    pub(super) fn hit(&self, position: Point<Pixels>) -> Option<ParagraphPosition> {
        self.hit_scrolled(position, px(0.0))
    }

    /// Hit test as if the content had scrolled `delta` further than when it was
    /// last painted (along the scroll axis), for autoscroll between frames.
    pub(super) fn hit_scrolled(&self, position: Point<Pixels>, delta: Pixels) -> Option<ParagraphPosition> {
        let geometry = self.geometry.as_ref()?;
        if geometry.layout.source() != self.value {
            return None;
        }
        let mut origin = geometry.origin;
        if self.is_multiline() {
            origin.y -= delta;
        } else {
            origin.x -= delta;
        }
        let height = geometry.layout.size().height;
        let y = if self.is_multiline() {
            // Above the text is its first line, below it its last.
            (position.y - origin.y).clamp(px(0.0), (height - px(1.0)).max(px(0.0)))
        } else {
            // One line: hit test on its vertical center wherever the pointer is.
            height / 2.0
        };
        geometry.layout.hit_test(point(position.x - origin.x, y)).ok()
    }

    /// A drag position held inside the visible text, as the SDK's selection hit
    /// position: past an edge, the selection reaches the text at that edge and
    /// autoscroll brings more into view.
    pub(super) fn clamp_to_viewport(&self, position: Point<Pixels>) -> Point<Pixels> {
        let Some(geometry) = &self.geometry else {
            return position;
        };
        let viewport = geometry.viewport;
        point(
            position.x.clamp(viewport.left(), (viewport.right() - px(1.0)).max(viewport.left())),
            position.y.clamp(viewport.top(), (viewport.bottom() - px(1.0)).max(viewport.top())),
        )
    }

    /// Scroll per autoscroll tick for a pointer past an edge along the scroll
    /// axis, as the SDK text area: one line per tick, up to six the further out
    /// the pointer is; zero inside the text or when nothing can scroll.
    pub(super) fn autoscroll_delta(&self, position: Point<Pixels>) -> Pixels {
        let Some(geometry) = &self.geometry else {
            return px(0.0);
        };
        let (viewport, size) = (geometry.viewport, geometry.layout.size());
        let (at, start, end, content, visible) = if self.is_multiline() {
            (position.y, viewport.top(), viewport.bottom(), size.height, viewport.size.height)
        } else {
            (position.x, viewport.left(), viewport.right(), size.width, viewport.size.width)
        };
        if content - visible <= px(0.5) {
            return px(0.0);
        }
        let overflow = if at < start {
            at - start
        } else if at > end {
            at - end
        } else {
            return px(0.0);
        };
        let unit = geometry.line_height.max(px(1.0));
        let lines = (f32::from(overflow.abs()) / f32::from(unit)).clamp(1.0, AUTOSCROLL_MAX_LINES);
        unit * lines * f32::from(overflow).signum()
    }

    pub(super) fn schedule_autoscroll(&mut self, cx: &mut Context<Self>) {
        self.autoscroll_epoch += 1;
        let epoch = self.autoscroll_epoch;
        self.autoscroll_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSCROLL_TICK).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.autoscroll_tick(epoch, cx));
            }
        });
    }

    pub(super) fn autoscroll_tick(&mut self, epoch: usize, cx: &mut Context<Self>) {
        if epoch != self.autoscroll_epoch || !self.dragging {
            return;
        }
        let Some(position) = self.drag_position else {
            return;
        };
        let delta = self.autoscroll_delta(position);
        if delta == px(0.0) {
            return;
        }
        // The next frame clamps the offset to the content.
        self.scroll += delta;
        if let Some(hit) = self.hit_scrolled(self.clamp_to_viewport(position), delta) {
            self.caret = hit;
            self.preferred_x = None;
        }
        self.pause_caret_blink(cx);
        cx.notify();
        self.schedule_autoscroll(cx);
    }

    /// Logical ends of the visual line holding the caret.
    ///
    /// A row is a contiguous logical range, but with mixed directions its visual
    /// edges need not be its logical ends (in `abc אבג` the right edge is inside
    /// the text), so the ends are found by binary search over the character
    /// boundaries for the first and last caret on the row.
    pub(super) fn line_bounds(&self) -> Option<Range<usize>> {
        let geometry = self.geometry.as_ref()?;
        let layout = &geometry.layout;
        let row = layout.caret_bounds(self.caret).ok()?.center().y;
        let boundaries: Vec<usize> =
            self.value.char_indices().map(|(index, _)| index).chain([self.value.len()]).collect();
        let row_of = |byte_index: usize, affinity| {
            layout
                .caret_bounds(ParagraphPosition { byte_index, affinity })
                .map_or(px(f32::MAX), |caret| caret.center().y)
        };
        // Rows hold increasing logical ranges, so a caret's row rises with its index.
        let first = boundaries.partition_point(|index| row_of(*index, TextAffinity::Downstream) < row - px(0.5));
        let after = boundaries.partition_point(|index| row_of(*index, TextAffinity::Upstream) <= row + px(0.5));
        let last = boundaries.len() - 1;
        let start = first.min(last);
        Some(boundaries[start]..boundaries[after.saturating_sub(1).clamp(start, last)])
    }

    /// Move one visual line up or down, keeping the horizontal position.
    pub(super) fn move_vertical(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        let Some(layout) = self.geometry.as_ref().map(|geometry| geometry.layout.clone()) else {
            return;
        };
        let Ok(caret) = layout.caret_bounds(self.caret) else {
            return;
        };
        let x = self.preferred_x.unwrap_or(caret.left());
        let y = if down {
            caret.bottom() + px(1.0)
        } else {
            caret.top() - px(1.0)
        };
        let next = if y < px(0.0) {
            at(0)
        } else if y >= layout.size().height {
            at(self.value.len())
        } else {
            match layout.hit_test(point(x, y)) {
                Ok(next) => next,
                Err(_) => return,
            }
        };
        self.set_caret(next, extend, cx);
        self.preferred_x = Some(x);
    }

    /// The wheel scrolls a text area the way the SDK's does: only when the wheel policy accepts it (a focus-required
    /// policy needs the focus scope's handle focused), and the boundary policy decides whether an event that moved
    /// nothing is consumed or passes on to an ancestor.
    pub(super) fn scroll_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_multiline() || !self.enabled {
            return;
        }
        let policy = self.scroll_interaction;
        let bar_focus = self.scrollbar.as_ref().map(|bar| bar.read(cx).focus_handle(cx));
        let focused = scroll::scope_focused(policy.focus_scope, &self.focus, bar_focus.as_ref(), window, cx);
        if !scroll::wheel_accepts(policy.wheel, focused) {
            return;
        }
        let line_height = px(self.look(window).typography.line_height);
        let delta = event.delta.pixel_delta(line_height).y;
        if !delta.as_f32().is_finite() || delta.as_f32() == 0.0 {
            return;
        }
        let before = self.scroll;
        self.scroll = (self.scroll - delta).clamp(px(0.0), self.max_scroll);
        let moved = self.scroll != before;
        if moved {
            cx.notify(); // The next prepare lays the text out at the new offset.
        }
        if scroll::boundary_consumes(policy.boundary, moved) {
            cx.stop_propagation();
        }
    }

    /// Tell the scrollbar the text's extent, viewport and position, and show or hide it as the text overflows.
    /// Called from layout; the bar is updated only when what it shows changes.
    pub(super) fn sync_scrollbar(
        &mut self,
        content: Pixels,
        visible: Pixels,
        line_height: Pixels,
        cx: &mut Context<Self>,
    ) {
        let Some(bar) = self.scrollbar.clone() else {
            return;
        };
        let scrollable = self.max_scroll > px(0.5);
        let enabled = self.enabled && scrollable;
        let synced = (content, visible, self.scroll, enabled);
        if self.scrollbar_sync != Some(synced) {
            self.scrollbar_sync = Some(synced);
            let (visible_px, content_px, value) =
                (visible.as_f32().max(1.0), content.as_f32().max(1.0), self.scroll.as_f32());
            let step = line_height.as_f32().max(1.0);
            bar.update(cx, |bar, cx| {
                bar.set_length(visible_px, cx);
                bar.set_step(step, cx);
                bar.set_page_step((visible_px * 0.85).max(step), cx);
                bar.set_viewport(0.0, content_px, value, value + visible_px, cx);
                bar.set_enabled(enabled, cx);
            });
        }
        if scrollable != self.scrollable {
            self.scrollable = scrollable;
            cx.notify(); // The gutter and bar appear or go.
        }
    }
}
