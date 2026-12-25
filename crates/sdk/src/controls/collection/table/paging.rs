use gpui::{App, AppContext, Context, Entity, EventEmitter, Render, Window, div, prelude::*};

use crate::controls::pager::{PagerBuilder, PagerControl, PagerEvent};
use crate::infra::label::UiText;
use super::control::{TableControl, TableEvent};
use super::model::TableBuilder;

type SelectionSummary = Box<dyn Fn(usize, usize) -> UiText>;

pub type PagingTable<T> = Entity<PagingTableControl<T>>;

pub struct PagingTableControl<T: 'static> {
    list: Entity<TableControl<T>>,
    pager: Entity<PagerControl>,
    summary: Option<SelectionSummary>,
    show_summary: bool,
    counts: Option<(usize, usize)>,
    // Retain the user's last manual size and choices while the viewport controls the size.
    manual: Option<(usize, Vec<usize>)>,
}

impl<T: 'static> PagingTableControl<T> {
    pub fn new(list: Entity<TableControl<T>>, pager: Entity<PagerControl>, cx: &mut Context<Self>) -> Self {
        Self::with_summary(list, pager, None, cx)
    }

    fn with_summary(
        list: Entity<TableControl<T>>,
        pager: Entity<PagerControl>,
        summary: Option<SelectionSummary>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&list, |this, _, cx| this.sync_pager(cx)).detach();
        cx.subscribe(&pager, |this, _, event, cx| {
            this.list.update(cx, |list, cx| {
                if !list.is_enabled() {
                    return;
                }
                match event {
                    PagerEvent::PageChanged { page } => list.change_page(*page, true, cx),
                    PagerEvent::PageSizeChanged { page_size } if !list.should_sync_page_size_to_viewport() => {
                        list.change_page_size(*page_size, true, cx)
                    }
                    _ => {}
                }
            });
        })
        .detach();
        cx.subscribe(&list, |_, _, event, cx| cx.emit(event.clone())).detach();

        let mut this = Self { list, pager, summary, show_summary: true, counts: None, manual: None };
        this.sync_pager(cx);
        this
    }

    fn sync_pager(&mut self, cx: &mut Context<Self>) {
        let list = self.list.read(cx);
        let enabled = list.is_enabled();
        let automatic = list.should_sync_page_size_to_viewport();
        let (size, pages, page) = (list.page_size(), list.page_count(), list.current_page());
        let counts = self.show_summary.then_some((list.selected_indices().len(), list.items().len()));
        self.pager.update(cx, |pager, cx| {
            pager.set_host_enabled(enabled, cx);
            if let Some(size) = size {
                if automatic && self.manual.is_none() {
                    self.manual = Some((size, pager.page_size_options().to_vec()));
                    pager.set_page_size_options([], cx);
                } else if !automatic && let Some((_, options)) = self.manual.take() {
                    pager.set_page_size_options(options, cx);
                }
                pager.set_page_count(pages, cx);
                // Re-selecting the current size dismisses the picker. Hover and selection must leave it open.
                if pager.page_size() != size {
                    pager.set_page_size(size, cx);
                }
                pager.set_page(page, cx);
            }
            if let Some(summary) = &self.summary
                && self.counts != counts
            {
                self.counts = counts;
                pager.set_fallback_info(counts.map(|(selected, total)| summary(selected, total)), cx);
            }
        });
    }

    /// Show or hide the configured selection summary without changing the selection or custom Pager info.
    pub fn set_selection_summary_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.show_summary = visible;
        self.sync_pager(cx);
    }

    /// Fit the page to the available height, or restore the last manual size and picker.
    /// An explicit visible row count takes precedence. This setter is silent.
    pub fn set_auto_page_size(&mut self, automatic: bool, cx: &mut Context<Self>) {
        let manual_size = self.manual.as_ref().map(|(size, _)| *size);
        self.list.update(cx, |list, cx| {
            list.set_auto_page_size(automatic, manual_size, cx);
        });
        self.sync_pager(cx);
        cx.notify();
    }

    pub fn list(&self) -> &Entity<TableControl<T>> {
        &self.list
    }

    pub fn pager(&self) -> &Entity<PagerControl> {
        &self.pager
    }

    fn fills_height(&self, cx: &App) -> bool {
        self.list.read(cx).fills_height()
    }
}

impl<T: 'static> EventEmitter<TableEvent> for PagingTableControl<T> {}

impl<T: 'static> Render for PagingTableControl<T> {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list.clone();
        let pager = self.pager.clone();
        if self.fills_height(cx) {
            div()
                .size_full()
                .min_h_0()
                .flex()
                .flex_col()
                .child(div().flex_1().min_h_0().w_full().child(list))
                .child(div().flex_none().w_full().child(pager))
        } else {
            div().w_full().flex().flex_col().child(list).child(pager)
        }
    }
}

pub struct PagingTableBuilder<T: 'static> {
    callbacks: crate::infra::callbacks::EventCallbacks<crate::controls::table::TableEvent>,

    list_builder: TableBuilder<T>,
    pager_builder: PagerBuilder,
    summary: Option<SelectionSummary>,
}

impl<T: 'static> PagingTableBuilder<T> {
    /// Append an owner-bound handler for every semantic event.
    /// Registrations append in order; released owners are skipped.
    pub fn on_event<M: 'static>(
        mut self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, &crate::controls::table::TableEvent, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.callbacks = self.callbacks.on_event(cx, callback);
        self
    }

    /// Observe every drag/drop lifecycle phase. Alias of `on_row_drag`.
    pub fn on_drag_drop<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, &crate::controls::table::TableRowDragEvent, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_row_drag(cx, callback)
    }

    /// Observe `DragStarted` through the existing drag/drop lifecycle.
    pub fn on_drag_started<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, gpui::EntityId, &Vec<gpui::SharedString>, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::DragStarted { source, item_keys: keys } = event {
                callback(owner, *source, keys, cx);
            }
        })
    }

    /// Observe `ItemsRemoved` through the existing drag/drop lifecycle.
    pub fn on_items_removed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, gpui::EntityId, gpui::EntityId, &Vec<gpui::SharedString>, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::ItemsRemoved { source, target, item_keys: keys } = event {
                callback(owner, *source, *target, keys, cx);
            }
        })
    }

    /// Observe `ItemsAdded` through the existing drag/drop lifecycle.
    pub fn on_items_added<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(
            &mut M,
            gpui::EntityId,
            gpui::EntityId,
            &Vec<gpui::SharedString>,
            &Option<gpui::SharedString>,
            &mut gpui::Context<M>,
        ) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::ItemsAdded { source, target, item_keys: keys, before } =
                event
            {
                callback(owner, *source, *target, keys, before, cx);
            }
        })
    }

    /// Observe `ItemsReordered` through the existing drag/drop lifecycle.
    pub fn on_items_reordered<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(
            &mut M,
            gpui::EntityId,
            &Vec<gpui::SharedString>,
            &Option<gpui::SharedString>,
            &mut gpui::Context<M>,
        ) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::ItemsReordered { target, item_keys: keys, before } = event {
                callback(owner, *target, keys, before, cx);
            }
        })
    }

    /// Observe `Dropped` through the existing drag/drop lifecycle.
    pub fn on_dropped<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(
            &mut M,
            gpui::EntityId,
            gpui::EntityId,
            &Vec<gpui::SharedString>,
            &Option<gpui::SharedString>,
            bool,
            &mut gpui::Context<M>,
        ) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::Dropped {
                source,
                target,
                item_keys: keys,
                before,
                changed,
            } = event
            {
                callback(owner, *source, *target, keys, before, *changed, cx);
            }
        })
    }

    /// Observe `DropRejected` through the existing drag/drop lifecycle.
    pub fn on_drop_rejected<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(
            &mut M,
            gpui::EntityId,
            gpui::EntityId,
            &Vec<gpui::SharedString>,
            &Option<gpui::SharedString>,
            &gpui::SharedString,
            &mut gpui::Context<M>,
        ) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::DropRejected {
                source,
                target,
                item_keys: keys,
                before,
                error,
            } = event
            {
                callback(owner, *source, *target, keys, before, error, cx);
            }
        })
    }

    /// Observe `DragEnded` through the existing drag/drop lifecycle.
    pub fn on_drag_ended<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(
            &mut M,
            gpui::EntityId,
            &Vec<gpui::SharedString>,
            crate::infra::drag_drop::DragEndReason,
            &mut gpui::Context<M>,
        ) + 'static,
    ) -> Self {
        self.on_drag_drop(cx, move |owner, event, cx| {
            if let crate::infra::drag_drop::DragDropEvent::DragEnded { source, item_keys: keys, reason } = event {
                callback(owner, *source, keys, *reason, cx);
            }
        })
    }

    /// Handle `TableEvent::RowDrag` through the existing event stream.
    pub fn on_row_drag<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, &crate::controls::table::TableRowDragEvent, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::RowDrag(event) = event {
                callback(owner, event, cx);
            }
        })
    }

    /// Handle `TableEvent::SelectionChanged` through the existing event stream.
    pub fn on_selection_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, &Vec<usize>, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::SelectionChanged { selected_indices } = event {
                callback(owner, selected_indices, cx);
            }
        })
    }

    /// Handle `TableEvent::SelectedKeysChanged` through the existing event stream.
    pub fn on_selected_keys_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, &Vec<gpui::SharedString>, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::SelectedKeysChanged { selected_keys } = event {
                callback(owner, selected_keys, cx);
            }
        })
    }

    /// Handle `TableEvent::ActiveItemChanged` through the existing event stream.
    pub fn on_active_item_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, &Option<usize>, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::ActiveItemChanged { index: active_index } = event {
                callback(owner, active_index, cx);
            }
        })
    }

    /// Handle `TableEvent::PageChanged` through the existing event stream.
    pub fn on_page_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, usize, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::PageChanged { page } = event {
                callback(owner, *page, cx);
            }
        })
    }

    /// Handle `TableEvent::PageSizeChanged` through the existing event stream.
    pub fn on_page_size_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, usize, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::PageSizeChanged { page_size } = event {
                callback(owner, *page_size, cx);
            }
        })
    }

    /// Handle `TableEvent::ScrollChanged` through the existing event stream.
    pub fn on_scroll_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, usize, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::ScrollChanged { top_index } = event {
                callback(owner, *top_index, cx);
            }
        })
    }

    /// Handle a right-click on a row: its index, and where in the window.
    pub fn on_item_context_requested<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, usize, gpui::Point<gpui::Pixels>, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::ItemContextRequested { index, position, .. } = event {
                callback(owner, *index, *position, cx);
            }
        })
    }

    /// Handle a row being double-clicked or Enter pressed on it.
    pub fn on_activate<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, usize, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::Activate { index, .. } = event {
                callback(owner, *index, cx);
            }
        })
    }

    /// Handle `TableEvent::FocusChanged` through the existing event stream.
    pub fn on_focus_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, bool, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::FocusChanged { focused } = event {
                callback(owner, *focused, cx);
            }
        })
    }

    /// Handle `TableEvent::ItemHoverChanged` through the existing event stream.
    pub fn on_item_hover_changed<M: 'static>(
        self,
        cx: &gpui::Context<M>,
        callback: impl Fn(&mut M, usize, bool, &mut gpui::Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let crate::controls::table::TableEvent::ItemHoverChanged { index, hovered } = event {
                callback(owner, *index, *hovered, cx);
            }
        })
    }

    pub fn new(list_builder: TableBuilder<T>, pager_builder: PagerBuilder) -> Self {
        Self { callbacks: Default::default(), list_builder, pager_builder, summary: None }
    }

    /// Supply a localized status for the selected and total row counts across all pages.
    /// Omitted by default. Explicit Pager info text or a custom info slot takes precedence.
    pub fn selection_summary<U: Into<UiText>>(mut self, summary: impl Fn(usize, usize) -> U + 'static) -> Self {
        self.summary = Some(Box::new(move |selected, total| summary(selected, total).into()));
        self
    }

    /// Fill the parent height; see [`TableBuilder::fill_height`].
    pub fn fill_height(mut self) -> Self {
        self.list_builder = self.list_builder.fill_height();
        self
    }

    /// Enable manual resizing between adjacent resizable grid columns.
    pub fn column_resizing(mut self, enabled: bool) -> Self {
        self.list_builder = self.list_builder.column_resizing(enabled);
        self
    }

    pub fn spawn(mut self, cx: &mut impl AppContext) -> PagingTable<T> {
        let callbacks = std::mem::take(&mut self.callbacks);
        let list = self.list_builder.spawn(cx);
        let pager = self.pager_builder.spawn(cx);
        let control = cx.new(|cx| PagingTableControl::with_summary(list, pager, self.summary, cx));
        callbacks.bind(&control, cx);
        control
    }
}

#[cfg(test)]
mod silent_setter_tests {
    use std::sync::{Arc, Mutex};

    use gpui::TestAppContext;

    use super::*;
    use crate::controls::pager::PagerBuilder;

    #[test]
    fn table_preserves_pager_template_and_optional_status() {
        use crate::controls::pager::PagerStyle;
        use crate::controls::table::TableSelectionMode;
        struct Surface(PagingTable<usize>);
        impl Render for Surface {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().child(self.0.clone())
            }
        }
        for (summary, custom_info, expected) in
            [(false, false, None), (true, false, Some("2/12")), (true, true, Some("custom"))]
        {
            let mut app = TestAppContext::single();
            let rendered = Arc::new(Mutex::new(None));
            let output = rendered.clone();
            let (surface, cx) = app.add_window_view(move |_, cx| {
                let list =
                    TableBuilder::new_typed("items").items(0..12).paged(3).selection_mode(TableSelectionMode::Extended);
                let pager = PagerBuilder::new("footer")
                    .style(PagerStyle::Numeric)
                    .info_text_opt(custom_info.then_some("custom"))
                    .with_template_modifier(move |root, model| {
                        *output.lock().unwrap() = Some((model.style, model.info_text.map(ToString::to_string)));
                        root
                    });
                let mut builder = PagingTableBuilder::new(list, pager);
                if summary {
                    builder = builder.selection_summary(|selected, total| format!("{selected}/{total}"));
                }
                Surface(builder.spawn(cx))
            });
            cx.run_until_parked();
            let (table, pager) = cx.update(|_, cx| {
                let view = surface.read(cx).0.read(cx);
                (view.list().clone(), view.pager().clone())
            });
            table.update(cx, |list, cx| {
                list.set_selected_indices([0, 10], cx);
                list.set_page(3, cx);
                list.set_enabled(false, cx);
            });
            cx.run_until_parked();
            assert_eq!(*rendered.lock().unwrap(), Some((PagerStyle::Numeric, expected.map(str::to_owned))));
            assert!(cx.debug_bounds("pager-size").is_none(), "no size label supplied");
            cx.update(|_, cx| {
                let pager = pager.read(cx);
                assert!(!pager.is_enabled());
                assert_eq!((pager.current_page(), pager.page_count(), pager.page_size()), (3, 4, 3));
            });
            table.update(cx, |list, cx| {
                list.set_enabled(true, cx);
                list.set_items(0..2, cx).unwrap();
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                let pager = pager.read(cx);
                assert!(pager.is_enabled());
                assert_eq!((pager.current_page(), pager.page_count()), (0, 1));
            });
            if summary && !custom_info {
                assert_eq!(rendered.lock().unwrap().as_ref().unwrap().1.as_deref(), Some("1/2"));
            }
            app.quit();
            app.run_until_parked();
        }
    }

    #[test]
    fn table_updates_keep_the_apps_pager_enabled_choice() {
        let app = TestAppContext::single();
        app.update(|cx| {
            let table = PagingTableBuilder::new(
                TableBuilder::new_typed("items").items(0..12).paged(3),
                PagerBuilder::new("footer"),
            )
            .spawn(cx);
            let list = table.read(cx).list().clone();
            let pager = table.read(cx).pager().clone();
            // (app's pager choice, table enabled, pager in effect)
            for (requested, table_enabled, expected) in [
                (false, true, false),
                (false, false, false),
                (false, true, false),
                (true, false, false),
                (true, true, true),
            ] {
                pager.update(cx, |pager, cx| pager.set_enabled(requested, cx));
                list.update(cx, |list, cx| list.set_enabled(table_enabled, cx));
                table.update(cx, |table, cx| table.sync_pager(cx));
                assert_eq!(pager.read(cx).is_enabled(), expected, "requested {requested}, table {table_enabled}");
            }
        });
    }

    /// A setter reports nothing, and the pager still follows the table; the pager's own picks are reported (#409).
    #[test]
    fn setting_the_page_is_silent_and_the_pager_follows() {
        let app = TestAppContext::single();
        let paging = app.update(|cx| {
            let table = TableBuilder::new_typed("rows").items(0..30).paged(10);
            PagingTableBuilder::new(table, PagerBuilder::new("rows-pager")).spawn(cx)
        });
        let (list, pager) = app.read(|cx| (paging.read(cx).list().clone(), paging.read(cx).pager().clone()));
        let pages: Arc<Mutex<Vec<usize>>> = Arc::default();
        let _subscription = app.update(|cx| {
            let pages = pages.clone();
            cx.subscribe(&list, move |_, event: &TableEvent, _| {
                if let TableEvent::PageChanged { page } = event {
                    pages.lock().unwrap().push(*page);
                }
            })
        });

        app.update(|cx| list.update(cx, |list, cx| list.set_page(2, cx)));
        app.run_until_parked();
        assert!(pages.lock().unwrap().is_empty(), "a setter reports nothing");
        app.read(|cx| assert_eq!(pager.read(cx).current_page(), 2, "the pager follows"));

        app.update(|cx| pager.update(cx, |_, cx| cx.emit(PagerEvent::PageChanged { page: 1 })));
        app.run_until_parked();
        assert_eq!(*pages.lock().unwrap(), [1], "a pick on the pager is reported");
    }
}
