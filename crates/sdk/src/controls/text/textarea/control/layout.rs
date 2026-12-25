use crate::controls::text::paragraph_layout::{ParagraphPosition, TextAffinity, TextDirection};
use gpui::{Bounds, Font, Pixels, Point, SharedString, point, px};
use super::TextArea;
use crate::controls::text::paragraph::{Geometry, at};

// Only inputs affecting wrapping or shaped runs belong here; viewport geometry is refreshed each frame.
#[derive(Clone, PartialEq)]
pub(super) struct TextAreaLayoutKey {
    pub(super) text: SharedString,
    pub(super) wrap_width: Pixels,
    pub(super) font: Font,
    pub(super) font_size: Pixels,
    pub(super) line_height: Pixels,
    pub(super) direction: TextDirection,
    pub(super) reading_direction: crate::infra::popup_placement::LayoutDirection,
    pub(super) scale_factor_bits: u32,
}

pub(super) struct ScrollMetrics {
    pub(super) text_viewport: Bounds<Pixels>,
    pub(super) line_height: Pixels,
    pub(super) content_height: Pixels,
}

pub(super) struct TextAreaLayoutCache {
    pub(super) key: TextAreaLayoutKey,
    pub(super) geometry: Geometry,
    pub(super) metrics: ScrollMetrics,
}

impl TextArea {
    pub(super) fn max_vertical_scroll_for_cache(cache: &ScrollMetrics) -> Pixels {
        (cache.content_height - cache.text_viewport.size.height).max(px(0.0))
    }

    pub(super) fn clamped_vertical_scroll(cache: &ScrollMetrics, scroll: Pixels) -> Pixels {
        scroll.max(px(0.0)).min(Self::max_vertical_scroll_for_cache(cache))
    }

    pub(super) fn clamp_vertical_scroll_to_cache(&mut self) -> bool {
        let Some(cache) = self.layout_cache.as_ref() else {
            return false;
        };

        let clamped = Self::clamped_vertical_scroll(&cache.metrics, self.vertical_scroll);
        if clamped == self.vertical_scroll {
            return false;
        }

        self.vertical_scroll = clamped;
        true
    }

    pub(super) fn scroll_by(&mut self, delta: Pixels) -> bool {
        let Some(cache) = self.layout_cache.as_ref() else {
            return false;
        };

        let next = Self::clamped_vertical_scroll(&cache.metrics, self.vertical_scroll + delta);
        if next == self.vertical_scroll {
            return false;
        }

        self.vertical_scroll = next;
        true
    }

    pub(super) fn selection_autoscroll_delta_for_point(&self, position: Point<Pixels>) -> Pixels {
        let Some(cache) = self.layout_cache.as_ref() else {
            return px(0.0);
        };

        Self::selection_autoscroll_delta_for_cache(&cache.metrics, position)
    }

    pub(super) fn selection_autoscroll_delta_for_cache(cache: &ScrollMetrics, position: Point<Pixels>) -> Pixels {
        if Self::max_vertical_scroll_for_cache(cache) <= px(0.5) {
            return px(0.0);
        }

        let top = cache.text_viewport.top();
        let bottom = cache.text_viewport.bottom();
        let overflow = if position.y < top {
            position.y - top
        } else if position.y > bottom {
            position.y - bottom
        } else {
            px(0.0)
        };

        if overflow == px(0.0) {
            return px(0.0);
        }

        let direction = overflow.as_f32().signum();
        let distance = overflow.as_f32().abs();
        let line_height = cache.line_height.as_f32().max(1.0);
        let lines_per_tick = (distance / line_height).clamp(1.0, 6.0);
        px(direction * line_height * lines_per_tick)
    }

    pub(super) fn selection_hit_position(&self, position: Point<Pixels>) -> Point<Pixels> {
        let Some(cache) = self.layout_cache.as_ref() else {
            return position;
        };

        Self::selection_hit_position_for_cache(&cache.metrics, position)
    }

    pub(super) fn selection_hit_position_for_cache(cache: &ScrollMetrics, position: Point<Pixels>) -> Point<Pixels> {
        let top = cache.text_viewport.top();
        let bottom = cache.text_viewport.bottom();
        let left = cache.text_viewport.left();
        let right = cache.text_viewport.right() - px(0.5);

        let x = position.x.max(left).min(right.max(left));
        let y = position.y.max(top).min((bottom - px(0.5)).max(top));
        point(x, y)
    }

    pub(super) fn ensure_cursor_visible(&mut self) {
        self.reveal_caret = true;
    }

    pub(super) fn geometry(&self) -> Option<&Geometry> {
        let cache = self.layout_cache.as_ref()?;
        (cache.key.text == self.model.value).then_some(&cache.geometry)
    }

    pub(super) fn hit(&self, position: Point<Pixels>) -> Option<ParagraphPosition> {
        let geometry = self.geometry()?;
        // Drag autoscroll may have moved between the last paint and this hit.
        geometry
            .layout
            .hit_test(point(
                position.x - geometry.origin.x,
                position.y - geometry.viewport.top() + self.vertical_scroll,
            ))
            .ok()
    }

    pub(super) fn position(&self, index: usize) -> ParagraphPosition {
        at(self.model.value.char_indices().nth(index).map_or(self.model.value.len(), |(i, _)| i))
    }

    pub(super) fn positions(&self) -> (ParagraphPosition, ParagraphPosition) {
        let caret = ParagraphPosition { affinity: self.caret_affinity, ..self.position(self.state.cursor) };
        let anchor = self
            .state
            .selection_anchor
            .map_or(caret, |index| ParagraphPosition { affinity: self.anchor_affinity, ..self.position(index) });
        (anchor, caret)
    }

    pub(super) fn reset_affinity(&mut self) {
        self.caret_affinity = TextAffinity::Downstream;
        self.anchor_affinity = TextAffinity::Downstream;
        self.preferred_x = None;
    }

    pub(super) fn set_position(&mut self, target: ParagraphPosition, extend: bool) {
        if self.state.selection_anchor.is_none() {
            self.anchor_affinity = self.caret_affinity;
        }
        self.caret_affinity = target.affinity;
        self.state.set_cursor(self.model.value[..target.byte_index].chars().count(), extend);
        self.preferred_x = None;
        self.state.preferred_column = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;
    fn metrics() -> ScrollMetrics {
        ScrollMetrics {
            text_viewport: Bounds::new(point(px(0.), px(0.)), size(px(100.), px(60.))),
            line_height: px(20.),
            content_height: px(100.),
        }
    }
    #[test]
    fn max_vertical_scroll_uses_content_minus_viewport_height() {
        let cache = metrics();

        assert_eq!(TextArea::max_vertical_scroll_for_cache(&cache), px(40.0));
    }

    #[test]
    fn clamped_vertical_scroll_stays_inside_scrollable_range() {
        let cache = metrics();

        assert_eq!(TextArea::clamped_vertical_scroll(&cache, px(-10.0)), px(0.0));
        assert_eq!(TextArea::clamped_vertical_scroll(&cache, px(30.0)), px(30.0));
        assert_eq!(TextArea::clamped_vertical_scroll(&cache, px(100.0)), px(40.0));
    }

    #[test]
    fn selection_autoscroll_delta_is_zero_inside_viewport() {
        let cache = metrics();

        assert_eq!(TextArea::selection_autoscroll_delta_for_cache(&cache, point(px(10.0), px(30.0))), px(0.0));
    }

    #[test]
    fn selection_autoscroll_delta_follows_pointer_overflow_direction() {
        let cache = metrics();

        assert_eq!(TextArea::selection_autoscroll_delta_for_cache(&cache, point(px(10.0), px(-10.0))), px(-20.0));
        assert_eq!(TextArea::selection_autoscroll_delta_for_cache(&cache, point(px(10.0), px(70.0))), px(20.0));
    }

    #[test]
    fn selection_autoscroll_delta_accelerates_and_caps_by_distance() {
        let cache = metrics();

        assert_eq!(TextArea::selection_autoscroll_delta_for_cache(&cache, point(px(10.0), px(260.0))), px(120.0));
    }

    #[test]
    fn selection_hit_position_clamps_to_viewport_edges() {
        let cache = metrics();
        assert_eq!(
            TextArea::selection_hit_position_for_cache(&cache, point(px(50.0), px(-10.0))),
            point(px(50.0), px(0.0))
        );

        assert_eq!(
            TextArea::selection_hit_position_for_cache(&cache, point(px(-20.0), px(-10.0))),
            point(px(0.0), px(0.0))
        );
        assert_eq!(
            TextArea::selection_hit_position_for_cache(&cache, point(px(120.0), px(90.0))),
            point(px(99.5), px(59.5))
        );
        assert_eq!(
            TextArea::selection_hit_position_for_cache(&cache, point(px(-20.0), px(30.0))),
            point(px(0.0), px(30.0))
        );
        assert_eq!(
            TextArea::selection_hit_position_for_cache(&cache, point(px(120.0), px(30.0))),
            point(px(99.5), px(30.0))
        );
    }
}
