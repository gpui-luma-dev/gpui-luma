//! The SDK table on the design surface page (issue #383): the Paging Table and Scrolling Table pages. Its
//! `.lss` (`table`) styles the frame, the header and body rows: hover, pressed, focused, disabled, and
//! `selected` for selected rows. Design mode pins the picked states on every row through the table's theme;
//! `:selected` keeps the selection, and without it no row is selected. A table lays out a virtualized list,
//! so each State matrix cell is a small table of its own, drawn in that cell's states.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use crate::lab_controls::{Choice, labels};
use super::choice_labels::{language_picker, messages};
use xgpui_luma_l10n::Localizer;
use xgpui_luma::prelude::Label;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px};
use xgpui_luma::controls::pager;
use xgpui_luma::controls::table::{self, StyledTable, TableControl, TableEvent, TableTheme};
use xgpui_luma::style::lss::Theme;
use xgpui_luma::style::{StyleBinding, ThemeSource};
use xgpui_luma::theme::MetricTokens;

use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl, SurfaceEvent};
use super::surface_page::ControlSide;
use crate::theme::Look;

/// The `.lss` states a row reads, and `focused` for the frame.
const STATES: [&str; 5] = ["hover", "pressed", "focused", "selected", "disabled"];
/// Row names, with ascenders and descenders.
const NAMES: [&str; 6] = [
    "Quarterly budget",
    "Typography study",
    "Shipping log",
    "Playground sketch",
    "Legacy backup",
    "Holiday photo",
];
/// Rows in the live table, and in a matrix cell's.
const ROWS: usize = 48;
const CELL_ROWS: usize = 3;

/// The live table's size on the stage at actual size, which can be dragged: the paging table's fits eight
/// rows and its pager. Scrolling rows grow to fit their descriptions.
const PAGING_STAGE: (f32, f32) = (610., 385.);
const SCROLLING_STAGE: (f32, f32) = (460., 321.);

pub(super) struct Row {
    id: usize,
    descriptions: Option<Rc<Cell<bool>>>,
}

fn paging_name(row: &Row) -> String {
    format!("{} {:02}", NAMES[(row.id - 1) % NAMES.len()], row.id)
}

fn table_builder(id: impl Into<SharedString>, count: usize) -> table::TableBuilder<Row> {
    table::TableBuilder::new_typed(id)
        .items((1..=count).map(|id| Row { id, descriptions: None }))
        .row_label(paging_name)
        .grid_view([
            table::TableColumn::fixed(
                "ID",
                64.,
                table::default_numeric_column_template(|row: &Row| row.id.to_string()),
            ),
            table::TableColumn::fill("Name", table::default_text_column_template(paging_name)),
            table::TableColumn::fixed(
                "Category",
                120.,
                table::default_text_column_template(|row: &Row| {
                    if row.id.is_multiple_of(2) {
                        "Spreadsheet"
                    } else {
                        "Image"
                    }
                }),
            ),
        ])
}

impl Row {
    fn display_label(&self) -> Label {
        use messages::*;
        let id = self.id;
        let label = Label::new(match (id - 1) % 6 {
            0 => msg_table_budget(id),
            1 => msg_table_typography(id),
            2 => msg_table_shipping(id),
            3 => msg_table_sketch(id),
            4 => msg_table_backup(id),
            _ => msg_table_photo(id),
        });
        if self.descriptions.as_ref().is_some_and(|details| details.get()) {
            label.description(match id % 3 {
                0 => msg_table_review(),
                1 => msg_table_today(),
                _ => msg_table_yesterday(),
            })
        } else {
            label
        }
    }
}

fn scrolling_builder(
    id: impl Into<SharedString>,
    count: usize,
    descriptions: &Rc<Cell<bool>>,
) -> table::TableBuilder<Row> {
    use messages::*;
    table::TableBuilder::new_typed(id)
        .items((1..=count).map(|id| Row { id, descriptions: Some(descriptions.clone()) }))
        .aria_label(msg_table_files())
        .row_label(Row::display_label)
        .group_label(msg_table_moving)
        .selection_mode(table::TableSelectionMode::Extended)
        .column_resizing(true)
        .grid_view([
            table::TableColumn::fixed(
                msg_table_id(),
                64.,
                table::default_numeric_column_template(|row: &Row| row.id.to_string()),
            ),
            table::TableColumn::fill(msg_table_name(), table::default_text_column_template(Row::display_label)),
            table::TableColumn::fixed(
                msg_table_category(),
                120.,
                table::default_text_column_template(|row: &Row| {
                    if row.id.is_multiple_of(2) {
                        msg_table_spreadsheet()
                    } else {
                        msg_table_image()
                    }
                }),
            ),
        ])
}

/// The table from a theme's `table` control, every row in the picked states when some are pinned.
struct PinnedTableTheme {
    base: StyledTable,
    pinned: Option<StateSet>,
    /// Whether the rows draw the picked states too (matrix cells), or only the frame (the live table, whose rows a
    /// state override pins).
    rows: bool,
}

impl PinnedTableTheme {
    fn new(theme: Theme, pinned: Option<StateSet>) -> Self {
        Self { base: StyledTable::new(StyleBinding::new("table", ThemeSource::Fixed(theme))), pinned, rows: true }
    }

    /// This theme with only the frame in the picked states.
    fn frame_only(self) -> Self {
        Self { rows: false, ..self }
    }

    /// The base binding with the picked `names` pinned in its key (#433).
    fn pinned(&self, names: &[&str]) -> StyleBinding {
        let base = self.base.binding();
        match &self.pinned {
            Some(states) => names.iter().fold(base, |binding, name| binding.state(name, states.has(name))),
            None => base,
        }
    }
}

impl TableTheme for PinnedTableTheme {
    /// The frame in its picked focus and disabled states.
    fn style(&self) -> StyleBinding {
        self.pinned(&["focused", "disabled"])
    }

    /// The rows in their picked states (matrix cells), or their own (the live table, whose rows a state override
    /// pins).
    fn row_style(&self) -> StyleBinding {
        if self.rows {
            self.pinned(&["hover", "pressed", "focused", "disabled", "selected"])
        } else {
            self.base.binding()
        }
    }

    fn metrics(&self) -> MetricTokens {
        MetricTokens::default()
    }
}

enum TableKind {
    Paging,
    Scrolling { language: Choice, content: Choice, descriptions: Rc<Cell<bool>> },
}

pub(super) struct TableSurface {
    kind: TableKind,
    /// The page's control: the paging table, or the table itself.
    view: AnyView,
    table: Entity<TableControl<Row>>,
    /// Each matrix cell's table, made with the theme last bound.
    cells: RefCell<HashMap<SharedString, Entity<TableControl<Row>>>>,
}

impl TableSurface {
    pub(super) fn make_paging(_look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let paging = table::PagingTableBuilder::new(
            table_builder("workshop-sdk-paging-table", ROWS).paged(8).fill_height(),
            pager::PagerBuilder::new("workshop-sdk-table-pager").page_size_options([8, 16, 24]),
        )
        .spawn(cx);
        let table = paging.read(cx).list().clone();
        Box::new(Self { kind: TableKind::Paging, view: paging.into(), table, cells: RefCell::default() })
    }

    pub(super) fn make_scrolling(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let language = language_picker("scrolling-table", look, cx);
        let descriptions = Rc::new(Cell::new(true));
        let details = descriptions.clone();
        let content = Choice::new(
            "scrolling-table-content",
            "Content",
            look,
            labels(&["Label only", "Label + description"]),
            1,
            cx,
            move |side, index, cx| {
                details.set(index == 1);
                side.bind_control(cx);
                cx.notify();
            },
        );
        let table = scrolling_builder("workshop-sdk-scrolling-table", ROWS, &descriptions)
            .scroll_mode(table::TableScrollMode::ScrollSmooth)
            .fill_height()
            .spawn(cx);
        table.update(cx, |table, cx| {
            table.set_row_key(|row| row.id.to_string(), cx).expect("unique file IDs");
            table.set_row_reordering(true, cx).expect("file IDs configured");
        });
        cx.observe_global::<Localizer>(|side, cx| side.bind_control(cx)).detach();
        Box::new(Self {
            kind: TableKind::Scrolling { language, content, descriptions },
            view: table.clone().into(),
            table,
            cells: RefCell::default(),
        })
    }

    fn stage(&self) -> (f32, f32) {
        match self.kind {
            TableKind::Paging => PAGING_STAGE,
            TableKind::Scrolling { .. } => SCROLLING_STAGE,
        }
    }

    /// The SDK table, for tests.
    #[cfg(all(test, feature = "test-support"))]
    pub(super) fn table(&self) -> Entity<TableControl<Row>> {
        self.table.clone()
    }
}

impl SurfaceControl for TableSurface {
    fn title(&self) -> &'static str {
        match self.kind {
            TableKind::Paging => "Paging Table",
            TableKind::Scrolling { .. } => "Scrolling Table",
        }
    }

    fn view(&self) -> AnyView {
        self.view.clone()
    }

    fn options(&self) -> Option<AnyElement> {
        let TableKind::Scrolling { language, .. } = &self.kind else {
            return None;
        };
        Some(language.clone().into_any_element())
    }

    fn design_options(&self) -> Option<AnyElement> {
        let TableKind::Scrolling { content, .. } = &self.kind else {
            return None;
        };
        Some(content.clone().into_any_element())
    }

    /// The table fills the size the stage gives it, which can be dragged.
    fn stage_width(&self) -> Option<f32> {
        Some(self.stage().0)
    }

    fn stage_height(&self) -> Option<f32> {
        Some(self.stage().1)
    }

    fn bind(&self, theme: Theme, pinned: Option<&StateSet>, cx: &mut App) {
        // The frame draws the picked states; of the rows, only the first does, the others draw at rest (#397).
        let styled = Arc::new(PinnedTableTheme::new(theme, pinned.cloned()).frame_only());
        let rows = pinned.map(|states| states.first_item_override(0usize));
        self.table.update(cx, |table, cx| {
            table.set_theme(styled, cx);
            table.set_item_state_override(rows, cx);
        });
        // Cells are remade in the new theme.
        self.cells.borrow_mut().clear();
    }

    fn set_enabled(&self, enabled: bool, cx: &mut App) {
        self.table.update(cx, |table, cx| table.set_enabled(enabled, cx));
    }

    fn template_states(&self) -> Vec<&'static str> {
        STATES.to_vec()
    }

    /// Whether a row is selected.
    fn lasting_states(&self, cx: &App) -> Vec<(&'static str, bool)> {
        vec![("selected", !self.table.read(cx).selected_indices().is_empty())]
    }

    fn subscribe(&self, cx: &mut Context<ControlSide>, on_event: OnSurfaceEvent) -> Subscription {
        cx.subscribe(&self.table, move |side: &mut ControlSide, _, event: &TableEvent, cx| {
            // Scrolling reports are noise.
            if matches!(event, TableEvent::ScrollChanged { .. }) {
                return;
            }
            let state = match event {
                TableEvent::ItemHoverChanged { hovered, .. } => Some(("hover", *hovered)),
                TableEvent::FocusChanged { focused } => Some(("focused", *focused)),
                TableEvent::SelectionChanged { selected_indices } => Some(("selected", !selected_indices.is_empty())),
                _ => None,
            };
            on_event(side, SurfaceEvent { line: format!("{event:?}"), state }, cx);
        })
    }

    /// A three-row table in `states`, its second row selected when `:selected` is.
    fn cell(&self, theme: &Theme, id: SharedString, states: &StateSet, _: &mut Window, cx: &mut App) -> AnyElement {
        let table = self
            .cells
            .borrow_mut()
            .entry(id.clone())
            .or_insert_with(|| {
                match &self.kind {
                    TableKind::Paging => table_builder(id, CELL_ROWS),
                    TableKind::Scrolling { descriptions, .. } => {
                        let builder = scrolling_builder(id, CELL_ROWS, descriptions);
                        if descriptions.get() {
                            builder.visible_row_height(64_f32)
                        } else {
                            builder
                        }
                    }
                }
                .selected_index(1)
                .visible_rows(CELL_ROWS)
                .enabled(false)
                .theme(Arc::new(PinnedTableTheme::new(theme.clone(), Some(states.clone()))))
                .spawn(cx)
            })
            .clone();
        div().w(px(360.)).child(table).into_any_element()
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::{Focusable, TestAppContext};

    use super::*;
    use crate::workshop::surface_page::WorkMode;
    use crate::workshop::tests_support::open_surface;

    #[test]
    fn scrolling_table_mirrors_resizing_and_keeps_keyed_rows_when_labels_change() {
        use gpui::{MouseButton::Left, point};
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "scrolling-table");
        let side = cx.update(|_, cx| page.read(cx).side());
        let (table, language, content) = cx.update(|_, cx| {
            let surface = side.read(cx).control_as::<TableSurface>().unwrap();
            let TableKind::Scrolling { language, content, .. } = &surface.kind else {
                unreachable!()
            };
            (surface.table(), language.clone(), content.clone())
        });
        let first = cx.debug_bounds("table-column-0").unwrap();
        let tall = cx.debug_bounds("table-motion-1").unwrap().size.height;
        assert!(first.left() < cx.debug_bounds("table-column-1").unwrap().left());
        cx.update(|_, cx| language.select(1, cx));
        cx.run_until_parked();
        let rtl = cx.debug_bounds("table-column-0").unwrap();
        assert!(rtl.left() > cx.debug_bounds("table-column-1").unwrap().left());
        let handle = cx.debug_bounds("table-column-resize-0").unwrap().center();
        assert!((handle.x - rtl.left()).abs() < px(1.));
        let end = handle - point(px(26.), px(0.));
        cx.simulate_mouse_down(handle, Left, Default::default());
        cx.simulate_mouse_move(handle - point(px(10.), px(0.)), Left, Default::default());
        cx.simulate_mouse_move(end, Left, Default::default());
        cx.simulate_mouse_up(end, Left, Default::default());
        cx.run_until_parked();
        let resized = cx.debug_bounds("table-column-0").unwrap();
        let cell = cx.debug_bounds("table-cell-0-0").unwrap();
        assert_eq!(resized.size.width, first.size.width + px(26.));
        assert_eq!((resized.left(), resized.right()), (cell.left(), cell.right()));

        let start = cx.debug_bounds("table-motion-1").unwrap().center();
        let second = cx.debug_bounds("table-motion-2").unwrap();
        let target = point(start.x, second.bottom() - px(5.));
        cx.simulate_click(start, Default::default());
        cx.simulate_mouse_down(start, Left, Default::default());
        cx.simulate_mouse_move(start + point(px(15.), px(0.)), Left, Default::default());
        cx.simulate_mouse_move(target, Left, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("table-row-drag-preview").unwrap().right() < target.x);
        cx.simulate_mouse_up(target, Left, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(table.read(cx).items()[0].id, 2);
            assert_eq!(table.read(cx).selected_keys(), [SharedString::from("1")]);
            language.select(0, cx);
        });
        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        cx.update(|_, cx| content.select(0, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("table-motion-1").unwrap().size.height < tall);
        assert_eq!(cx.debug_bounds("table-column-0").unwrap().size.width, resized.size.width);
        cx.update(|_, cx| {
            assert_eq!(table.read(cx).items()[1].id, 1);
            assert_eq!(table.read(cx).selected_indices(), [1]);
        });
    }

    #[test]
    fn the_table_pages_select_rows_and_pin_their_states() {
        for (id, last) in [("paging-table", 47), ("scrolling-table", 47)] {
            let mut app = TestAppContext::single();
            let (page, cx) = open_surface(&mut app, id);
            let side = cx.update(|_, cx| page.read(cx).side());
            let table = cx.update(|_, cx| side.read(cx).control_as::<TableSurface>().expect("a table").table());

            cx.update(|window, cx| table.read(cx).focus_handle(cx).focus(window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("end space");
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(table.read(cx).selected_indices(), [last], "{id}"));
            assert!(cx.update(|_, cx| side.read(cx).state_on("selected")), "{id} follows the selection");

            side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
            side.update(cx, |side, cx| side.choose_interaction("hover", cx));
            cx.run_until_parked();
            let pinned = cx.update(|_, cx| side.read(cx).pinned()).expect("Design draws picked states");
            assert!(pinned.has("hover") && pinned.has("selected"), "{id}: {pinned:?}");

            side.update(cx, |side, cx| side.show_matrix(cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some(), "{id}'s matrix draws tables");
        }
    }
}
