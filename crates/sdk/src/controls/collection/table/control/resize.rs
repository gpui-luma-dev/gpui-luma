use gpui::{
    AnyElement, Context, DragMoveEvent, EntityId, MouseButton, MouseDownEvent, MouseUpEvent, Render, Window, div,
    prelude::*, px,
};

use super::super::model::{TableColumnWidth, render_grid_view_header_column_slot};
use crate::style::PartRead;
use super::TableControl;

const MIN_COLUMN_WIDTH: f32 = 48.0;

pub(super) struct ColumnResize {
    index: usize,
    start_x: f32,
    pub(super) rtl: bool,
    viewport_width: f32,
    widths: Vec<f32>,
    original: Vec<(TableColumnWidth, f32)>,
}

#[derive(Clone)]
pub(super) struct ColumnResizeDrag(EntityId);

impl Render for ColumnResizeDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl<T: 'static> TableControl<T> {
    pub(super) fn render_grid_header(&self, style: &crate::style::lss::Resolved, cx: &mut Context<Self>) -> AnyElement {
        let root = style.root();
        let (column_padding_x, hit_width, line_width, extension) = (
            root.number("column_padding_x"),
            root.number("column_resize_hit_width"),
            root.number("column_resize_line_width"),
            root.number("column_resize_vertical_extension"),
        );
        let (active_color, border) =
            (style.part(crate::style::lss::PartId::new("header")).color("foreground"), root.color("border"));
        let rtl = super::super::is_rtl(cx);
        let mut row = div().w_full().flex().items_center().when(rtl, |row| row.flex_row_reverse());
        for (index, column) in self.model.columns.iter().enumerate() {
            let label = column.resolve_header(cx);
            let slot = render_grid_view_header_column_slot(
                column.width(),
                column.fill_weight,
                column.cell_layout(),
                column_padding_x,
                label.clone().into_any_element(),
            );
            let slot = super::super::accessibility::header(slot, index, label);
            #[cfg(any(test, feature = "test-support"))]
            let slot = slot.debug_selector(move || format!("table-column-{index}"));
            row = row.child(slot);
        }
        let owner = cx.entity().downgrade();
        let row = row
            .on_children_prepainted(move |bounds, _, cx| {
                let changed = owner
                    .update(cx, |table, _| {
                        let widths = bounds.iter().map(|bounds| bounds.size.width.as_f32()).collect::<Vec<_>>();
                        let changed = table.measured_column_widths != widths;
                        table.measured_column_widths = widths;
                        changed && table.model.column_resizing
                    })
                    .unwrap_or(false);
                if changed {
                    let owner = owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            })
            .id("table-header-row")
            .role(gpui::Role::Row)
            .aria_row_index(0);
        // Paint handles above all labels, outside the column slots. A zero-width
        // column must not clip its own resize handle or let labels cover it.
        let mut header = div().w_full().relative().child(row);
        let mut divider_x = 0.0;
        for (index, width) in self.measured_column_widths.iter().enumerate() {
            divider_x += width;
            if self.can_resize_column(index) && self.measured_column_widths.len() == self.model.columns.len() {
                let drag = ColumnResizeDrag(cx.entity_id());
                let active = self.column_resize.as_ref().is_some_and(|resize| resize.index == index);
                let handle = self.resize_handle(index, rtl, cx);
                #[cfg(any(test, feature = "test-support"))]
                let handle = handle.debug_selector(move || format!("table-column-resize-{index}"));
                header = header.child(
                    handle
                        .absolute()
                        // Center the hit target on the divider. A target ending
                        // at the divider excludes clicks on its right edge.
                        .when(rtl, |handle| handle.right(px(divider_x - hit_width * 0.5)))
                        .when(!rtl, |handle| handle.left(px(divider_x - hit_width * 0.5)))
                        .top(px(-extension))
                        .bottom(px(-extension))
                        .w(px(hit_width))
                        .cursor_col_resize()
                        .group("table-column-resize")
                        .child(
                            div()
                                .absolute()
                                .left(px((hit_width - line_width) * 0.5))
                                .top(px(extension))
                                .bottom(px(extension))
                                .w(px(line_width))
                                .bg(if active { active_color } else { border })
                                .group_hover("table-column-resize", |style| style.bg(active_color)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |table, event, window, cx| {
                                table.start_column_resize(index, event, window, cx);
                            }),
                        )
                        .on_drag(drag, |drag, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| drag.clone())
                        }),
                );
            }
        }
        let owner = cx.entity().downgrade();
        header
            .on_children_prepainted(move |bounds, _, cx| {
                let Some(header) = bounds.first() else { return };
                let width = header.size.width.as_f32();
                let cancel = owner
                    .update(cx, |table, _| {
                        // Measure the viewport itself: total column width can change
                        // during a valid drag when previously overflowing columns fit.
                        let changed = table
                            .column_resize
                            .as_ref()
                            .is_some_and(|resize| (resize.viewport_width - width).abs() > 1.0);
                        table.measured_header_width = width;
                        changed
                    })
                    .unwrap_or(false);
                if cancel {
                    // Apply after this frame so header and rows use the same geometry.
                    let owner = owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |table, cx| table.cancel_column_resize(cx));
                    });
                }
            })
            .into_any_element()
    }

    pub(super) fn resize_handle(&self, index: usize, rtl: bool, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        use gpui::accesskit::{Action, ActionData};
        let width = self.measured_column_widths[index];
        let next = self.measured_column_widths[index + 1];
        let min = MIN_COLUMN_WIDTH.min(width);
        let max = width + next - MIN_COLUMN_WIDTH.min(next);
        let mut handle = div()
            .id(("table-column-resize", index))
            .focusable()
            .tab_stop(true)
            .role(gpui::Role::Splitter)
            .aria_orientation(gpui::Orientation::Vertical)
            .aria_label(self.model.columns[index].resolve_header(cx))
            .aria_numeric_value(width.into())
            .aria_min_numeric_value(min.into())
            .aria_max_numeric_value(max.into())
            .aria_numeric_value_step(8.)
            .on_key_down(cx.listener(move |table, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let delta = match event.keystroke.key.as_str() {
                    "left" => -8.,
                    "right" => 8.,
                    _ => return,
                };
                table.adjust_column(index, if rtl { -delta } else { delta }, cx);
                cx.stop_propagation();
            }));
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            let owner = cx.weak_entity();
            handle = handle.on_a11y_action(action, move |data, _, cx| {
                let _ = owner.update(cx, |table, cx| {
                    let delta = match (action, data) {
                        (Action::Increment, _) => 8.,
                        (Action::Decrement, _) => -8.,
                        (Action::SetValue, Some(ActionData::NumericValue(target))) if target.is_finite() => {
                            let Some(current) = table.measured_column_widths.get(index) else {
                                return;
                            };
                            *target as f32 - current
                        }
                        _ => return,
                    };
                    table.adjust_column(index, delta, cx);
                });
            });
        }
        handle
    }

    pub(super) fn adjust_column(&mut self, index: usize, delta: f32, cx: &mut Context<Self>) {
        if !self.can_resize_column(index)
            || self.column_resize.is_some()
            || !delta.is_finite()
            || self.measured_column_widths.len() != self.model.columns.len()
        {
            return;
        }
        Self::resize_columns(&mut self.model.columns, &self.measured_column_widths, index, delta);
        self.invalidate_measurements(cx);
    }

    fn can_resize_column(&self, index: usize) -> bool {
        self.model.enabled
            && self.model.column_resizing
            && self.model.grid_header
            && self.model.columns.get(index).is_some_and(|column| column.resizable)
            && self.model.columns.get(index + 1).is_some_and(|column| column.resizable)
    }

    fn start_column_resize(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_resize_column(index)
            || self.measured_column_widths.len() != self.model.columns.len()
            || self.measured_column_widths.iter().any(|width| !width.is_finite() || *width < 0.0)
        {
            return;
        }
        self.cancel_column_resize(cx);
        self.focus_handle.focus(window, cx);
        self.column_resize = Some(ColumnResize {
            index,
            start_x: event.position.x.as_f32(),
            rtl: super::super::is_rtl(cx),
            viewport_width: self.measured_header_width,
            widths: self.measured_column_widths.clone(),
            original: self.model.columns.iter().map(|column| (column.width, column.fill_weight)).collect(),
        });
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn handle_column_resize_move(
        &mut self,
        event: &DragMoveEvent<ColumnResizeDrag>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.drag(cx).0 != cx.entity_id() {
            return;
        }
        let Some(resize) = self.column_resize.as_ref() else {
            return;
        };
        let index = resize.index;
        let movement = event.event.position.x.as_f32() - resize.start_x;
        Self::resize_columns(
            &mut self.model.columns,
            &resize.widths,
            index,
            if resize.rtl { -movement } else { movement },
        );
        self.invalidate_measurements(cx);
        cx.stop_propagation();
    }

    fn resize_columns(columns: &mut [super::super::TableColumn<T>], widths: &[f32], index: usize, movement: f32) {
        let first = widths[index];
        let next = widths[index + 1];
        let delta = movement.clamp(MIN_COLUMN_WIDTH.min(first) - first, next - MIN_COLUMN_WIDTH.min(next));
        for (i, column) in columns.iter_mut().enumerate() {
            let width = widths[i]
                + if i == index {
                    delta
                } else if i == index + 1 {
                    -delta
                } else {
                    0.0
                };
            match column.width {
                TableColumnWidth::Fixed(_) if i == index || i == index + 1 => {
                    column.width = TableColumnWidth::Fixed(width);
                }
                // Capture all fill ratios so other fill columns do not move while
                // this pair is resized. They still share space on viewport resize.
                // A fill column can collapse when fixed columns exhaust the
                // viewport. Keep its weight positive so it recovers with space.
                TableColumnWidth::Fill => column.fill_weight = width.max(1.0),
                _ => {}
            }
        }
    }

    pub(super) fn finish_column_resize(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.column_resize.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn cancel_column_resize(&mut self, cx: &mut Context<Self>) {
        if let Some(resize) = self.column_resize.take() {
            for (column, (width, weight)) in self.model.columns.iter_mut().zip(resize.original) {
                column.width = width;
                column.fill_weight = weight;
            }
            self.invalidate_measurements(cx);
        }
    }
}
