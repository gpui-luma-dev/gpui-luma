//! Accessibility uses logical column order and global row indices, including the grid header.
use gpui::{App, Div, Role, SharedString, Stateful, prelude::*};
use super::model::{TableModel, TableSelectionMode};
use crate::infra::label::ResolvedLabel;

pub(super) fn table<T: 'static>(shell: Stateful<Div>, model: &TableModel<T>, cx: &App) -> Stateful<Div> {
    let disabled = !model.enabled;
    let multiple = matches!(model.selection_mode, TableSelectionMode::Multiple | TableSelectionMode::Extended);
    shell
        .role(Role::Table)
        .aria_row_count(model.items.len() + usize::from(model.grid_header))
        .aria_column_count(model.columns.len().max(1))
        .when_some(model.aria_label.as_ref(), |table, text| table.aria_label(text.resolve(cx)))
        .when(multiple || disabled, |table| {
            table.a11y_synthetic_children(move |tree| {
                let node = tree.parent_node();
                if multiple {
                    node.set_multiselectable();
                }
                if disabled {
                    node.set_disabled();
                }
            })
        })
}

pub(super) fn row(
    row: Stateful<Div>,
    row_index: usize,
    is_selected: bool,
    active: bool,
    enabled: bool,
    label: Option<&ResolvedLabel>,
) -> Stateful<Div> {
    row.role(Role::Row)
        .aria_row_index(row_index)
        .aria_selected(is_selected)
        .when(active, |row| row.aria_active_descendant())
        .when(!enabled, |row| row.a11y_synthetic_children(|tree| tree.parent_node().set_disabled()))
        .when_some(label, |row, label| {
            row.aria_label(label.title.clone())
                .when_some(label.description.clone(), |row, text| row.aria_description(text))
        })
}

pub(super) fn cell(slot: Div, row_index: usize, index: usize) -> Stateful<Div> {
    slot.id(("table-cell", index)).role(Role::Cell).aria_column_index(index).aria_row_index(row_index)
}

pub(super) fn header(slot: Div, index: usize, label: SharedString) -> Stateful<Div> {
    slot.id(("table-column", index))
        .role(Role::ColumnHeader)
        .aria_row_index(0)
        .aria_column_index(index)
        .when(!label.is_empty(), |slot| slot.aria_label(label))
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::controls::table::{TableBuilder, TableColumn, default_text_column_template};
    use crate::prelude::{Label, UiText};
    use gpui::{Element, TestAppContext, accesskit::Node, div};

    fn node(element: Stateful<Div>) -> Node {
        let mut node = Node::new(element.a11y_role().unwrap());
        element.write_a11y_info(&mut node);
        node
    }

    #[test]
    fn localized_grid_exposes_global_counts_and_selected_row_without_using_ids() {
        let app = TestAppContext::single();
        app.update(|cx| {
            let model = TableBuilder::new_typed("internal-id")
                .items(0..100)
                .aria_label(UiText::localized(|_| "ملفات".into()))
                .row_label(|_: &usize| Label::new(UiText::localized(|_| "صورة".into())).description("أمس"))
                .grid_view([TableColumn::fill(
                    UiText::localized(|_| "الاسم".into()),
                    default_text_column_template(|id: &usize| id.to_string()),
                )])
                .model;
            let root = node(table(div().id("grid"), &model, cx));
            assert_eq!(root.role(), Role::Table);
            assert_eq!(root.label(), Some("ملفات"));
            assert_eq!((root.row_count(), root.column_count()), (Some(101), Some(1)));
            let title = node(header(div(), 0, model.columns[0].resolve_header(cx)));
            assert_eq!(title.role(), Role::ColumnHeader);
            assert_eq!(title.label(), Some("الاسم"));
            let label = model.label_for_row(&model.items[99], cx).unwrap();
            let end = node(row(div().id("row-key"), 100, true, true, true, Some(&label)));
            assert_eq!(end.role(), Role::Row);
            assert_eq!(end.label(), Some("صورة"));
            assert_eq!(end.description(), Some("أمس"));
            assert_eq!(end.is_selected(), Some(true));
            assert_eq!(end.row_index(), Some(100));
            let value = node(cell(div(), 100, 0));
            assert_eq!(value.role(), Role::Cell);
            assert_eq!((value.row_index(), value.column_index()), (Some(100), Some(0)));
            assert_eq!(node(row(div().id("row-key"), 1, false, false, true, None)).label(), None);
        });
    }
}
