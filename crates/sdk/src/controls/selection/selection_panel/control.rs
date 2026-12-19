use crate::infra::focus_report::ReportsFocus as _;
use crate::style::PartRead;
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, FocusOutEvent, Focusable, IntoElement, MouseDownEvent,
    MouseUpEvent, Render, ScrollEvent, SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::controls::popup_scroll_surface::PopupScrollSurface;
use crate::controls::scrollbar::{ScrollbarEvent, ScrollbarTemplate};
use super::item_template::{SelectionPanelItemTemplate, make_selection_panel_item_template};
use super::model::{
    SelectionPanelRole, HoverActivationPolicy, SelectionPanelBuilder, SelectionPanelItem, SelectionPanelItemLike,
    SelectionPanelModel, default_selection_panel_model,
};
use super::template::{SelectionPanelTemplate, SelectionPanelRenderModel, SelectionPanelTemplateHandlers};
use crate::infra::state::ControlFocusState;
use crate::infra::label::UiText;
use crate::key_handling::{
    ActivateControl, ControlKeyProfile, DecreaseValueLarge, IncreaseValueLarge, SelectFirstItem, SelectLastItem,
    SelectNextItem, SelectPreviousItem,
};

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SelectionPanelEvent {
    HoveredItemChanged { visible_index: Option<usize> },
    Activate { source_index: usize, visible_index: usize, item_id: SharedString },
    ActiveItemChanged { visible_index: Option<usize> },
    FocusChanged { focused: bool },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SelectionPanelState {
    active_visible_index: Option<usize>,
    hovered_visible_index: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionPanelStepDirection {
    Previous,
    Next,
}

pub struct SelectionPanelControl<T = SelectionPanelItem>
where
    T: SelectionPanelItemLike + 'static,
{
    model: SelectionPanelModel<T>,
    state: SelectionPanelState,
    pressed_visible_index: Option<usize>,
    focus_handle: FocusHandle,
    popup_surface: PopupScrollSurface,
    focus_subscriptions: crate::infra::focus_report::FocusSubscriptions,
    focus_report: crate::infra::focus_report::FocusReport,
    _subscriptions: Vec<Subscription>,
}

impl<T> EventEmitter<SelectionPanelEvent> for SelectionPanelControl<T> where T: SelectionPanelItemLike + 'static {}

impl SelectionPanelControl<SelectionPanelItem> {
    pub fn new(id: impl Into<SharedString>, cx: &mut impl AppContext) -> Entity<Self> {
        Self::new_typed(id, cx)
    }
}

impl<T> SelectionPanelControl<T>
where
    T: SelectionPanelItemLike + 'static,
{
    pub fn new_typed(id: impl Into<SharedString>, cx: &mut impl AppContext) -> Entity<Self> {
        let model = default_selection_panel_model::<T>(id);
        cx.new(|cx| Self::from_model(model, None, cx))
    }

    /// Current wheel settings. Keyboard ownership is independent.
    pub fn scroll_interaction(&self) -> crate::interaction::ScrollInteraction {
        self.model.scroll_interaction
    }

    /// Change wheel without resetting focus, selection or position.
    pub fn set_wheel_scroll_policy(&mut self, policy: crate::interaction::WheelScrollPolicy, cx: &mut Context<Self>) {
        self.model.scroll_interaction.wheel = policy;
        cx.notify();
    }

    /// Change boundary without resetting focus, selection or position.
    pub fn set_scroll_boundary_policy(
        &mut self,
        policy: crate::interaction::ScrollBoundaryPolicy,
        cx: &mut Context<Self>,
    ) {
        self.model.scroll_interaction.boundary = policy;
        cx.notify();
    }

    /// Change focus_scope without resetting focus, selection or position.
    pub fn set_wheel_focus_scope(&mut self, policy: crate::interaction::WheelFocusScope, cx: &mut Context<Self>) {
        self.model.scroll_interaction.focus_scope = policy;
        cx.notify();
    }

    /// Change hover behavior without changing focus, selection or active item.
    pub fn set_hover_activation_policy(&mut self, policy: HoverActivationPolicy, cx: &mut Context<Self>) {
        self.model.hover_activation = Some(policy);
        cx.notify();
    }

    pub(crate) fn from_builder(builder: SelectionPanelBuilder<T>, cx: &mut Context<Self>) -> Self {
        Self::from_model(builder.model, builder.initial_active_visible_index, cx)
    }

    pub(crate) fn from_model(
        mut model: SelectionPanelModel<T>,
        initial_active_visible_index: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Self {
        model.visible_indices.retain(|&index| index < model.items.len());

        let mut popup_surface =
            PopupScrollSurface::new(format!("{}-scroll-surface", model.id), model.scrollbar_template.clone(), cx)
                .scrollbar_visibility(model.scrollbar_visibility)
                .scrollbar_auto_hide_activate(model.scrollbar_auto_hide_activate);
        popup_surface.set_scrolling_enabled(model.scrolling);
        popup_surface.set_snap_to_rows(true);

        let subscriptions = vec![cx.subscribe(&popup_surface.scrollbar(), |this, _, event: &ScrollbarEvent, cx| {
            if let ScrollbarEvent::ValueChanged { value } = event {
                this.popup_surface.set_vertical_offset(*value, cx);
                cx.notify();
            }
        })];

        Self {
            focus_handle: cx.focus_handle().tab_stop(model.enabled && model.open),
            model,
            state: SelectionPanelState {
                active_visible_index: initial_active_visible_index,
                hovered_visible_index: None,
            },
            pressed_visible_index: None,
            popup_surface,
            focus_subscriptions: Default::default(),
            focus_report: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_panel_id(&mut self, panel_id: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.model.panel_id = panel_id.into();
        cx.notify();
    }

    /// Change or clear the accessible name without changing selection.
    pub fn set_aria_label(&mut self, label: Option<UiText>, cx: &mut Context<Self>) {
        self.model.aria_label = label;
        cx.notify();
    }

    pub fn set_items(&mut self, items: impl IntoIterator<Item = T>, cx: &mut Context<Self>) {
        let items: Vec<_> = items.into_iter().collect();
        let remap = |source: usize| {
            let id = self.model.items.get(source)?.id();
            items.iter().position(|item| item.id() == id)
        };
        let selected = self.model.selected_source_index.and_then(remap);
        let active = self.active_source_index().and_then(remap);
        self.model.items = items;
        self.model.selected_source_index = selected;
        self.model.visible_indices = (0..self.model.items.len()).collect();
        self.rows_changed(active, cx);
    }

    pub fn set_visible_indices(&mut self, visible_indices: impl IntoIterator<Item = usize>, cx: &mut Context<Self>) {
        let active = self.active_source_index();
        self.model.visible_indices = visible_indices.into_iter().filter(|&i| i < self.model.items.len()).collect();
        self.rows_changed(active, cx);
    }

    fn active_source_index(&self) -> Option<usize> {
        self.model.visible_indices.get(self.state.active_visible_index?).copied()
    }

    fn rows_changed(&mut self, active_source: Option<usize>, cx: &mut Context<Self>) {
        let active = active_source.and_then(|source| self.model.visible_indices.iter().position(|&i| i == source));
        self.state.hovered_visible_index = None;
        self.pressed_visible_index = None;
        self.set_active_visible_index(active, cx);
        cx.notify();
    }

    pub fn set_selected_source_index(&mut self, selected_source_index: Option<usize>, cx: &mut Context<Self>) {
        if self.model.selected_source_index == selected_source_index {
            return;
        }

        self.model.selected_source_index = selected_source_index;
        cx.notify();
    }

    pub fn set_active_visible_index(&mut self, visible_index: Option<usize>, cx: &mut Context<Self>) {
        if self.state.set_active_visible_index(self.normalize_visible_index(visible_index)) {
            if let Some(active_visible_index) = self.state.active_visible_index() {
                self.popup_surface.ensure_item_visible(active_visible_index, cx);
            }
            cx.notify();
        }
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.model.open == open {
            return;
        }
        self.model.open = open;
        self.update_focusability(cx);
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }

        self.model.enabled = enabled;
        self.update_focusability(cx);
    }

    fn update_focusability(&mut self, cx: &mut Context<Self>) {
        let enabled = self.model.enabled && self.model.open;
        self.focus_handle = self.focus_handle.clone().tab_stop(enabled);
        self.focus_subscriptions.reset();
        if !enabled {
            self.state.set_hovered_visible_index(None);
            self.pressed_visible_index = None;
            self.emit_focus_changed(false, cx);
        }
        cx.notify();
    }

    pub fn set_show_selection_marker(&mut self, show_selection_marker: bool, cx: &mut Context<Self>) {
        if self.model.show_selection_marker == show_selection_marker {
            return;
        }
        self.model.show_selection_marker = show_selection_marker;
        cx.notify();
    }

    pub fn set_scrolling(&mut self, scrolling: bool, cx: &mut Context<Self>) {
        if self.model.scrolling == scrolling {
            return;
        }
        self.model.scrolling = scrolling;
        self.popup_surface.set_scrolling_enabled(scrolling);
        cx.notify();
    }

    pub fn set_visible_row_limits(&mut self, min_visible_rows: usize, max_visible_rows: usize, cx: &mut Context<Self>) {
        let min_visible_rows = min_visible_rows.max(1);
        let max_visible_rows = max_visible_rows.max(min_visible_rows);

        if self.model.min_visible_rows == min_visible_rows && self.model.max_visible_rows == max_visible_rows {
            return;
        }

        self.model.min_visible_rows = min_visible_rows;
        self.model.max_visible_rows = max_visible_rows;
        cx.notify();
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn SelectionPanelTemplate<T>>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    pub fn set_item_template_fn<F, E>(&mut self, template: F, cx: &mut Context<Self>)
    where
        F: for<'a> Fn(&super::SelectionPanelItemRenderModel<'a, T>, &mut App) -> E + Send + Sync + 'static,
        E: IntoElement + 'static,
    {
        self.set_item_template(Some(make_selection_panel_item_template(template)), cx);
    }

    pub fn set_item_template(&mut self, item_template: Option<SelectionPanelItemTemplate<T>>, cx: &mut Context<Self>) {
        self.model.item_template = item_template;
        cx.notify();
    }

    pub fn clear_item_template(&mut self, cx: &mut Context<Self>) {
        self.set_item_template(None, cx);
    }

    pub fn set_scrollbar_template(&mut self, template: std::sync::Arc<dyn ScrollbarTemplate>, cx: &mut Context<Self>) {
        self.model.scrollbar_template = template;
        cx.notify();
    }

    /// Replace where the panel's style comes from: a `selection_panel` binding, read each time it is drawn (#433).
    pub fn set_menu(&mut self, menu: crate::controls::popup_menu::MenuSource, cx: &mut Context<Self>) {
        self.model.menu = menu;
        cx.notify();
    }

    pub fn ensure_visible(&self, visible_index: usize, cx: &mut Context<Self>) {
        if self.model.visible_indices.is_empty() {
            return;
        }

        self.popup_surface
            .ensure_item_visible(visible_index.min(self.model.visible_indices.len().saturating_sub(1)), cx);
    }

    fn normalize_visible_index(&self, visible_index: Option<usize>) -> Option<usize> {
        visible_index.filter(|&i| {
            self.model
                .visible_indices
                .get(i)
                .and_then(|&source| self.model.items.get(source))
                .is_some_and(T::is_enabled)
        })
    }

    fn clamp_state(&mut self) {
        self.state.active_visible_index = self.normalize_visible_index(self.state.active_visible_index);
        self.state.hovered_visible_index = self.normalize_visible_index(self.state.hovered_visible_index);
        self.pressed_visible_index = self.normalize_visible_index(self.pressed_visible_index);

        if self.model.selected_source_index.is_some_and(|source_index| source_index >= self.model.items.len()) {
            self.model.selected_source_index = None;
        }
    }

    fn can_use_visible_index(&self, visible_index: usize) -> bool {
        self.model.enabled && self.model.open && self.normalize_visible_index(Some(visible_index)).is_some()
    }

    fn visible_index_for_id(&self, id: &SharedString) -> Option<usize> {
        self.model.visible_indices.iter().position(|&source| self.model.items[source].id() == id)
    }

    fn emit_activate_for_visible_index(&mut self, visible_index: usize, cx: &mut Context<Self>) {
        if !self.can_use_visible_index(visible_index) {
            return;
        }
        let source_index = self.model.visible_indices[visible_index];
        let item = &self.model.items[source_index];

        self.model.selected_source_index = Some(source_index);
        if self.state.set_active_visible_index(Some(visible_index)) {
            cx.emit(SelectionPanelEvent::ActiveItemChanged { visible_index: self.state.active_visible_index() });
        }

        self.popup_surface.ensure_item_visible(visible_index, cx);

        cx.emit(SelectionPanelEvent::Activate { source_index, visible_index, item_id: item.id().clone() });
        cx.notify();
    }

    fn move_active(&mut self, direction: SelectionPanelStepDirection, cx: &mut Context<Self>) {
        let forward = direction == SelectionPanelStepDirection::Next;
        let Some(current) = self.state.active_visible_index else {
            return self.move_active_to_boundary(forward, cx);
        };
        let start = if forward {
            current + 1
        } else {
            current.saturating_sub(1)
        };
        self.move_from(start, forward, cx);
    }

    fn move_active_to_boundary(&mut self, first: bool, cx: &mut Context<Self>) {
        let start = if first {
            0
        } else {
            self.model.visible_indices.len().saturating_sub(1)
        };
        self.move_from(start, first, cx);
    }

    fn move_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let current = self.state.active_visible_index.unwrap_or(0);
        let target = self.popup_surface.page_target(current, down);
        self.move_from(target, down, cx);
    }

    fn move_from(&mut self, start: usize, forward: bool, cx: &mut Context<Self>) {
        let len = self.model.visible_indices.len();
        let enabled = |&i: &usize| self.can_use_visible_index(i);
        // A page may end on a disabled row. Clamp to the last usable row in that direction.
        let target = if forward {
            (start..len).find(enabled).or_else(|| (0..start.min(len)).rev().find(enabled))
        } else {
            (0..=start).rev().find(enabled).or_else(|| (start + 1..len).find(enabled))
        };
        let Some(next) = target else { return };
        // The user may have scrolled away from the active row without changing it.
        self.popup_surface.ensure_item_visible(next, cx);
        if self.state.set_active_visible_index(Some(next)) {
            cx.emit(SelectionPanelEvent::ActiveItemChanged { visible_index: Some(next) });
            cx.notify();
        }
    }

    fn handle_item_hover(&mut self, visible_index: usize, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        if !self.can_use_visible_index(visible_index) {
            return;
        }

        let next = if hovered { Some(visible_index) } else { None };

        if self.state.set_hovered_visible_index(next) {
            let follows = self.model.hover_activation.unwrap_or(match self.model.role {
                SelectionPanelRole::Embedded => HoverActivationPolicy::PreserveActive,
                SelectionPanelRole::Popup => HoverActivationPolicy::FollowPointer,
            }) == HoverActivationPolicy::FollowPointer;
            if hovered
                && follows
                && (self.model.hover_activation.is_some() || self.focus_handle.is_focused(window))
                && self.model.open
                && self.state.set_active_visible_index(Some(visible_index))
            {
                self.popup_surface.ensure_item_visible(visible_index, cx);
                cx.emit(SelectionPanelEvent::ActiveItemChanged { visible_index: self.state.active_visible_index() });
            }

            cx.emit(SelectionPanelEvent::HoveredItemChanged { visible_index: self.state.hovered_visible_index() });
            cx.notify();
        }
    }

    fn handle_item_mouse_down(
        &mut self,
        visible_index: usize,
        _event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_use_visible_index(visible_index) {
            return;
        }

        self.pressed_visible_index = Some(visible_index);
        if self.state.set_active_visible_index(Some(visible_index)) {
            cx.emit(SelectionPanelEvent::ActiveItemChanged { visible_index: self.state.active_visible_index() });
        }
        self.model.pointer_focus.apply(&self.focus_handle, window, cx);
        cx.notify();
    }

    fn handle_item_mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.pressed_visible_index.take().is_some() {
            cx.notify();
        }
    }

    fn handle_scroll_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let policy = self.model.scroll_interaction;
        let bar = self.popup_surface.scrollbar().read(cx).focus_handle(cx);
        if !self.model.enabled
            || !self.model.open
            || !self.model.scrolling
            || !policy.wheel.accepts(policy.focus_scope.focused(&self.focus_handle, Some(&bar), window, cx))
        {
            return;
        }
        if crate::interaction::wheel_delta(event, px(20.0), false).is_none() {
            return;
        }
        let moved = self.popup_surface.scroll_wheel(event, cx);
        if moved {
            cx.notify();
        }
        if policy.boundary.consumes(moved) {
            cx.stop_propagation();
        }
    }

    fn handle_focus_in(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.emit_focus_changed(true, cx) {
            cx.notify();
        }
    }

    fn handle_focus_out(&mut self, _: FocusOutEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.emit_focus_changed(false, cx) {
            cx.notify();
        }
    }

    fn handle_select_previous_item(&mut self, _: &SelectPreviousItem, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        self.move_active(SelectionPanelStepDirection::Previous, cx);
    }

    fn handle_select_next_item(&mut self, _: &SelectNextItem, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        self.move_active(SelectionPanelStepDirection::Next, cx);
    }

    fn handle_select_first_item(&mut self, _: &SelectFirstItem, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        self.move_active_to_boundary(true, cx);
    }

    fn handle_select_last_item(&mut self, _: &SelectLastItem, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        self.move_active_to_boundary(false, cx);
    }

    fn handle_activate_control(&mut self, _: &ActivateControl, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        if let Some(active_visible_index) = self.state.active_visible_index() {
            self.emit_activate_for_visible_index(active_visible_index, cx);
        }
    }

    fn handle_page_down(&mut self, _: &IncreaseValueLarge, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        self.move_page(true, cx);
    }

    fn handle_page_up(&mut self, _: &DecreaseValueLarge, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.model.open || !self.focus_handle.is_focused(window) {
            cx.propagate();
            return;
        }
        self.move_page(false, cx);
    }

    fn template_handlers(&self, cx: &mut Context<Self>) -> SelectionPanelTemplateHandlers {
        let len = self.model.visible_indices.len();
        let mut handlers = SelectionPanelTemplateHandlers {
            item_hovers: Vec::with_capacity(len),
            item_mouse_downs: Vec::with_capacity(len),
            item_mouse_ups: Vec::with_capacity(len),
            item_mouse_up_outs: Vec::with_capacity(len),
            item_clicks: Vec::with_capacity(len),
        };
        for &source in &self.model.visible_indices {
            // Each listener can outlive this projection of the items.
            let id = self.model.items[source].id();
            let hover_id = id.clone();
            handlers.item_hovers.push(Box::new(cx.listener(move |this, hovered, window, cx| {
                if let Some(index) = this.visible_index_for_id(&hover_id) {
                    this.handle_item_hover(index, *hovered, window, cx);
                }
            })));
            let press_id = id.clone();
            handlers.item_mouse_downs.push(Box::new(cx.listener(move |this, event, window, cx| {
                if let Some(index) = this.visible_index_for_id(&press_id) {
                    this.handle_item_mouse_down(index, event, window, cx);
                }
            })));
            handlers.item_mouse_ups.push(Box::new(cx.listener(Self::handle_item_mouse_up)));
            handlers.item_mouse_up_outs.push(Box::new(cx.listener(Self::handle_item_mouse_up)));
            let click_id = id.clone();
            handlers.item_clicks.push(Box::new(cx.listener(move |this, _, _, cx| {
                if let Some(index) = this.visible_index_for_id(&click_id) {
                    this.emit_activate_for_visible_index(index, cx);
                }
            })));
        }
        handlers
    }

    fn listbox_root(&self, cx: &App) -> gpui::Stateful<gpui::Div> {
        let name = self.model.aria_label.as_ref().map(|text| text.resolve(cx)).filter(|name| !name.is_empty());
        // The panel itself owns focus. GPUI follows the active option through the scroll container.
        super::super::accessibility::vertical_listbox(div().id(self.model.id.clone()), self.model.visible_indices.len())
            .when_some(name, |root, name| root.aria_label(name))
            .when(self.model.enabled, |root| root.track_focus(&self.focus_handle))
            .when(!self.model.enabled, |root| root.a11y_synthetic_children(|tree| tree.parent_node().set_disabled()))
    }

    pub fn scrollbar(&self) -> Entity<crate::controls::scrollbar::Scrollbar> {
        self.popup_surface.scrollbar()
    }
}

impl SelectionPanelState {
    pub fn active_visible_index(&self) -> Option<usize> {
        self.active_visible_index
    }

    pub fn hovered_visible_index(&self) -> Option<usize> {
        self.hovered_visible_index
    }

    pub fn set_hovered_visible_index(&mut self, hovered_visible_index: Option<usize>) -> bool {
        if self.hovered_visible_index == hovered_visible_index {
            return false;
        }
        self.hovered_visible_index = hovered_visible_index;
        true
    }

    pub fn set_active_visible_index(&mut self, active_visible_index: Option<usize>) -> bool {
        if self.active_visible_index == active_visible_index {
            return false;
        }
        self.active_visible_index = active_visible_index;
        true
    }

    pub fn step(&mut self, visible_len: usize, direction: SelectionPanelStepDirection) -> bool {
        if visible_len == 0 {
            return false;
        }

        let Some(current) = self.active_visible_index else {
            return self.set_active_visible_index(Some(0));
        };

        let next = match direction {
            SelectionPanelStepDirection::Previous => current.saturating_sub(1),
            SelectionPanelStepDirection::Next => (current + 1).min(visible_len - 1),
        };

        self.set_active_visible_index(Some(next))
    }
}

impl<T> Focusable for SelectionPanelControl<T>
where
    T: SelectionPanelItemLike + 'static,
{
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl<T> Render for SelectionPanelControl<T>
where
    T: SelectionPanelItemLike + 'static,
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (!self.model.open || !self.model.enabled) && self.focus_handle.contains_focused(window, cx) {
            window.blur(cx);
        }
        if !self.model.open {
            return div().id(self.model.id.clone());
        }
        self.clamp_state();
        let focus_handle = self.focus_handle.clone();
        self.focus_subscriptions
            .ensure(&focus_handle, window, cx, Self::handle_focus_in, Self::handle_focus_out);

        let menu = (self.model.menu)().reading_direction(crate::infra::label::ReadingDirection::of(cx));
        let style = crate::controls::floating_menu::MenuStyle::resolve(&menu);
        let panel_min_width = style.panel().number("min_width");
        let item_height = style.item().number("height");

        let item_count = self.model.visible_indices.len();
        let min_visible_rows = self.model.min_visible_rows.max(1);
        let max_visible_rows = self.model.max_visible_rows.max(min_visible_rows);
        let visible_rows = item_count.max(1).clamp(min_visible_rows, max_visible_rows);
        let row_height = px(item_height);
        let allow_scrolling = self.model.scrolling && item_count > max_visible_rows;

        self.popup_surface.set_scrolling_enabled(allow_scrolling);
        let viewport_height = self.popup_surface.panel_height(visible_rows, row_height);
        self.popup_surface.configure(item_count.max(1), row_height, px(0.), viewport_height);
        self.popup_surface.sync(cx);

        let focus = ControlFocusState::from_focus_handle(self.model.enabled, &self.focus_handle, window);
        let rows = self.model.template.render(
            &SelectionPanelRenderModel {
                panel_id: &self.model.panel_id,
                control_id: &self.model.id,
                items: &self.model.items,
                visible_indices: &self.model.visible_indices,
                selected_source_index: self.model.selected_source_index,
                active_visible_index: self.state.active_visible_index,
                hovered_visible_index: self.state.hovered_visible_index,
                pressed_visible_index: self.pressed_visible_index,
                open: self.model.open,
                enabled: self.model.enabled,
                focus,
                item_template: self.model.item_template.as_ref(),
                menu: menu.clone(),
                show_selection_marker: self.model.show_selection_marker,
                icons: &self.model.icons,
                show_panel_chrome: false,
            },
            self.template_handlers(cx),
            cx,
        );

        let rows_content = if allow_scrolling {
            // Track the template's direct children for measurement only. The outer surface owns scrolling.
            let measurements = gpui::ScrollHandle::new();
            let rows = rows.track_scroll(&measurements);
            let anchor = self.popup_surface.panel_anchor(self.state.active_visible_index());
            cx.on_next_frame(window, move |panel, _, cx| {
                panel.popup_surface.measure_panel(&measurements, max_visible_rows, anchor, cx);
            });
            self.popup_surface.render_without_wheel(rows.into_any_element())
        } else {
            rows.into_any_element()
        };

        let content_width = panel_min_width
            + if allow_scrolling {
                crate::theme::stylesheet::SharedGeometry::sdk().selection_scrollbar_width
            } else {
                0.0
            };

        let panel_shell = style
            .surface(div().id("selection-panel-shell"))
            .min_w(px(content_width))
            .p(px(style.panel().number("padding")))
            .block_mouse_except_scroll()
            .child(rows_content);

        self.listbox_root(cx)
            .key_context(ControlKeyProfile::Selector.context())
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .on_action(cx.listener(Self::handle_select_previous_item))
            .on_action(cx.listener(Self::handle_select_next_item))
            .on_action(cx.listener(Self::handle_select_first_item))
            .on_action(cx.listener(Self::handle_select_last_item))
            .on_action(cx.listener(Self::handle_page_up))
            .on_action(cx.listener(Self::handle_page_down))
            .on_action(cx.listener(Self::handle_activate_control))
            .child(panel_shell)
    }
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn wheel_policy_dispatch_matrix() {
    crate::interaction_tests::matrix(
        |policy, cx| {
            SelectionPanelBuilder::new("matrix-panel")
                .items((0..100).map(|i| SelectionPanelItem::new(i.to_string())))
                .visible_row_limits(4, 4)
                .wheel_scroll_policy(policy.wheel)
                .scroll_boundary_policy(policy.boundary)
                .spawn(cx)
        },
        |view, _cx| view.popup_surface.vertical_offset().as_f32(),
        |view, cx| {
            view.popup_surface.set_vertical_offset(100_000.0, cx);
            cx.notify();
        },
    );
}

#[cfg(all(test, feature = "test-support"))]
mod interaction_tests {
    use super::*;
    use gpui::{ClickEvent, MouseMoveEvent, TestAppContext, point};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn accessible_listbox_names_and_activates_offscreen_options() {
        use gpui::{Element, Role, accesskit::Node};
        use crate::infra::popup_placement::{LayoutDirection, layout_direction, set_layout_direction};
        let mut app = TestAppContext::single();
        let (panel, cx) = app.add_window_view(|_, cx| {
            SelectionPanelControl::from_builder(
                SelectionPanelBuilder::new("private")
                    .aria_label(UiText::localized(|cx| match layout_direction(cx) {
                        LayoutDirection::LeftToRight => "Quality".into(),
                        LayoutDirection::RightToLeft => "الجودة".into(),
                    }))
                    .items((0..6).map(|i| SelectionPanelItem::new(i.to_string()).enabled(i != 1).label("Same")))
                    .selected_source_index(Some(0))
                    .active_visible_index(Some(2))
                    .visible_row_limits(1, 3),
                cx,
            )
        });
        cx.run_until_parked();
        let clicks = panel.update(cx, |panel, cx| {
            let node = |panel: &SelectionPanelControl, cx: &App| {
                let root = panel.listbox_root(cx);
                assert_eq!(root.a11y_role(), Some(Role::ListBox));
                let mut node = Node::new(Role::ListBox);
                root.write_a11y_info(&mut node);
                node
            };
            assert_eq!(node(panel, cx).label(), Some("Quality"));
            set_layout_direction(LayoutDirection::RightToLeft, cx);
            let list = node(panel, cx);
            assert_eq!(list.label(), Some("الجودة"));
            assert_eq!(list.orientation(), Some(gpui::Orientation::Vertical));
            assert_eq!(list.size_of_set(), Some(6));
            panel.set_aria_label(None, cx);
            assert_eq!(node(panel, cx).label(), None);
            panel.template_handlers(cx).item_clicks
        });
        // option_click dispatches keyboard clicks directly, even for an option outside the viewport.
        for (row, selected, active) in [(1, 0, 2), (5, 5, 5)] {
            cx.update(|window, app| clicks[row](&ClickEvent::Keyboard(Default::default()), window, app));
            cx.run_until_parked();
            cx.update(|_, app| {
                let panel = panel.read(app);
                assert_eq!(panel.model.selected_source_index, Some(selected));
                assert_eq!(panel.state.active_visible_index(), Some(active));
                assert_eq!(panel.popup_surface.vertical_offset() > px(0.), row == 5);
            });
        }
    }

    #[test]
    fn navigation_skips_disabled_rows_in_both_directions() {
        let mut app = TestAppContext::single();
        let (panel, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            crate::key_handling::bind_default_control_keys(cx);
            SelectionPanelControl::from_builder(
                SelectionPanelBuilder::new("navigation")
                    .items((0..7).map(|i| SelectionPanelItem::new(i.to_string()).enabled(i % 2 == 1)))
                    .visible_row_limits(1, 3),
                cx,
            )
        });
        cx.update(|window, app| panel.read(app).focus_handle(app).focus(window, app));
        cx.run_until_parked();
        for (key, expected) in [
            ("home", 1),
            ("down", 3),
            ("end", 5),
            ("up", 3),
            ("home", 1),
            ("pagedown", 5),
            ("pageup", 1),
            ("up", 1),
            ("end", 5),
            ("down", 5),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.update(|_, app| assert_eq!(panel.read(app).state.active_visible_index(), Some(expected), "{key}"));
        }
        panel.update(cx, |panel, cx| panel.set_visible_indices([0, 2, 4], cx));
        cx.simulate_keystrokes("home down up end pagedown pageup enter");
        cx.update(|_, app| {
            assert_eq!(panel.read(app).state.active_visible_index(), None);
            assert_eq!(panel.read(app).model.selected_source_index, None);
        });
    }

    #[test]
    fn replacement_and_filtering_follow_item_identity_even_for_pending_clicks() {
        let mut app = TestAppContext::single();
        let items = |ids: [&'static str; 3]| ids.map(SelectionPanelItem::new);
        let (panel, cx) = app.add_window_view(|_, cx| {
            SelectionPanelControl::from_builder(
                SelectionPanelBuilder::new("identity")
                    .items(items(["a", "b", "c"]))
                    .selected_source_index(Some(0))
                    .active_visible_index(Some(1)),
                cx,
            )
        });
        let click_c = panel.update(cx, |panel, cx| panel.template_handlers(cx).item_clicks.pop().unwrap());
        panel.update(cx, |panel, cx| {
            panel.set_items(items(["c", "a", "b"]), cx);
            assert_eq!(panel.model.selected_source_index, Some(1));
            assert_eq!(panel.state.active_visible_index(), Some(2));
            panel.set_visible_indices([99, 2, 0], cx);
            assert_eq!(panel.model.selected_source_index, Some(1));
            assert_eq!(panel.state.active_visible_index(), Some(0));
        });
        cx.update(|window, app| click_c(&ClickEvent::Mouse(Default::default()), window, app));
        panel.update(cx, |panel, cx| {
            assert_eq!(panel.model.selected_source_index, Some(0));
            assert_eq!(panel.state.active_visible_index(), Some(1));
            panel.set_visible_indices([1, 2], cx);
            assert_eq!(panel.state.active_visible_index(), None);
            panel.set_selected_source_index(Some(1), cx);
        });
        cx.update(|window, app| click_c(&ClickEvent::Mouse(Default::default()), window, app));
        panel.update(cx, |panel, cx| {
            assert_eq!(panel.model.selected_source_index, Some(1));
            panel.set_items(items(["x", "y", "z"]), cx);
            assert_eq!(panel.model.selected_source_index, None);
        });
        cx.update(|window, app| click_c(&ClickEvent::Mouse(Default::default()), window, app));
        cx.update(|_, app| assert_eq!(panel.read(app).model.selected_source_index, None));
    }

    #[test]
    fn closing_releases_focus_and_rejects_pending_input_until_reopened() {
        let mut app = TestAppContext::single();
        let (panel, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            SelectionPanelControl::from_builder(
                SelectionPanelBuilder::new("closing").item(SelectionPanelItem::new("a")).visible_indices([]),
                cx,
            )
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("closing-row-0").is_none());
        panel.update(cx, |panel, cx| panel.set_visible_indices([0], cx));
        cx.run_until_parked();
        cx.update(|window, app| panel.read(app).focus_handle(app).focus(window, app));
        cx.run_until_parked();
        let click = panel.update(cx, |panel, cx| {
            let click = panel.template_handlers(cx).item_clicks.pop().unwrap();
            panel.set_open(false, cx);
            click
        });
        cx.update(|window, app| click(&ClickEvent::Mouse(Default::default()), window, app));
        cx.run_until_parked();
        cx.update(|window, app| {
            assert!(!panel.read(app).focus_handle.is_focused(window));
            assert_eq!(panel.read(app).model.selected_source_index, None);
        });
        assert!(cx.debug_bounds("closing-row-0").is_none());
        panel.update(cx, |panel, cx| panel.set_open(true, cx));
        cx.run_until_parked();
        let position = cx.debug_bounds("closing-row-0").unwrap().center();
        cx.simulate_click(position, Default::default());
        cx.update(|_, app| assert_eq!(panel.read(app).model.selected_source_index, Some(0)));
    }

    #[test]
    fn mixed_rows_scroll_by_measured_height_and_reflow_at_the_end() {
        use crate::infra::label::Label;
        use gpui::ScrollDelta;
        let mut app = TestAppContext::single();
        let items = |details| {
            (0..6).map(move |i| {
                let mut label = Label::new("Title");
                if details && i % 2 == 0 {
                    label = label.description("Details");
                }
                SelectionPanelItem::new(i.to_string()).label(label)
            })
        };
        let (panel, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            SelectionPanelControl::from_builder(
                SelectionPanelBuilder::new("mixed")
                    .items(items(true))
                    .visible_row_limits(1, 2)
                    .wheel_scroll_policy(crate::interaction::WheelScrollPolicy::Pointer),
                cx,
            )
        });
        let settle = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, app| window.simulate_next_frame(app));
            cx.run_until_parked();
        };
        settle(cx);
        let first = cx.debug_bounds("mixed-row-0").unwrap();
        let second = cx.debug_bounds("mixed-row-1").unwrap();
        assert!(first.size.height > second.size.height);
        let offset =
            |cx: &mut gpui::VisualTestContext| cx.update(|_, app| panel.read(app).popup_surface.vertical_offset());
        cx.simulate_event(ScrollEvent {
            position: first.center(),
            delta: ScrollDelta::Lines(point(0., -1.)),
            ..Default::default()
        });
        settle(cx);
        assert_eq!(offset(cx), first.size.height);
        crate::interaction_tests::wheel(cx, 0., -7.);
        assert_eq!(offset(cx), first.size.height + px(7.));
        panel.update(cx, |panel, cx| {
            assert_eq!(panel.popup_surface.page_target(0, true), 2);
            assert_eq!(panel.popup_surface.page_target(2, false), 0);
            panel.set_active_visible_index(Some(5), cx);
        });
        settle(cx);
        assert_eq!(cx.debug_bounds("mixed-row-5").unwrap().bottom(), second.bottom());
        panel.update(cx, |panel, cx| panel.set_items(items(false), cx));
        settle(cx);
        assert_eq!(offset(cx), second.size.height * 4.);
        crate::interaction_tests::wheel(cx, 0., 1000.);
        assert_eq!(offset(cx), px(0.));
        panel.update(cx, |panel, cx| panel.move_active_to_boundary(false, cx));
        settle(cx);
        assert_eq!(offset(cx), second.size.height * 4.);
        panel.update(cx, |panel, cx| panel.set_active_visible_index(Some(0), cx));
        settle(cx);
        assert_eq!(offset(cx), px(0.));

        // With the active row offscreen, reflow must still keep the last row in view.
        panel.update(cx, |panel, cx| panel.popup_surface.set_vertical_offset(100_000., cx));
        settle(cx);
        panel.update(cx, |panel, cx| panel.set_items(items(true), cx));
        settle(cx);
        assert_eq!(cx.debug_bounds("mixed-row-5").unwrap().bottom(), second.bottom());
    }

    #[test]
    fn scrollbar_visibility_and_timed_reveal_follow_accepted_wheel_input() {
        use crate::controls::scroll_container::{ScrollbarAutoHideActivate, ScrollbarVisibility};
        use crate::controls::scrollbar::{ThemedScrollbarTemplate, default_scrollbar_theme};
        use crate::interaction::WheelScrollPolicy;
        for visibility in
            [ScrollbarVisibility::AlwaysVisible, ScrollbarVisibility::Hidden, ScrollbarVisibility::AutoHide]
        {
            for wheel in [WheelScrollPolicy::Pointer, WheelScrollPolicy::PassThrough] {
                let mut app = TestAppContext::single();
                let (panel, cx) = app.add_window_view(|window, cx| {
                    window.activate_window();
                    SelectionPanelControl::from_builder(
                        SelectionPanelBuilder::new("visibility-panel")
                            .items((0..20).map(|i| SelectionPanelItem::new(i.to_string())))
                            .selected_source_index(Some(0))
                            .visible_row_limits(4, 4)
                            .wheel_scroll_policy(wheel)
                            .scrollbar_visibility(visibility)
                            .scrollbar_auto_hide_activate(ScrollbarAutoHideActivate::Move)
                            .scrollbar_template(std::sync::Arc::new(
                                ThemedScrollbarTemplate::new(default_scrollbar_theme())
                                    .with_modifier(|root, _| root.debug_selector(|| "panel-scrollbar".into())),
                            )),
                        cx,
                    )
                });
                cx.run_until_parked();
                let always = visibility == ScrollbarVisibility::AlwaysVisible;
                assert_eq!(cx.debug_bounds("panel-scrollbar").is_some(), always);
                cx.simulate_event(MouseMoveEvent { position: point(px(35.0), px(55.0)), ..Default::default() });
                cx.run_until_parked();
                assert_eq!(cx.debug_bounds("panel-scrollbar").is_some(), always);
                crate::interaction_tests::wheel(cx, 0.0, -30.0);
                let accepted = wheel == WheelScrollPolicy::Pointer;
                assert_eq!(
                    cx.debug_bounds("panel-scrollbar").is_some(),
                    always || (accepted && visibility == ScrollbarVisibility::AutoHide)
                );
                cx.update(|_, app| {
                    let panel = panel.read(app);
                    assert_eq!(panel.popup_surface.vertical_offset(), px(if accepted { 30.0 } else { 0.0 }));
                    assert_eq!(panel.model.selected_source_index, Some(0));
                });
                if accepted && visibility == ScrollbarVisibility::AutoHide {
                    // Chrome deadlines use real time; the test executor separately drives the timer.
                    std::thread::sleep(std::time::Duration::from_millis(1300));
                    cx.executor().advance_clock(std::time::Duration::from_millis(1300));
                    cx.run_until_parked();
                    assert!(cx.debug_bounds("panel-scrollbar").is_none());
                }
            }
        }
    }

    #[test]
    fn embedded_hover_preserves_active_selection_position_and_focus_click_acts_once() {
        let mut app = TestAppContext::single();
        let events = Rc::new(RefCell::new(Vec::new()));
        let (panel, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            SelectionPanelControl::from_builder(
                SelectionPanelBuilder::new("hover-panel")
                    .items((0..20).map(|i| SelectionPanelItem::new(i.to_string())))
                    .active_visible_index(Some(0))
                    .selected_source_index(Some(0))
                    .visible_row_limits(4, 4),
                cx,
            )
        });
        let _subscription = cx.update(|_, app| {
            app.subscribe(&panel, {
                let events = events.clone();
                move |_, event, _| events.borrow_mut().push(event.clone())
            })
        });
        cx.run_until_parked();
        cx.simulate_event(MouseMoveEvent { position: point(px(35.0), px(55.0)), ..Default::default() });
        cx.run_until_parked();
        cx.update(|window, app| {
            let panel = panel.read(app);
            assert!(!panel.focus_handle.is_focused(window));
            assert_eq!(panel.state.active_visible_index(), Some(0));
            assert_eq!(panel.model.selected_source_index, Some(0));
            assert_eq!(panel.popup_surface.vertical_offset(), px(0.0));
            assert!(panel.state.hovered_visible_index().is_some());
        });
        assert!(!events.borrow().iter().any(|e| matches!(e, SelectionPanelEvent::ActiveItemChanged { .. })));
        cx.simulate_click(point(px(35.0), px(55.0)), Default::default());
        cx.run_until_parked();
        cx.update(|window, app| assert!(panel.read(app).focus_handle.is_focused(window)));
        assert_eq!(events.borrow().iter().filter(|e| matches!(e, SelectionPanelEvent::Activate { .. })).count(), 1);
        assert_eq!(
            events
                .borrow()
                .iter()
                .filter(|e| matches!(e, SelectionPanelEvent::ActiveItemChanged { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn role_defaults_explicit_hover_override_and_pointer_focus_override() {
        for override_policy in
            [None, Some(HoverActivationPolicy::PreserveActive), Some(HoverActivationPolicy::FollowPointer)]
        {
            let mut app = TestAppContext::single();
            let (panel, cx) = app.add_window_view(|window, cx| {
                window.activate_window();
                let mut builder = SelectionPanelBuilder::new("popup-panel")
                    .items((0..5).map(|i| SelectionPanelItem::new(i.to_string())))
                    .active_visible_index(Some(0))
                    .role(SelectionPanelRole::Popup)
                    .pointer_focus_policy(crate::interaction::PointerFocusPolicy::Preserve);
                if let Some(policy) = override_policy {
                    builder = builder.hover_activation_policy(policy);
                }
                SelectionPanelControl::from_builder(builder, cx)
            });
            cx.run_until_parked();
            cx.update(|window, app| panel.read(app).focus_handle.clone().focus(window, app));
            cx.run_until_parked();
            cx.simulate_event(MouseMoveEvent { position: point(px(35.0), px(55.0)), ..Default::default() });
            cx.run_until_parked();
            cx.update(|_, app| {
                assert_eq!(
                    panel.read(app).state.active_visible_index() != Some(0),
                    override_policy != Some(HoverActivationPolicy::PreserveActive)
                )
            });
            let elsewhere = cx.update(|window, app| {
                let handle = app.focus_handle();
                handle.focus(window, app);
                handle
            });
            cx.run_until_parked();
            cx.simulate_click(point(px(35.0), px(55.0)), Default::default());
            cx.run_until_parked();
            cx.update(|window, app| {
                assert!(!panel.read(app).focus_handle.is_focused(window));
                assert!(elsewhere.is_focused(window));
            });
        }
    }
}

impl<T> crate::infra::focus_report::ReportsFocus for SelectionPanelControl<T>
where
    T: SelectionPanelItemLike + 'static,
{
    type FocusEvent = SelectionPanelEvent;

    fn focus_report(&mut self) -> &mut crate::infra::focus_report::FocusReport {
        &mut self.focus_report
    }

    fn focus_event(focused: bool) -> SelectionPanelEvent {
        SelectionPanelEvent::FocusChanged { focused }
    }

    fn focus_enabled(&self) -> bool {
        self.model.enabled && self.model.open
    }
}
