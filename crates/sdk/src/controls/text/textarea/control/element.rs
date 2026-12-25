//! The template supplies the exact text viewport. Only a geometry change reshapes it.
use super::{
    TextArea,
    layout::{ScrollMetrics, TextAreaLayoutCache, TextAreaLayoutKey},
};
use super::super::values::AreaValues;
use crate::controls::text::{paragraph::Geometry, stacked::StackedLayout};
use gpui::{AnyElement, Bounds, Context, ElementInputHandler, Pixels, Window, canvas, font, px, prelude::*};

impl TextArea {
    pub(super) fn editor(&self, look: &AreaValues, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let focus = self.focus_handle.clone();
        let mut font = font(look.font_family.clone());
        font.weight = look.typography.weight;
        let size = px(look.typography.size);
        let line_height = px(look.typography.line_height);
        let paint = look.paint;
        let (anchor, caret) = self.positions();
        let marked = self
            .marked_range
            .as_ref()
            .map(|range| self.position(range.start).byte_index..self.position(range.end).byte_index);
        let caret_visible = self.state.focused && self.caret_visible && self.model.enabled;
        canvas(
            {
                let entity = entity.clone();
                move |viewport, window, cx| {
                    entity.update(cx, |area, cx| {
                        let key = TextAreaLayoutKey {
                            text: area.model.value.clone(),
                            wrap_width: viewport.size.width,
                            font,
                            font_size: size,
                            line_height,
                            direction: area.model.direction,
                            reading_direction: area.state.reading_direction,
                            scale_factor_bits: window.scale_factor().to_bits(),
                        };
                        area.prepare(viewport, key, window, cx)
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
        .size_full()
        .into_any_element()
    }

    fn prepare(
        &mut self,
        viewport: Bounds<Pixels>,
        key: TextAreaLayoutKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Geometry> {
        let was_scrollable = self.is_scrollable();
        let layout = if let Some(cache) = self.layout_cache.as_ref().filter(|cache| cache.key == key) {
            cache.geometry.layout.clone()
        } else {
            let font_id = window.text_system().resolve_font(&key.font);
            let shaped = StackedLayout::shape(
                &key.text,
                font_id,
                key.font_size,
                key.wrap_width,
                key.direction,
                window,
                cx,
                &mut self.paragraphs,
            );
            match shaped {
                Ok(layout) => layout,
                Err(error) => {
                    self.layout_cache = None;
                    eprintln!("Text area layout failed: {error:#}");
                    return None;
                }
            }
        };
        let metrics = ScrollMetrics {
            text_viewport: viewport,
            line_height: key.line_height,
            content_height: layout.size().height,
        };
        let reveal = self.reveal_caret.then(|| self.positions().1);
        let (geometry, _) = Geometry::prepare(layout, viewport, &mut self.vertical_scroll, reveal, true);
        self.layout_cache = Some(TextAreaLayoutCache { key, geometry: geometry.clone(), metrics });
        self.sync_scrollbar(cx);
        let changed = was_scrollable != self.is_scrollable();
        self.reveal_caret &= changed;
        if changed {
            cx.notify();
        }
        Some(geometry)
    }
}
