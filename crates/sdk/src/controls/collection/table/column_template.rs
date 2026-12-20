use std::sync::Arc;

use crate::style::PartRead;
use crate::infra::label::{Label, ResolvedLabel, edge_alignment};
use crate::style::lss::{Resolved, PartId};
use gpui::{AnyElement, App, Div, Window, div, prelude::*, px};

use super::model::{TableColumnCellTemplate, TableRowRenderModel};

pub type TableColumnRenderModel<'a, T> = TableRowRenderModel<'a, T>;

pub fn default_text_column_template<T, F, S>(value_fn: F) -> TableColumnCellTemplate<T>
where
    T: 'static,
    F: Fn(&T) -> S + Send + Sync + 'static,
    S: Into<Label> + 'static,
{
    Arc::new(move |model, _window, cx| {
        let label = value_fn(model.row).into().resolve(cx);
        label_content(&label, &model.style, false, cx).into_any_element()
    })
}

pub fn default_muted_column_template<T, F, S>(value_fn: F) -> TableColumnCellTemplate<T>
where
    T: 'static,
    F: Fn(&T) -> S + Send + Sync + 'static,
    S: Into<Label> + 'static,
{
    Arc::new(move |model, _window, cx| {
        let label = value_fn(model.row).into().resolve(cx);
        label_content(&label, &model.style, false, cx)
            .opacity(model.style.root().number("column_muted_opacity"))
            .into_any_element()
    })
}

pub fn default_emphasis_column_template<T, F, S>(value_fn: F) -> TableColumnCellTemplate<T>
where
    T: 'static,
    F: Fn(&T) -> S + Send + Sync + 'static,
    S: Into<Label> + 'static,
{
    Arc::new(move |model, _window, cx| {
        let label = value_fn(model.row).into().resolve(cx);
        label_content(&label, &model.style, false, cx)
            .font_weight(gpui::FontWeight(model.style.root().number("column_emphasis_weight").max(100.0)))
            .into_any_element()
    })
}

pub fn default_numeric_column_template<T, F, S>(value_fn: F) -> TableColumnCellTemplate<T>
where
    T: 'static,
    F: Fn(&T) -> S + Send + Sync + 'static,
    S: Into<Label> + 'static,
{
    Arc::new(move |model, _window, cx| {
        let label = value_fn(model.row).into().resolve(cx);
        label_content(&label, &model.style, true, cx).into_any_element()
    })
}

pub(super) fn label_content(label: &ResolvedLabel, style: &Resolved, numeric: bool, cx: &App) -> gpui::Stateful<Div> {
    let rtl = label.direction == crate::infra::popup_placement::LayoutDirection::RightToLeft;
    let right = rtl != numeric;
    let content = if label.description.is_some() {
        let part = style.part(PartId::new("description"));
        let typography = part.typography(12., 16.);
        let detail = div()
            .text_size(px(typography.size))
            .line_height(px(typography.line_height))
            .font_weight(typography.weight)
            .opacity(part.opacity());
        label
            .aligned_block(detail, style.root().number("description_gap"), right, cx)
            .when(numeric && rtl, |block| block.items_start())
            .when(numeric && !rtl, |block| block.items_end())
    } else {
        div()
            .min_w(px(0.))
            .flex()
            .when(right, |cell| cell.justify_end())
            .text_align(edge_alignment(&label.title, right, cx))
            .truncate()
            .child(label.title.clone())
    };
    content
        .w_full()
        .id("table-cell-label")
        .role(gpui::Role::Label)
        .aria_label(label.title.clone())
        .when_some(label.description.clone(), |cell, text| cell.aria_description(text))
}

pub fn column_template_with_modifier<T, F>(base: TableColumnCellTemplate<T>, modifier: F) -> TableColumnCellTemplate<T>
where
    T: 'static,
    F: Fn(AnyElement, &TableColumnRenderModel<'_, T>, &mut Window, &mut App) -> AnyElement + Send + Sync + 'static,
{
    Arc::new(move |model, window, cx| {
        let cell = base(model, window, cx);
        modifier(cell, model, window, cx)
    })
}
