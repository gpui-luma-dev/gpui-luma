use std::sync::Arc;

use gpui::{AnyElement, AppContext, Context, Entity, Pixels, ScrollEvent, SharedString, div, prelude::*, px};

use crate::controls::scroll_container::{ScrollContainer, ScrollbarAutoHideActivate, ScrollbarSide, ScrollbarVisibility};
use crate::controls::scrollbar::{Scrollbar, ScrollbarTemplate};

#[derive(Clone)]
pub struct PopupScrollSurface {
    container: ScrollContainer,
    viewport_height: Pixels,
    row_height: Pixels,
    content_top_padding: Pixels,
    item_count: usize,
    // Measured row starts plus the final bottom. Empty for uniform popup lists.
    row_offsets: Vec<Pixels>,
    scrolling_enabled: bool,
    snap_to_rows: bool,
}

impl PopupScrollSurface {
    pub fn new(
        id: impl Into<SharedString>,
        scrollbar_template: Arc<dyn ScrollbarTemplate>,
        cx: &mut impl AppContext,
    ) -> Self {
        Self {
            container: ScrollContainer::new(id, scrollbar_template, cx),
            viewport_height: px(crate::theme::stylesheet::SharedGeometry::sdk().popup_viewport_height),
            row_height: px(crate::theme::stylesheet::SharedGeometry::sdk().popup_row_height),
            content_top_padding: px(0.0),
            item_count: 0,
            row_offsets: Vec::new(),
            scrolling_enabled: true,
            snap_to_rows: false,
        }
    }

    pub fn set_scrolling_enabled(&mut self, enabled: bool) {
        self.scrolling_enabled = enabled;
        if !enabled {
            self.row_offsets.clear();
        }
    }

    /// Follow reading end by default, or choose an explicit scrollbar edge.
    pub fn scrollbar_side(mut self, side: ScrollbarSide) -> Self {
        self.container = self.container.scrollbar_side(side);
        self
    }

    /// Choose when scrollbar chrome is visible; scrolling remains enabled independently.
    pub fn scrollbar_visibility(mut self, visibility: ScrollbarVisibility) -> Self {
        self.container = self.container.visibility(visibility);
        self
    }

    /// Choose hover, timed scroll activity, or both for auto-hiding chrome.
    pub fn scrollbar_auto_hide_activate(mut self, activate: ScrollbarAutoHideActivate) -> Self {
        self.container = self.container.auto_hide_activate(activate);
        self
    }

    /// Step by whole rows for line-wheel input. Pixel offsets remain precise.
    pub fn set_snap_to_rows(&mut self, enabled: bool) {
        self.snap_to_rows = enabled;
    }

    /// Current viewport offset, independent of delayed scrollbar geometry updates.
    pub fn vertical_offset(&self) -> Pixels {
        self.container.vertical_offset()
    }

    pub fn scrollbar(&self) -> Entity<Scrollbar> {
        self.container.scrollbar()
    }

    /// Apply an exact offset, including fractional scrollbar and trackpad positions.
    pub fn set_vertical_offset<T: 'static>(&self, value: f32, cx: &mut Context<T>) {
        if !self.scrolling_enabled {
            return;
        }
        self.container.set_vertical_offset(value, cx);
    }

    pub fn configure(
        &mut self,
        item_count: usize,
        row_height: Pixels,
        content_top_padding: Pixels,
        viewport_height: Pixels,
    ) {
        if self.item_count != item_count {
            self.row_offsets.clear();
        }
        self.item_count = item_count;
        self.row_height = row_height.max(px(1.0));
        self.content_top_padding = content_top_padding.max(px(0.0));
        self.viewport_height = viewport_height.max(px(1.0));
    }

    pub(crate) fn panel_height(&self, rows: usize, estimate: Pixels) -> Pixels {
        // A later row can wrap more than the initial page. It must fit when focused.
        let Some(&page) = self.row_offsets.get(rows) else {
            return estimate * rows as f32;
        };
        self.row_offsets.windows(2).fold(page, |height, row| height.max(row[1] - row[0]))
    }

    // Check before layout clamps the old offset against the resized content.
    pub(crate) fn panel_anchor(&self, active: Option<usize>) -> Option<usize> {
        let top = self.vertical_offset();
        active
            .filter(|&i| {
                self.row_offsets
                    .get(i..=i + 1)
                    .is_none_or(|row| row[0] < top + self.viewport_height && row[1] > top)
            })
            .or_else(|| {
                // A user can scroll to the end without changing the active row.
                // Keep that end visible when translated rows grow.
                let bottom = *self.row_offsets.last()?;
                (top > px(0.) && top + self.viewport_height >= bottom - px(0.5)).then_some(self.item_count - 1)
            })
    }

    /// Measure in content coordinates so moving the viewport does not change the layout.
    pub(crate) fn measure_panel<T: 'static>(
        &mut self,
        rows: &gpui::ScrollHandle,
        limit: usize,
        active: Option<usize>,
        cx: &mut Context<T>,
    ) {
        if !self.scrolling_enabled || self.item_count <= limit {
            return;
        }
        if rows.children_count() != self.item_count {
            // A custom panel may group its rows. Fall back to its LSS row height.
            if !self.row_offsets.is_empty() {
                self.row_offsets.clear();
                cx.notify();
            }
            return;
        }
        let Some(first) = rows.bounds_for_item(0) else { return };
        let mut changed = self.row_offsets.is_empty();
        self.row_offsets.resize(self.item_count + 1, px(0.));
        for (index, bottom) in self.row_offsets[1..].iter_mut().enumerate() {
            let Some(row) = rows.bounds_for_item(index) else { return };
            let y = row.bottom() - first.top();
            changed |= *bottom != y;
            *bottom = y;
        }
        if !changed {
            return;
        }
        self.viewport_height = self.panel_height(limit, self.row_height);
        if let Some(index) = active {
            self.ensure_item_visible(index, cx);
        }
        cx.notify();
    }

    pub(crate) fn page_target(&self, index: usize, down: bool) -> usize {
        let last = self.item_count.saturating_sub(1);
        let Some(&top) = self.row_offsets.get(index) else {
            let page = self.visible_row_count();
            return if down {
                (index + page).min(last)
            } else {
                index.saturating_sub(page)
            };
        };
        if down {
            self.row_offsets
                .partition_point(|&y| y <= top + self.viewport_height)
                .saturating_sub(1)
                .max(index + 1)
                .min(last)
        } else {
            self.row_offsets.partition_point(|&y| y < top - self.viewport_height).min(index.saturating_sub(1))
        }
    }

    pub fn ensure_item_visible<T: 'static>(&self, item_index: usize, cx: &mut Context<T>) {
        if !self.scrolling_enabled || self.item_count == 0 {
            return;
        }

        let index = item_index.min(self.item_count.saturating_sub(1));
        if let Some(row) = self.row_offsets.get(index..=index + 1) {
            // Layout may have changed before the scroll handle has its new viewport.
            let current = self.vertical_offset();
            let target = current.max(row[1] - self.viewport_height).min(row[0]);
            if target != current {
                self.container.set_vertical_offset(target.as_f32(), cx);
            }
            return;
        }
        let top = self.content_top_padding + (self.row_height * index as f32);
        let bottom = top + self.row_height;
        self.container.ensure_vertical_bounds_visible(top, bottom, cx);
    }

    pub fn sync<T: 'static>(&self, cx: &mut Context<T>) {
        if !self.scrolling_enabled {
            return;
        }
        self.container.sync_scrollbar(cx);
    }

    pub fn visible_row_count(&self) -> usize {
        let content_height = (self.viewport_height - (self.content_top_padding * 2.0)).max(px(1.0));
        ((content_height.as_f32() / self.row_height.as_f32()).floor() as usize).max(1)
    }

    pub fn scroll_wheel<T: 'static>(&mut self, event: &ScrollEvent, cx: &mut Context<T>) -> bool {
        if !self.scrolling_enabled {
            return false;
        }

        let delta = event.delta.pixel_delta(self.row_height).y.as_f32();
        if !delta.is_finite() || delta.abs() <= f32::EPSILON {
            return false;
        }

        self.container.reveal_on_scroll(cx);

        let current = self.container.vertical_offset().as_f32();
        let max = self.container.max_vertical_offset().as_f32();
        let target = if self.snap_to_rows
            && !self.row_offsets.is_empty()
            && let gpui::ScrollDelta::Lines(lines) = event.delta
        {
            // One wheel line advances one row even when it contains several lines of text.
            let steps = lines.y.abs().round().max(1.) as usize;
            let index = if lines.y < 0. {
                self.row_offsets.partition_point(|y| *y <= px(current)).saturating_add(steps - 1)
            } else {
                self.row_offsets.partition_point(|y| *y < px(current)).saturating_sub(steps)
            };
            self.row_offsets.get(index).map_or(max, |y| y.as_f32().min(max))
        } else {
            (current - delta).clamp(0.0, max)
        };
        // Keep exact boundaries reachable and do not quantize trackpad/fractional input.
        let target = if event.delta.precise() || target == 0.0 || target == max {
            target
        } else {
            self.quantize_offset(target).clamp(0.0, max)
        };
        if (target - current).abs() <= f32::EPSILON {
            return false;
        }

        self.container.set_vertical_offset(target, cx);
        true
    }

    /// Pointer-scrolling composition without an owner wheel callback.
    pub fn render(&self, content: AnyElement) -> AnyElement {
        if !self.scrolling_enabled {
            return div().w_full().child(content).into_any_element();
        }
        div().h(self.viewport_height).w_full().child(self.container.render(content)).into_any_element()
    }

    /// Clip and position content while the composite handles wheel input once.
    pub fn render_without_wheel(&self, content: AnyElement) -> AnyElement {
        if !self.scrolling_enabled {
            return div().w_full().child(content).into_any_element();
        }

        div()
            .h(self.viewport_height)
            .w_full()
            .child(self.container.render_without_wheel(content))
            .into_any_element()
    }

    /// Bind the owner's callback inside the popup hitbox, including anchored popups.
    /// The outer composite must not install the same callback a second time.
    pub fn render_with_scroll_wheel(
        &self,
        content: AnyElement,
        handler: impl Fn(&ScrollEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        div().w_full().on_scroll(handler).child(self.render_without_wheel(content)).into_any_element()
    }

    fn quantize_offset(&self, value: f32) -> f32 {
        if !self.snap_to_rows || self.row_height.as_f32() <= f32::EPSILON {
            return value;
        }

        if !self.row_offsets.is_empty() {
            let max = self.container.max_vertical_offset().as_f32();
            let next = self.row_offsets.partition_point(|y| y.as_f32() < value);
            let lower = self.row_offsets[next.saturating_sub(1)].as_f32().min(max);
            let upper = self.row_offsets.get(next).map_or(max, |y| y.as_f32().min(max));
            return if value - lower < upper - value { lower } else { upper };
        }
        let row_height = self.row_height.as_f32();
        (value / row_height).round() * row_height
    }
}
